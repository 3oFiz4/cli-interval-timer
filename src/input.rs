use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal;
use std::io;
use std::time::Duration;

/// High-level user commands translated from keyboard events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlAction {
    TogglePause,
    StopAlarm,
    ForceQuit,
    RequestInterrupt,
    ConfirmYes,
    ConfirmNo,
}

/// RAII controller that enables terminal raw mode for instant, event-driven
/// key handling and guarantees cleanup on drop.
pub struct InputController {
    raw_enabled: bool,
}

impl InputController {
    pub fn acquire() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        Ok(Self { raw_enabled: true })
    }

    /// Waits up to `timeout` for a keyboard event without busy-looping the CPU.
    pub fn poll_action(
        &self,
        timeout: Duration,
        confirming_quit: bool,
    ) -> io::Result<Option<ControlAction>> {
        if !event::poll(timeout)? {
            return Ok(None);
        }

        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                return Ok(None);
            }

            if confirming_quit {
                return Ok(match key.code {
                    KeyCode::Char('y') | KeyCode::Char('Y') => Some(ControlAction::ConfirmYes),
                    KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                        Some(ControlAction::ConfirmNo)
                    }
                    KeyCode::Char('c') if key.modifiers.contains(KeyModifiers::CONTROL) => {
                        Some(ControlAction::ConfirmYes)
                    }
                    _ => None,
                });
            }

            if key.modifiers.contains(KeyModifiers::CONTROL)
                && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C'))
            {
                return Ok(Some(ControlAction::RequestInterrupt));
            }

            return Ok(match key.code {
                KeyCode::Char('w') | KeyCode::Char('W') => Some(ControlAction::TogglePause),
                KeyCode::Esc => Some(ControlAction::StopAlarm),
                KeyCode::Char('q') | KeyCode::Char('Q') => Some(ControlAction::ForceQuit),
                _ => None,
            });
        }

        Ok(None)
    }
}

impl Drop for InputController {
    fn drop(&mut self) {
        if self.raw_enabled {
            let _ = terminal::disable_raw_mode();
            self.raw_enabled = false;
        }
    }
}
