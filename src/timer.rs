use chrono::{DateTime, Duration as ChronoDuration, Local};
use std::time::{Duration, Instant};

/// Immutable specification parsed from CLI arguments or live input.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimerSpec {
    duration_secs: u64,
    label: String,
    ringtone: Option<String>,
}

impl TimerSpec {
    pub fn new(duration_secs: u64, label: String, ringtone: Option<String>) -> Self {
        Self {
            duration_secs,
            label,
            ringtone,
        }
    }

    pub fn duration_secs(&self) -> u64 {
        self.duration_secs
    }

    pub fn label(&self) -> &str {
        &self.label
    }

    pub fn ringtone(&self) -> Option<&str> {
        self.ringtone.as_deref()
    }
}

/// Visual urgency tier for remaining countdown time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerUrgency {
    Normal,
    Warning,
    Critical,
}

/// Runtime lifecycle state of an individual timer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TimerState {
    Running { deadline: Instant },
    Paused { remaining: Duration },
    Queued,
    Done,
}

/// Represents a single timer row with independent monotonic countdown state
/// and optional predecessor dependency for sequential chaining.
#[derive(Debug, Clone)]
pub struct TimerEntry {
    id: u64,
    spec: TimerSpec,
    depends_on: Option<u64>,
    state: TimerState,
    remaining_secs: u64,
    eta: Option<DateTime<Local>>,
}

impl TimerEntry {
    fn new(id: u64, spec: TimerSpec, depends_on: Option<u64>) -> Self {
        let remaining_secs = spec.duration_secs();
        Self {
            id,
            spec,
            depends_on,
            state: TimerState::Queued,
            remaining_secs,
            eta: None,
        }
    }

    pub fn id(&self) -> u64 {
        self.id
    }

    pub fn label(&self) -> &str {
        self.spec.label()
    }

    pub fn ringtone(&self) -> Option<&str> {
        self.spec.ringtone()
    }

    pub fn depends_on(&self) -> Option<u64> {
        self.depends_on
    }

    pub fn is_running(&self) -> bool {
        matches!(self.state, TimerState::Running { .. })
    }

    pub fn is_paused(&self) -> bool {
        matches!(self.state, TimerState::Paused { .. })
    }

    pub fn is_queued(&self) -> bool {
        matches!(self.state, TimerState::Queued)
    }

    pub fn is_done(&self) -> bool {
        matches!(self.state, TimerState::Done)
    }

    pub fn start(&mut self, now: Instant) {
        let dur = Duration::from_secs(self.spec.duration_secs());
        self.state = TimerState::Running {
            deadline: now + dur,
        };
        self.remaining_secs = self.spec.duration_secs();
        self.eta = Some(Local::now() + ChronoDuration::seconds(self.remaining_secs as i64));
    }

    pub fn pause(&mut self, now: Instant) -> bool {
        if let TimerState::Running { deadline } = self.state {
            let rem = deadline.saturating_duration_since(now);
            self.state = TimerState::Paused { remaining: rem };
            self.remaining_secs = rem.as_secs() + u64::from(rem.subsec_nanos() > 0);
            self.eta = None;
            true
        } else {
            false
        }
    }

    pub fn resume(&mut self, now: Instant) -> bool {
        if let TimerState::Paused { remaining } = self.state {
            self.state = TimerState::Running {
                deadline: now + remaining,
            };
            self.remaining_secs = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
            self.eta = Some(Local::now() + ChronoDuration::seconds(self.remaining_secs as i64));
            true
        } else {
            false
        }
    }

    fn mark_done(&mut self) {
        self.state = TimerState::Done;
        self.remaining_secs = 0;
        self.eta = None;
    }

    /// Updates remaining time/ETA; returns `true` if this tick completed the timer.
    fn sync_tick(&mut self, now: Instant) -> bool {
        let TimerState::Running { deadline } = self.state else {
            return false;
        };

        if now >= deadline {
            self.mark_done();
            return true;
        }

        let remaining = deadline.saturating_duration_since(now);
        let remaining_secs = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
        self.remaining_secs = remaining_secs;
        self.eta = Some(Local::now() + ChronoDuration::seconds(remaining_secs as i64));
        false
    }

