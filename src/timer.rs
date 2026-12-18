use chrono::{DateTime, Duration as ChronoDuration, Local};
use std::time::{Duration, Instant};

/// Immutable specification parsed from CLI arguments.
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

/// Represents a single timer row and its live runtime state.
#[derive(Debug, Clone)]
pub struct TimerEntry {
    spec: TimerSpec,
    remaining_secs: u64,
    eta: Option<DateTime<Local>>,
    done: bool,
}

impl TimerEntry {
    pub fn from_spec(spec: TimerSpec) -> Self {
        let remaining_secs = spec.duration_secs();
        Self {
            spec,
            remaining_secs,
            eta: None,
            done: false,
        }
    }

    pub fn label(&self) -> &str {
        self.spec.label()
    }

    pub fn ringtone(&self) -> Option<&str> {
        self.spec.ringtone()
    }

    pub fn is_done(&self) -> bool {
        self.done
    }

    pub fn update_progress(&mut self, remaining_secs: u64, eta: DateTime<Local>) {
        self.remaining_secs = remaining_secs;
        self.eta = Some(eta);
    }

    pub fn mark_done(&mut self) {
        self.remaining_secs = 0;
        self.eta = None;
        self.done = true;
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
        if self.done {
            return "DONE".to_string();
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
        match (self.eta, self.done) {
            (Some(eta), false) => eta.format("%H:%M:%S").to_string(),
            _ => "-".to_string(),
        }
    }
}

/// Event emitted when an interval completes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CompletedInterval {
    pub ringtone: Option<String>,
    pub is_final: bool,
}

/// Stateful orchestrator for a sequence of interval timers using a monotonic clock
/// to guarantee drift-free countdowns across pauses and resumptions.
#[derive(Debug)]
pub struct IntervalSession {
    entries: Vec<TimerEntry>,
    current_index: usize,
    paused: bool,
    deadline: Option<Instant>,
    paused_remaining: Option<Duration>,
}

impl IntervalSession {
    pub fn new(specs: Vec<TimerSpec>) -> Self {
        let entries: Vec<TimerEntry> = specs.into_iter().map(TimerEntry::from_spec).collect();
        let mut session = Self {
            entries,
            current_index: 0,
            paused: false,
            deadline: None,
            paused_remaining: None,
        };
        session.start_current_interval(Instant::now());
        session
    }

    pub fn entries(&self) -> &[TimerEntry] {
        &self.entries
    }

    pub fn current_index(&self) -> usize {
        self.current_index
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    pub fn is_finished(&self) -> bool {
        self.current_index >= self.entries.len()
    }

    fn start_current_interval(&mut self, now: Instant) {
        if let Some(entry) = self.entries.get_mut(self.current_index) {
            let dur = Duration::from_secs(entry.spec.duration_secs());
            self.deadline = Some(now + dur);
            self.paused_remaining = None;
            let eta = Local::now() + ChronoDuration::seconds(entry.spec.duration_secs() as i64);
            entry.update_progress(entry.spec.duration_secs(), eta);
        } else {
            self.deadline = None;
            self.paused_remaining = None;
        }
    }

    pub fn toggle_pause(&mut self) -> bool {
        if self.is_finished() {
            return self.paused;
        }
        let now = Instant::now();
        if self.paused {
            if let Some(rem) = self.paused_remaining.take() {
                self.deadline = Some(now + rem);
            }
            self.paused = false;
        } else {
            let rem = self
                .deadline
                .map(|d| d.saturating_duration_since(now))
                .unwrap_or(Duration::ZERO);
            self.paused_remaining = Some(rem);
            self.deadline = None;
            self.paused = true;
        }
        self.paused
    }

    /// Synchronizes remaining seconds and ETA, advancing to the next interval if the
    /// current one has elapsed. Returns `Some(CompletedInterval)` when an interval finishes.
    pub fn tick(&mut self) -> Option<CompletedInterval> {
        if self.is_finished() || self.paused {
            return None;
        }

        let now = Instant::now();
        let deadline = self.deadline?;

        if now >= deadline {
            let is_final = self.current_index + 1 >= self.entries.len();
            let ringtone = self.entries[self.current_index]
                .ringtone()
                .map(ToOwned::to_owned);
            self.entries[self.current_index].mark_done();
            self.current_index += 1;
            self.start_current_interval(now);
            return Some(CompletedInterval { ringtone, is_final });
        }

        let remaining = deadline.saturating_duration_since(now);
        // Ceiling seconds ensures a 5s timer displays 00:05 -> 00:04 -> ... -> 00:01 -> DONE cleanly.
        let remaining_secs = remaining.as_secs() + u64::from(remaining.subsec_nanos() > 0);
        let eta = Local::now() + ChronoDuration::seconds(remaining_secs as i64);
        self.entries[self.current_index].update_progress(remaining_secs, eta);

        None
    }

    /// Computes an optimal sleep/poll duration so the event loop wakes up right on
    /// the next second boundary without busy-spinning CPU.
    pub fn poll_timeout(&self) -> Duration {
        const MAX_POLL: Duration = Duration::from_millis(100);
        if self.paused || self.is_finished() {
            return MAX_POLL;
        }
        let Some(deadline) = self.deadline else {
            return MAX_POLL;
        };
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            return Duration::ZERO;
        }
        let subsec = Duration::from_nanos(u64::from(remaining.subsec_nanos()));
        let until_next_boundary = if subsec.is_zero() {
            MAX_POLL
        } else {
            subsec.min(MAX_POLL)
        };
        until_next_boundary.max(Duration::from_millis(10))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_mm_ss_and_hh_mm_ss() {
        let short = TimerEntry::from_spec(TimerSpec::new(125, "Short".into(), None));
        assert_eq!(short.formatted_remaining(), "02:05");

        let long = TimerEntry::from_spec(TimerSpec::new(4805, "Long".into(), None));
        assert_eq!(long.formatted_remaining(), "01:20:05");
    }

    #[test]
    fn urgency_thresholds_match_python() {
        let mut entry = TimerEntry::from_spec(TimerSpec::new(15, "Test".into(), None));
        assert_eq!(entry.urgency(), TimerUrgency::Normal);

        entry.update_progress(9, Local::now());
        assert_eq!(entry.urgency(), TimerUrgency::Warning);

        entry.update_progress(2, Local::now());
        assert_eq!(entry.urgency(), TimerUrgency::Critical);
    }

    #[test]
    fn zero_second_interval_completes_immediately() {
        let mut session = IntervalSession::new(vec![
            TimerSpec::new(0, "Instant".into(), Some("bowl".into())),
            TimerSpec::new(10, "Next".into(), None),
        ]);
        let completed = session.tick().expect("first interval should complete");
        assert_eq!(completed.ringtone.as_deref(), Some("bowl"));
        assert!(!completed.is_final);
        assert!(session.entries()[0].is_done());
        assert_eq!(session.current_index(), 1);
    }

    #[test]
    fn pause_and_resume_preserves_remaining_time() {
        let mut session = IntervalSession::new(vec![TimerSpec::new(30, "Meditate".into(), None)]);
        assert!(!session.is_paused());
        assert!(session.toggle_pause());
        assert!(session.is_paused());
        assert!(session.tick().is_none());
        assert!(!session.toggle_pause());
        assert!(!session.is_paused());
    }
}
