use crate::timer::{IntervalSession, TimerUrgency};
use crossterm::cursor::{Hide, MoveToColumn, MoveUp, Show};
use crossterm::style::{Attribute, Color, Print, ResetColor, SetAttribute, SetForegroundColor};
use crossterm::terminal::{Clear, ClearType};
use crossterm::QueueableCommand;
use std::io::{self, BufWriter, Stdout, Write};

/// Polymorphic rendering interface for displaying the live interval table.
pub trait Renderer {
    fn render(
        &mut self,
        session: &IntervalSession,
        status_message: Option<&str>,
        confirming_quit: bool,
    ) -> io::Result<()>;
    fn finish(&mut self, final_message: Option<&str>) -> io::Result<()>;
}

/// Flicker-free buffered ANSI table renderer using single-flush `crossterm` queues.
pub struct TerminalTableRenderer {
    out: BufWriter<Stdout>,
    last_line_count: u16,
    cursor_hidden: bool,
}

impl TerminalTableRenderer {
    pub fn new() -> Self {
        Self {
            out: BufWriter::with_capacity(4096, io::stdout()),
            last_line_count: 0,
            cursor_hidden: false,
        }
    }

    fn write_line_end(&mut self) -> io::Result<()> {
        self.out
            .queue(Clear(ClearType::UntilNewLine))?
            .queue(Print("\r\n"))?;
        Ok(())
    }
}

impl Default for TerminalTableRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl Renderer for TerminalTableRenderer {
    fn render(
        &mut self,
        session: &IntervalSession,
        status_message: Option<&str>,
        confirming_quit: bool,
    ) -> io::Result<()> {
        if !self.cursor_hidden {
            self.out.queue(Hide)?;
            self.cursor_hidden = true;
        }

        if self.last_line_count > 0 {
            self.out
                .queue(MoveUp(self.last_line_count))?
                .queue(MoveToColumn(0))?;
        }

        let entries = session.entries();
        let seq_w = entries.len().to_string().len().max(3);
        let label_w = entries
            .iter()
            .map(|e| e.label().chars().count())
            .max()
            .unwrap_or(5)
            .max(5);
        let time_w = 9usize; // fits "Time Left" and "HH:MM:SS"
        let eta_w = 8usize; // fits "HH:MM:SS"

        let mut lines: u16 = 0;

        // Header row
        self.out
            .queue(SetAttribute(Attribute::Bold))?
            .queue(Print(format!(
                " {:<seq_w$}   {:<label_w$}   {:<time_w$}   {:<eta_w$}",
                "Seq", "Label", "Time Left", "ETA"
            )))?
            .queue(SetAttribute(Attribute::Reset))?;
        self.write_line_end()?;
        lines += 1;

        // Separator
        let sep_len = seq_w + label_w + time_w + eta_w + 11;
        self.out
            .queue(SetForegroundColor(Color::DarkGrey))?
            .queue(Print(format!(" {}", "-".repeat(sep_len))))?
            .queue(ResetColor)?;
        self.write_line_end()?;
        lines += 1;

        // Data rows
        for (idx, entry) in entries.iter().enumerate() {
            let seq_str = (idx + 1).to_string();
            let is_active = idx == session.current_index() && !entry.is_done();

            self.out
                .queue(SetAttribute(Attribute::Bold))?
                .queue(Print(format!(" {:<seq_w$}   ", seq_str)))?
                .queue(SetAttribute(Attribute::Reset))?;

            if is_active {
                self.out
                    .queue(SetForegroundColor(Color::Cyan))?
                    .queue(Print(format!("{:<label_w$}   ", entry.label())))?
                    .queue(ResetColor)?;
            } else {
                self.out
                    .queue(Print(format!("{:<label_w$}   ", entry.label())))?;
            }

            if entry.is_done() {
                self.out
                    .queue(SetForegroundColor(Color::Green))?
                    .queue(Print(format!("{:<time_w$}   ", "✓ Done")))?
                    .queue(ResetColor)?;
            } else {
                let color = match entry.urgency() {
                    TimerUrgency::Critical => Color::Red,
                    TimerUrgency::Warning => Color::Yellow,
                    TimerUrgency::Normal => Color::Green,
                };
                self.out
                    .queue(SetForegroundColor(color))?
                    .queue(Print(format!("{:<time_w$}   ", entry.formatted_remaining())))?
                    .queue(ResetColor)?;
            }

            self.out
                .queue(Print(format!("{:<eta_w$}", entry.formatted_eta())))?;
            self.write_line_end()?;
            lines += 1;
        }

        // Blank separator
        self.write_line_end()?;
        lines += 1;

        // Status / Controls line
        if confirming_quit {
            self.out
                .queue(SetForegroundColor(Color::Yellow))?
                .queue(SetAttribute(Attribute::Bold))?
                .queue(Print(" Terminate timer? [Y/N] "))?
                .queue(SetAttribute(Attribute::Reset))?
                .queue(ResetColor)?;
        } else if let Some(msg) = status_message {
            self.out
                .queue(SetForegroundColor(Color::Yellow))?
                .queue(Print(format!(" {msg}")))?
                .queue(ResetColor)?;
        } else if session.is_paused() {
            self.out
                .queue(SetForegroundColor(Color::Yellow))?
                .queue(Print(" [PAUSED] Press W to resume | Q to quit"))?
                .queue(ResetColor)?;
        } else {
            self.out
                .queue(SetForegroundColor(Color::DarkGrey))?
                .queue(Print(
                    " [W] Pause/Resume  [Esc] Stop alarm  [Q] Force quit  [Ctrl+C] Quit prompt",
                ))?
                .queue(ResetColor)?;
        }
        self.write_line_end()?;
        lines += 1;

        // Clear any leftover lines from a taller previous frame.
        if self.last_line_count > lines {
            let extra = self.last_line_count - lines;
            for _ in 0..extra {
                self.write_line_end()?;
            }
            self.out.queue(MoveUp(extra))?;
        }

        self.last_line_count = lines;
        self.out.flush()
    }

    fn finish(&mut self, final_message: Option<&str>) -> io::Result<()> {
        if let Some(msg) = final_message {
            self.out.queue(Print(format!(" {msg}\r\n")))?;
        }
        if self.cursor_hidden {
            self.out.queue(Show)?;
            self.cursor_hidden = false;
        }
        self.out.flush()
    }
}

impl Drop for TerminalTableRenderer {
    fn drop(&mut self) {
        if self.cursor_hidden {
            let _ = self.out.queue(Show);
            let _ = self.out.flush();
            self.cursor_hidden = false;
        }
    }
}