    pub fn urgency(&self) -> TimerUrgency {
        if self.remaining_secs < 3 {
            TimerUrgency::Critical
        } else if self.remaining_secs < 10 {
            TimerUrgency::Warning
        } else {
            TimerUrgency::Normal
        }
    }

    pub fn formatted_remaining(&self) -> String {
        if self.is_done() {
            return "✓ Done".to_string();
        }
        let hours = self.remaining_secs / 3600;
        let minutes = (self.remaining_secs % 3600) / 60;
        let seconds = self.remaining_secs % 60;
        if hours > 0 {
            format!("{hours:02}:{minutes:02}:{seconds:02}")
        } else {
            format!("{minutes:02}:{seconds:02}")
        }
    }

    pub fn formatted_eta(&self) -> String {
        match (self.eta, self.is_running()) {
            (Some(eta), true) => eta.format("%H:%M:%S").to_string(),
            _ => "-".to_string(),
        }
    }
}

/// Event emitted when an interval completes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedInterval {
    pub label: String,
    pub ringtone: Option<String>,
    pub is_final: bool,
}

/// Orchestrates parallel and chained interval timers with per-timer selection,
/// individual or global pause/resume, live append/chain, and deletion.
#[derive(Debug)]
pub struct IntervalSession {
    entries: Vec<TimerEntry>,
    next_id: u64,
    selected_index: usize,
}

impl IntervalSession {
    pub fn new(specs: Vec<TimerSpec>) -> Self {
        let mut session = Self {
            entries: Vec::new(),
            next_id: 1,
            selected_index: 0,
        };
        session.append_parallel(specs);
        session
    }

    pub fn entries(&self) -> &[TimerEntry] {
        &self.entries
    }

    pub fn selected_index(&self) -> usize {
        self.selected_index
    }

    pub fn all_finished(&self) -> bool {
        !self.entries.is_empty() && self.entries.iter().all(TimerEntry::is_done)
    }

    pub fn move_down(&mut self) {
        if !self.entries.is_empty() && self.selected_index + 1 < self.entries.len() {
            self.selected_index += 1;
        }
    }

    pub fn move_up(&mut self) {
        if self.selected_index > 0 {
            self.selected_index -= 1;
        }
    }

    pub fn jump_top(&mut self) {
        self.selected_index = 0;
    }

    pub fn jump_bottom(&mut self) {
        if !self.entries.is_empty() {
            self.selected_index = self.entries.len() - 1;
        }
    }

    /// Appends one or more timers running in parallel with existing timers (`a`).
    /// The first timer starts immediately; any semicolon-chained items after it chain off it.
    pub fn append_parallel(&mut self, specs: Vec<TimerSpec>) {
        if specs.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut prev_id: Option<u64> = None;

        for spec in specs {
            let id = self.next_id;
            self.next_id += 1;
            let mut entry = TimerEntry::new(id, spec, prev_id);
            if prev_id.is_none() {
                entry.start(now);
            }
            self.entries.push(entry);
            prev_id = Some(id);
        }
    }

    /// Chains one or more timers sequentially after the tail of the currently selected
    /// timer's chain (`c`). If the selected timer is already done (or stack is empty),
    /// the new timer starts immediately.
    pub fn chain_after_selected(&mut self, specs: Vec<TimerSpec>) {
        if specs.is_empty() {
            return;
        }
        let now = Instant::now();
        let mut prev_id = self.find_chain_tail_for_selected();

        for spec in specs {
            let id = self.next_id;
            self.next_id += 1;
            let mut entry = TimerEntry::new(id, spec, prev_id);
            if prev_id.is_none() {
                entry.start(now);
            }
            self.entries.push(entry);
            prev_id = Some(id);
        }
    }

    fn find_chain_tail_for_selected(&self) -> Option<u64> {
        let selected = self.entries.get(self.selected_index)?;
        if selected.is_done() {
            return None;
        }
        let mut tail_id = selected.id();
        while let Some(child) = self
            .entries
            .iter()
            .find(|e| e.depends_on() == Some(tail_id) && !e.is_done())
        {
            tail_id = child.id();
        }
        Some(tail_id)
    }

