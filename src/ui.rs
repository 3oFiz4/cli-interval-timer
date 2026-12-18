use crate::timer::{IntervalSession, TimerUrgency};
use crossterm::cursor::{Hide, MoveToColumn, MoveUp, Show};
use crossterm::style::{
    Attribute, Color, Print, ResetColor, SetAttribute, SetBackgroundColor, SetForegroundColor,
};
use crossterm::terminal::{Clear, ClearType};
use crossterm::QueueableCommand;
use std::io::{self, BufWriter, Stdout, Write};

/// Subtle 10% blue / 90% transparent dark-blue tint for the selected timer row.
const SELECTED_BG: Color = Color::Rgb {
    r: 22,
    g: 36,
    b: 64,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Append,
    Chain,
}

#[derive(Debug, Clone, Copy)]
pub struct InputPrompt<'a> {
    pub mode: InputMode,
    pub buffer: &'a str,
}

/// Polymorphic rendering interface for displaying the live interval table and help.
pub trait Renderer {
    fn render(
        &mut self,
        session: &IntervalSession,
        status_message: Option<&str>,
        input_prompt: Option<InputPrompt<'_>>,
    ) -> io::Result<()>;
    fn finish(&mut self, final_message: Option<&str>) -> io::Result<()>;
    fn render_help(&mut self) -> io::Result<()>;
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
            .queue(ResetColor)?
            .queue(Clear(ClearType::UntilNewLine))?
            .queue(Print("\r\n"))?;
        Ok(())
    }

    fn write_help_section(&mut self, title: &str) -> io::Result<()> {
        self.out
            .queue(SetAttribute(Attribute::Bold))?
            .queue(SetForegroundColor(Color::Blue))?
            .queue(Print(format!("  {title}\n")))?
            .queue(SetAttribute(Attribute::Reset))?
            .queue(ResetColor)?;
        Ok(())
    }

    fn write_help_kv(&mut self, key: &str, key_color: Color, desc: &str) -> io::Result<()> {
        self.out
            .queue(Print("    "))?
            .queue(SetAttribute(Attribute::Bold))?
            .queue(SetForegroundColor(key_color))?
            .queue(Print(format!("{key:<17}")))?
            .queue(SetAttribute(Attribute::Reset))?
            .queue(ResetColor)?
            .queue(Print(format!("{desc}\n")))?;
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
        input_prompt: Option<InputPrompt<'_>>,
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
        let selected_idx = session.selected_index();

        let seq_w = entries.len().to_string().len().max(3);
        let label_w = entries
            .iter()
            .map(|e| e.label().chars().count())
            .max()
            .unwrap_or(5)
            .max(5);
        let time_w = 9usize; // fits "Time Left" and "HH:MM:SS"
        let eta_w = 8usize; // fits "HH:MM:SS"
        let state_w = 11usize; // fits "Chained #99"

        let mut lines: u16 = 0;

        // Header row
        self.out
            .queue(SetAttribute(Attribute::Bold))?
            .queue(Print(format!(
                "  {:<seq_w$}   {:<label_w$}   {:<time_w$}   {:<eta_w$}   {:<state_w$}",
                "Seq", "Label", "Time Left", "ETA", "State"
            )))?
            .queue(SetAttribute(Attribute::Reset))?;
        self.write_line_end()?;
        lines += 1;

        // Separator
        let sep_len = seq_w + label_w + time_w + eta_w + state_w + 15;
        self.out
            .queue(SetForegroundColor(Color::DarkGrey))?
            .queue(Print(format!(" {}", "-".repeat(sep_len))))?;
        self.write_line_end()?;
        lines += 1;

        if entries.is_empty() {
            self.out
                .queue(SetForegroundColor(Color::DarkGrey))?
                .queue(Print("  (no timers — press 'a' to append a new timer)"))?;
            self.write_line_end()?;
            lines += 1;
        } else {
            for (idx, entry) in entries.iter().enumerate() {
                let is_selected = idx == selected_idx;
                let seq_str = (idx + 1).to_string();

                if is_selected {
                    self.out.queue(SetBackgroundColor(SELECTED_BG))?;
                }

                // Selection marker + sequence
                let marker = if is_selected { "▸" } else { " " };
                self.out
                    .queue(SetAttribute(Attribute::Bold))?
                    .queue(SetForegroundColor(if is_selected {
                        Color::Cyan
                    } else {
                        Color::Reset
                    }))?
                    .queue(Print(format!("{marker} {:<seq_w$}   ", seq_str)))?
                    .queue(SetAttribute(Attribute::NormalIntensity))?;

                // Label
                self.out
                    .queue(SetForegroundColor(if is_selected {
                        Color::White
                    } else if entry.is_running() {
                        Color::Cyan
                    } else {
                        Color::Reset
                    }))?
                    .queue(Print(format!("{:<label_w$}   ", entry.label())))?;

                // Time Left
                let time_color = if entry.is_done() {
                    Color::Green
                } else if entry.is_paused() {
                    Color::Yellow
                } else if entry.is_queued() {
                    Color::DarkGrey
                } else {
                    match entry.urgency() {
                        TimerUrgency::Critical => Color::Red,
                        TimerUrgency::Warning => Color::Yellow,
                        TimerUrgency::Normal => Color::Green,
                    }
                };
                self.out
                    .queue(SetForegroundColor(time_color))?
                    .queue(Print(format!("{:<time_w$}   ", entry.formatted_remaining())))?;

                // ETA
                self.out
                    .queue(SetForegroundColor(Color::Reset))?
                    .queue(Print(format!("{:<eta_w$}   ", entry.formatted_eta())))?;

                // State
                let (state_text, state_color) = if entry.is_done() {
                    ("Done".to_string(), Color::Green)
                } else if entry.is_paused() {
                    ("Paused".to_string(), Color::Yellow)
                } else if entry.is_queued() {
                    let text = match session.chain_parent_seq(entry) {
                        Some(parent_seq) => format!("Chain #{parent_seq}"),
                        None => "Queued".to_string(),
                    };
                    (text, Color::Cyan)
                } else {
                    ("Running".to_string(), Color::Green)
                };

                self.out
                    .queue(SetForegroundColor(state_color))?
                    .queue(Print(format!("{:<state_w$} ", state_text)))?;

                self.write_line_end()?;
                lines += 1;
            }
        }

        // Blank separator
        self.write_line_end()?;
        lines += 1;

        // Live input prompt or status message line
        if let Some(prompt) = input_prompt {
            let (tag, tag_color) = match prompt.mode {
                InputMode::Append => ("Append (parallel)", Color::Green),
                InputMode::Chain => ("Chain (sequential)", Color::Cyan),
            };
            self.out
                .queue(SetAttribute(Attribute::Bold))?
                .queue(SetForegroundColor(tag_color))?
                .queue(Print(format!(" {tag}> ")))?
                .queue(SetAttribute(Attribute::Reset))?
                .queue(SetForegroundColor(Color::White))?
                .queue(Print(prompt.buffer))?
                .queue(SetForegroundColor(Color::Cyan))?
                .queue(Print("█"))?
                .queue(SetForegroundColor(Color::DarkGrey))?
                .queue(Print("  (enter to add, esc to cancel)"))?;
            self.write_line_end()?;
            lines += 1;
        } else if let Some(msg) = status_message {
            self.out
                .queue(SetForegroundColor(Color::Yellow))?
                .queue(Print(format!(" {msg}")))?;
            self.write_line_end()?;
            lines += 1;
        }

        // Controls line: ALWAYS visible (including when paused or showing status)
        self.out
            .queue(SetForegroundColor(Color::DarkGrey))?
            .queue(Print(
                " [j/k] move  [gg/K, G/J] top/bot  [w/l] pause  [W/L] pause all  [a] append  [c] chain  [d] del  [q] quit",
            ))?;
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

    fn render_help(&mut self) -> io::Result<()> {
        let version = env!("CARGO_PKG_VERSION");
        let bin = invoked_command_name();

        // Header banner
        self.out
            .queue(SetAttribute(Attribute::Bold))?
            .queue(SetForegroundColor(Color::Cyan))?
            .queue(Print(format!("\n  cli-interval-timer v{version}\n")))?
            .queue(SetAttribute(Attribute::Reset))?
            .queue(SetForegroundColor(Color::DarkGrey))?
            .queue(Print(
                "  High-performance, drift-free CLI interval timer written in Rust.\n\n",
            ))?
            .queue(ResetColor)?;

        // USAGE
        self.write_help_section("USAGE")?;
        self.out
            .queue(Print("    "))?
            .queue(SetForegroundColor(Color::Green))?
            .queue(Print(format!("{bin} ")))?
            .queue(SetForegroundColor(Color::Yellow))?
            .queue(Print("<duration>"))?
            .queue(SetForegroundColor(Color::Cyan))?
            .queue(Print("['label']"))?
            .queue(SetForegroundColor(Color::Magenta))?
            .queue(Print("[[ringtone]]"))?
            .queue(SetForegroundColor(Color::DarkGrey))?
            .queue(Print("[ - ...]"))?
            .queue(ResetColor)?
            .queue(Print("\n"))?;
        self.out
            .queue(Print("    "))?
            .queue(SetForegroundColor(Color::Green))?
            .queue(Print(format!("{bin} ")))?
            .queue(SetForegroundColor(Color::Yellow))?
            .queue(Print("{template_name}"))?
            .queue(ResetColor)?
            .queue(Print("\n"))?;
        self.out
            .queue(Print("    "))?
            .queue(SetForegroundColor(Color::Green))?
            .queue(Print(format!("{bin} ")))?
            .queue(SetForegroundColor(Color::Cyan))?
            .queue(Print("--save-template "))?
            .queue(SetForegroundColor(Color::Yellow))?
            .queue(Print("<name> <sequence>"))?
            .queue(ResetColor)?
            .queue(Print("\n"))?;
        self.out
            .queue(Print("    "))?
            .queue(SetForegroundColor(Color::Green))?
            .queue(Print(format!("{bin} ")))?
            .queue(SetForegroundColor(Color::Cyan))?
            .queue(Print("-l"))?
            .queue(SetForegroundColor(Color::DarkGrey))?
            .queue(Print(" | "))?
            .queue(SetForegroundColor(Color::Cyan))?
            .queue(Print("--list"))?
            .queue(ResetColor)?
            .queue(Print("\n\n"))?;

        // INTERVAL SYNTAX
        self.write_help_section("INTERVAL SYNTAX")?;
        self.write_help_kv(
            "<duration>",
            Color::Yellow,
            "Combine h/m/s (1h20m, 1.5h, 45s) or colon format (05:30, 1:20:00).",
        )?;
        self.write_help_kv(
            "'label'",
            Color::Cyan,
            "Optional display name (quoted or unquoted). Defaults to 'Timer'.",
        )?;
        self.write_help_kv(
            "[ringtone]",
            Color::Magenta,
            "Optional alarm prefix from ringtone/ (.wav or .mp3). Defaults to first file.",
        )?;
        self.write_help_kv(
            "-",
            Color::White,
            "Chains multiple timers sequentially (e.g. 25m'Focus' - 5m'Break').",
        )?;
        self.out.queue(Print("\n"))?;

        // OPTIONS
        self.write_help_section("OPTIONS")?;
        self.write_help_kv(
            "-l, --list",
            Color::Cyan,
            "List all saved templates stored in template.json.",
        )?;
        self.write_help_kv(
            "--save-template",
            Color::Cyan,
            "Validate and save a timer sequence under a reusable template name.",
        )?;
        self.write_help_kv(
            "-h, --help",
            Color::Cyan,
            "Show this detailed help guide.",
        )?;
        self.out.queue(Print("\n"))?;

        // EXAMPLES
        self.write_help_section("EXAMPLES")?;
        let examples = [
            (
                "Simple 5-minute countdown (default label & alarm)",
                format!("{bin} 5m"),
            ),
            (
                "Single labeled timer with a specific ringtone",
                format!("{bin} 1h20m'Meditation'[bowl]"),
            ),
            (
                "Pomodoro cycle (focus + break)",
                format!("{bin} 25m'Focus'[bowl] - 5m'Short Break'[bell]"),
            ),
            (
                "Multi-stage session with different alarms",
                format!(
                    "{bin} 10s'Ready'[bowl] - 30m'Session 1'[bowl] - 30m'Session 2'[tingle]"
                ),
            ),
            (
                "Save a reusable template",
                format!(
                    "{bin} --save-template pomodoro 25m'Focus'[bowl] - 5m'Break'[bell]"
                ),
            ),
            ("List all saved templates", format!("{bin} -l")),
            ("Run a saved template", format!("{bin} {{meditation_hour}}")),
            (
                "Combine a saved template with an extra interval",
                format!("{bin} {{meditation_hour}} - 5m'Cooldown'[bell]"),
            ),
        ];

        for (desc, cmd) in examples {
            self.out
                .queue(SetForegroundColor(Color::DarkGrey))?
                .queue(Print(format!("    # {desc}\n")))?
                .queue(SetForegroundColor(Color::Green))?
                .queue(Print(format!("    {cmd}\n\n")))?
                .queue(ResetColor)?;
        }

        // LIVE CONTROLS
        self.write_help_section("LIVE CONTROLS")?;
        self.write_help_kv("j / k", Color::Cyan, "Move selection down / up in the timer stack.")?;
        self.write_help_kv("gg / K", Color::Cyan, "Jump to the top of the timer stack.")?;
        self.write_help_kv("G / J", Color::Cyan, "Jump to the bottom of the timer stack.")?;
        self.write_help_kv("w / l", Color::Yellow, "Pause or resume the selected timer.")?;
        self.write_help_kv("W / L", Color::Yellow, "Pause or resume all timers at once (Shift+W / Shift+L).")?;
        self.write_help_kv("a", Color::Green, "Append a new timer running in parallel.")?;
        self.write_help_kv("c", Color::Green, "Chain a new timer sequentially after the selected timer.")?;
        self.write_help_kv("d", Color::Red, "Delete the currently selected timer from the stack.")?;
        self.write_help_kv("q", Color::Red, "Quit immediately and stop any alarm.")?;
        self.out.queue(Print("\n"))?;

        // FILES & ENVIRONMENT
        self.write_help_section("FILES & ENVIRONMENT")?;
        self.write_help_kv(
            "ringtone/",
            Color::Magenta,
            "Folder containing .wav and .mp3 alarm audio files.",
        )?;
        self.write_help_kv(
            "template.json",
            Color::Magenta,
            "JSON file storing saved interval templates.",
        )?;
        self.write_help_kv(
            "TIMER_HOME",
            Color::Yellow,
            "Optional env var pointing to the directory with ringtone/ and template.json.",
        )?;
        self.out.queue(Print("\n"))?;

        self.out.flush()
    }
}

fn invoked_command_name() -> String {
    std::env::args()
        .next()
        .and_then(|arg| {
            std::path::Path::new(&arg)
                .file_stem()
                .and_then(|s| s.to_str())
                .map(ToOwned::to_owned)
        })
        .unwrap_or_else(|| env!("CARGO_BIN_NAME").to_string())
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
