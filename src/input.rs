use crossterm::event::{self, Event, KeyCode, KeyEventKind, KeyModifiers};
use crossterm::terminal;
use std::io;
use std::time::{Duration, Instant};

/// High-level user commands translated from keyboard events.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ControlAction {
    TogglePauseSelected,
    TogglePauseAll,
    MoveDown,
    MoveUp,
    JumpTop,
    JumpBottom,
    StartAppendInput,
    StartChainInput,
    DeleteSelected,
    StopAlarm,
    Quit,
    InputChar(char),
    InputBackspace,
    InputSubmit,
    InputCancel,
}

/// RAII controller that enables terminal raw mode for instant, event-driven
/// key handling (including multi-key sequences like `gg` and live text input).
pub struct InputController {
    raw_enabled: bool,
    pending_g_at: Option<Instant>,
}

impl InputController {
    pub fn acquire() -> io::Result<Self> {
        terminal::enable_raw_mode()?;
        Ok(Self {
            raw_enabled: true,
            pending_g_at: None,
        })
    }

    /// Waits up to `timeout` for a keyboard event without busy-looping the CPU.
    pub fn poll_action(
        &mut self,
        timeout: Duration,
        in_input_mode: bool,
    ) -> io::Result<Option<ControlAction>> {
        if let Some(ts) = self.pending_g_at {
            if ts.elapsed() > Duration::from_millis(800) {
                self.pending_g_at = None;
            }
        }

        if !event::poll(timeout)? {
            return Ok(None);
        }

        if let Event::Key(key) = event::read()? {
            if key.kind != KeyEventKind::Press {
                return Ok(None);
            }

            if key.modifiers.contains(KeyModifiers::CONTROL)
                && matches!(key.code, KeyCode::Char('c') | KeyCode::Char('C'))
            {
                self.pending_g_at = None;
                return Ok(Some(ControlAction::Quit));
            }

            if in_input_mode {
                self.pending_g_at = None;
                return Ok(match key.code {
                    KeyCode::Enter => Some(ControlAction::InputSubmit),
                    KeyCode::Esc => Some(ControlAction::InputCancel),
                    KeyCode::Backspace => Some(ControlAction::InputBackspace),
                    KeyCode::Char(c) if !key.modifiers.contains(KeyModifiers::CONTROL) => {
                        Some(ControlAction::InputChar(c))
                    }
                    _ => None,
                });
            }

            // Handle `gg` sequence for jumping to the top of the stack.
            if matches!(key.code, KeyCode::Char('g')) && !key.modifiers.contains(KeyModifiers::SHIFT)
            {
                if self.pending_g_at.take().is_some() {
                    return Ok(Some(ControlAction::JumpTop));
                }
                self.pending_g_at = Some(Instant::now());
                return Ok(None);
            } else {
                self.pending_g_at = None;
            }

            let shift = key.modifiers.contains(KeyModifiers::SHIFT);

            return Ok(match key.code {
                KeyCode::Char('w') | KeyCode::Char('l') if !shift => {
                    Some(ControlAction::TogglePauseSelected)
                }
                KeyCode::Char('W') | KeyCode::Char('L') => Some(ControlAction::TogglePauseAll),
                KeyCode::Char('w') | KeyCode::Char('l') if shift => {
                    Some(ControlAction::TogglePauseAll)
                }
                KeyCode::Char('j') if !shift => Some(ControlAction::MoveDown),
                KeyCode::Down => Some(ControlAction::MoveDown),
                KeyCode::Char('k') if !shift => Some(ControlAction::MoveUp),
                KeyCode::Up => Some(ControlAction::MoveUp),
                KeyCode::Char('K') => Some(ControlAction::JumpTop),
                KeyCode::Char('k') if shift => Some(ControlAction::JumpTop),
                KeyCode::Char('G') | KeyCode::Char('J') => Some(ControlAction::JumpBottom),
                KeyCode::Char('g') | KeyCode::Char('j') if shift => {
                    Some(ControlAction::JumpBottom)
                }
                KeyCode::Char('a') if !shift => Some(ControlAction::StartAppendInput),
                KeyCode::Char('c') if !shift => Some(ControlAction::StartChainInput),
                KeyCode::Char('d') if !shift => Some(ControlAction::DeleteSelected),
                KeyCode::Char('q') if !shift => Some(ControlAction::Quit),
                KeyCode::Esc => Some(ControlAction::StopAlarm),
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