    /// Toggles pause/resume on the currently selected timer (`w` or `l`).
    /// Returns `Some((label, is_now_paused))` if toggled, or `None` if queued/done/empty.
    pub fn toggle_pause_selected(&mut self) -> Option<(String, bool)> {
        let now = Instant::now();
        let entry = self.entries.get_mut(self.selected_index)?;
        let label = entry.label().to_string();
        if entry.is_running() {
            entry.pause(now);
            Some((label, true))
        } else if entry.is_paused() {
            entry.resume(now);
            Some((label, false))
        } else {
            None
        }
    }

    /// Toggles pause/resume for all active timers (`Shift+W` / `Shift+L`).
    /// If any timer is running, pauses all running timers (`Some(true)`).
    /// Otherwise, if any timer is paused, resumes all paused timers (`Some(false)`).
    pub fn toggle_pause_all(&mut self) -> Option<bool> {
        let now = Instant::now();
        let any_running = self.entries.iter().any(TimerEntry::is_running);
        if any_running {
            for entry in &mut self.entries {
                entry.pause(now);
            }
            return Some(true);
        }

        let any_paused = self.entries.iter().any(TimerEntry::is_paused);
        if any_paused {
            for entry in &mut self.entries {
                entry.resume(now);
            }
            return Some(false);
        }

        None
    }

    /// Removes the currently selected timer (`d`), re-parenting any chained successor
    /// so downstream timers are never stranded.
    pub fn delete_selected(&mut self) -> Option<String> {
        if self.selected_index >= self.entries.len() {
            return None;
        }
        let removed = self.entries.remove(self.selected_index);
        let removed_id = removed.id();
        let parent_id = removed.depends_on();
        let parent_done_or_none = match parent_id {
            None => true,
            Some(pid) => self
                .entries
                .iter()
                .find(|e| e.id() == pid)
                .map(TimerEntry::is_done)
                .unwrap_or(true),
        };
        let now = Instant::now();

        for entry in &mut self.entries {
            if entry.depends_on() == Some(removed_id) {
                entry.depends_on = parent_id;
                if entry.is_queued() && parent_done_or_none {
                    entry.start(now);
                }
            }
        }

        if self.entries.is_empty() {
            self.selected_index = 0;
        } else if self.selected_index >= self.entries.len() {
            self.selected_index = self.entries.len() - 1;
        }

        Some(removed.label().to_string())
    }

    /// Returns the 1-based sequence index of the timer `entry` is chained after, if any.
    pub fn chain_parent_seq(&self, entry: &TimerEntry) -> Option<usize> {
        let parent_id = entry.depends_on()?;
        self.entries
            .iter()
            .position(|e| e.id() == parent_id)
            .map(|idx| idx + 1)
    }

    /// Ticks all running timers concurrently, starting any chained successors whose
    /// predecessor just finished.
    pub fn tick(&mut self) -> Vec<CompletedInterval> {
        let now = Instant::now();
        let mut newly_done: Vec<(u64, String, Option<String>)> = Vec::new();

        for entry in &mut self.entries {
            if entry.sync_tick(now) {
                newly_done.push((
                    entry.id(),
                    entry.label().to_string(),
                    entry.ringtone().map(ToOwned::to_owned),
                ));
            }
        }

        if newly_done.is_empty() {
            return Vec::new();
        }

        // Start any queued timers whose predecessor just completed.
        for (done_id, _, _) in &newly_done {
            for entry in &mut self.entries {
                if entry.is_queued() && entry.depends_on() == Some(*done_id) {
                    entry.start(now);
                }
            }
        }

        let all_done = self.all_finished();
        let total_done = newly_done.len();
        newly_done
            .into_iter()
            .enumerate()
            .map(|(i, (_, label, ringtone))| CompletedInterval {
                label,
                ringtone,
                is_final: all_done && i + 1 == total_done,
            })
            .collect()
    }

    /// Computes an optimal poll duration across all running timers without busy-spinning.
    pub fn poll_timeout(&self) -> Duration {
        const MAX_POLL: Duration = Duration::from_millis(100);
        let now = Instant::now();
        let mut shortest = MAX_POLL;

        for entry in &self.entries {
            if let TimerState::Running { deadline } = entry.state {
                let remaining = deadline.saturating_duration_since(now);
                if remaining.is_zero() {
                    return Duration::ZERO;
                }
                let subsec = Duration::from_nanos(u64::from(remaining.subsec_nanos()));
                if !subsec.is_zero() && subsec < shortest {
                    shortest = subsec;
                }
            }
        }

        shortest.max(Duration::from_millis(10))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_mm_ss_and_hh_mm_ss() {
        let short = TimerEntry::new(1, TimerSpec::new(125, "Short".into(), None), None);
        assert_eq!(short.formatted_remaining(), "02:05");

        let long = TimerEntry::new(2, TimerSpec::new(4805, "Long".into(), None), None);
        assert_eq!(long.formatted_remaining(), "01:20:05");
    }

    #[test]
    fn append_parallel_runs_simultaneously() {
        let mut session = IntervalSession::new(vec![TimerSpec::new(60, "Game".into(), None)]);
        session.append_parallel(vec![TimerSpec::new(120, "Work".into(), None)]);
        assert_eq!(session.entries().len(), 2);
        assert!(session.entries()[0].is_running());
        assert!(session.entries()[1].is_running());
    }

    #[test]
    fn chain_queues_after_selected_timer() {
        let mut session = IntervalSession::new(vec![TimerSpec::new(60, "First".into(), None)]);
        session.chain_after_selected(vec![TimerSpec::new(30, "Second".into(), None)]);
        assert_eq!(session.entries().len(), 2);
        assert!(session.entries()[0].is_running());
        assert!(session.entries()[1].is_queued());
        assert_eq!(session.chain_parent_seq(&session.entries()[1]), Some(1));
    }

    #[test]
    fn per_timer_and_global_pause_resume() {
        let mut session = IntervalSession::new(vec![TimerSpec::new(60, "A".into(), None)]);
        session.append_parallel(vec![TimerSpec::new(60, "B".into(), None)]);

        // Pause only selected (A)
        let (_, paused) = session.toggle_pause_selected().unwrap();
        assert!(paused);
        assert!(session.entries()[0].is_paused());
        assert!(session.entries()[1].is_running());

        // Shift+W pauses everything (B gets paused too)
        assert_eq!(session.toggle_pause_all(), Some(true));
        assert!(session.entries()[0].is_paused());
        assert!(session.entries()[1].is_paused());

        // Shift+W again resumes everything
        assert_eq!(session.toggle_pause_all(), Some(false));
        assert!(session.entries()[0].is_running());
        assert!(session.entries()[1].is_running());
    }

    #[test]
    fn vim_navigation_and_deletion_reparents_chain() {
        let mut session = IntervalSession::new(vec![
            TimerSpec::new(60, "One".into(), None),
            TimerSpec::new(30, "Two".into(), None),
            TimerSpec::new(15, "Three".into(), None),
        ]);
        assert_eq!(session.selected_index(), 0);
        session.jump_bottom();
        assert_eq!(session.selected_index(), 2);
        session.move_up();
        assert_eq!(session.selected_index(), 1);
        session.jump_top();
        assert_eq!(session.selected_index(), 0);

        // Deleting "One" should immediately start "Two"
        let removed = session.delete_selected().unwrap();
        assert_eq!(removed, "One");
        assert_eq!(session.entries().len(), 2);
        assert!(session.entries()[0].is_running());
        assert!(session.entries()[1].is_queued());
    }

    #[test]
    fn zero_second_interval_completes_and_starts_chained_next() {
        let mut session = IntervalSession::new(vec![
            TimerSpec::new(0, "Instant".into(), Some("bowl".into())),
            TimerSpec::new(10, "Next".into(), None),
        ]);
        let completed = session.tick();
        assert_eq!(completed.len(), 1);
        assert_eq!(completed[0].label, "Instant");
        assert_eq!(completed[0].ringtone.as_deref(), Some("bowl"));
        assert!(!completed[0].is_final);
        assert!(session.entries()[0].is_done());
        assert!(session.entries()[1].is_running());
    }
}
