use crate::audio::AlarmPlayer;
use crate::input::{ControlAction, InputController};
use crate::notify::Notifier;
use crate::parser::TimerParser;
use crate::template::TemplateStorage;
use crate::timer::IntervalSession;
use crate::ui::{InputMode, InputPrompt, Renderer};
use std::collections::BTreeMap;

/// Top-level application object composing storage, parser, audio player, notifier, and renderer.
pub struct TimerApp {
    storage: Box<dyn TemplateStorage>,
    parser: TimerParser,
    audio: Box<dyn AlarmPlayer>,
    notifier: Box<dyn Notifier>,
    renderer: Box<dyn Renderer>,
}

impl TimerApp {
    pub fn new(
        storage: Box<dyn TemplateStorage>,
        parser: TimerParser,
        audio: Box<dyn AlarmPlayer>,
        notifier: Box<dyn Notifier>,
        renderer: Box<dyn Renderer>,
    ) -> Self {
        Self {
            storage,
            parser,
            audio,
            notifier,
            renderer,
        }
    }

    pub fn run(&mut self, args: &[String]) -> Result<(), String> {
        if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
            self.renderer
                .render_help()
                .map_err(|e| format!("Failed to render help: {e}"))?;
            return Ok(());
        }

        let mut templates = self.storage.load()?;

        // List templates: `-l` or `--list`
        if args.iter().any(|a| a == "-l" || a == "--list") {
            if templates.is_empty() {
                println!("No templates found.");
            } else {
                println!("Available templates:");
                for (name, val) in &templates {
                    println!("{{{name}}}: {val}");
                }
            }
            return Ok(());
        }

        // Save template: `--save-template <name> <intervals...>`
        if let Some(idx) = args.iter().position(|a| a == "--save-template") {
            let name = args
                .get(idx + 1)
                .ok_or_else(|| "Template name is missing after --save-template".to_string())?
                .clone();
            let raw_input: String = args
                .iter()
                .enumerate()
                .filter(|(i, arg)| *i != idx && *i != idx + 1 && !arg.starts_with("--"))
                .map(|(_, arg)| arg.as_str())
                .collect::<Vec<_>>()
                .join(" ");

            if raw_input.trim().is_empty() {
                return Err("No timer sequence provided for --save-template".to_string());
            }

            self.parser
                .parse_sequence(&raw_input)
                .map_err(|e| format!("Invalid template syntax: {e}"))?;

            templates.insert(name.clone(), raw_input);
            self.storage.save(&templates)?;
            println!("Template {{{name}}} saved.");
            return Ok(());
        }

        let raw_sequence: String = args
            .iter()
            .filter(|a| !a.starts_with("--"))
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(" ");

        let expanded = self.parser.expand_templates(&raw_sequence, &templates);
        let specs = self
            .parser
            .parse_sequence(&expanded)
            .map_err(|e| format!("Error parsing: {e}"))?;

        self.run_session(IntervalSession::new(specs), &templates)
    }

    fn run_session(
        &mut self,
        mut session: IntervalSession,
        templates: &BTreeMap<String, String>,
    ) -> Result<(), String> {
        let mut input = InputController::acquire()
            .map_err(|e| format!("Failed to initialize terminal input: {e}"))?;

        let mut status_message: Option<String> = None;
        let mut input_mode: Option<InputMode> = None;
        let mut input_buffer = String::new();

        let final_exit_msg = loop {
            for completed in session.tick() {
                self.notifier.notify_interval_complete(
                    &completed.label,
                    completed.is_final,
                    completed.ringtone.is_some(),
                );
                if completed.is_final {
                    self.audio.play_loop(completed.ringtone.as_deref());
                    status_message = Some(
                        "Final alarm is looping. Press 'q' to quit or 'a' to add a new timer."
                            .to_string(),
                    );
                } else {
                    self.audio.play_once(completed.ringtone.as_deref());
                }
            }

            let prompt = input_mode.map(|mode| InputPrompt {
                mode,
                buffer: input_buffer.as_str(),
            });

            self.renderer
                .render(&session, status_message.as_deref(), prompt)
                .map_err(|e| format!("Render error: {e}"))?;

            // Exit cleanly if all timers completed and no looping alarm is active (and not typing).
            if session.all_finished() && !self.audio.is_looping() && input_mode.is_none() {
                break Some("All intervals completed.");
            }

            let timeout = session.poll_timeout();
            if let Some(action) = input
                .poll_action(timeout, input_mode.is_some())
                .map_err(|e| format!("Input error: {e}"))?
            {
                match action {
                    ControlAction::MoveDown => session.move_down(),
                    ControlAction::MoveUp => session.move_up(),
                    ControlAction::JumpTop => session.jump_top(),
                    ControlAction::JumpBottom => session.jump_bottom(),
                    ControlAction::TogglePauseSelected => {
                        match session.toggle_pause_selected() {
                            Some((label, true)) => {
                                status_message = Some(format!("Paused '{label}'."));
                            }
                            Some((label, false)) => {
                                status_message = Some(format!("Resumed '{label}'."));
                            }
                            None => {
                                status_message = Some(
                                    "Selected timer cannot be paused (queued or done).".to_string(),
                                );
                            }
                        }
                    }
                    ControlAction::TogglePauseAll => match session.toggle_pause_all() {
                        Some(true) => {
                            status_message = Some("Paused all timers.".to_string());
                        }
                        Some(false) => {
                            status_message = Some("Resumed all timers.".to_string());
                        }
                        None => {
                            status_message = Some("No active timers to pause/resume.".to_string());
                        }
                    },
                    ControlAction::StartAppendInput => {
                        input_mode = Some(InputMode::Append);
                        input_buffer.clear();
                    }
                    ControlAction::StartChainInput => {
                        input_mode = Some(InputMode::Chain);
                        input_buffer.clear();
                    }
                    ControlAction::DeleteSelected => {
                        if let Some(label) = session.delete_selected() {
                            status_message = Some(format!("Removed '{label}'."));
                            if session.entries().is_empty() {
                                self.audio.stop();
                            }
                        }
                    }
                    ControlAction::InputChar(ch) => {
                        input_buffer.push(ch);
                    }
                    ControlAction::InputBackspace => {
                        input_buffer.pop();
                    }
                    ControlAction::InputCancel => {
                        input_mode = None;
                        input_buffer.clear();
                        status_message = Some("Cancelled.".to_string());
                    }
                    ControlAction::InputSubmit => {
                        if let Some(mode) = input_mode.take() {
                            let raw = input_buffer.trim().to_string();
                            input_buffer.clear();
                            if !raw.is_empty() {
                                let expanded = self.parser.expand_templates(&raw, templates);
                                match self.parser.parse_sequence(&expanded) {
                                    Ok(specs) => {
                                        let count = specs.len();
                                        if self.audio.is_looping() {
                                            self.audio.stop();
                                        }
                                        match mode {
                                            InputMode::Append => {
                                                session.append_parallel(specs);
                                                status_message = Some(format!(
                                                    "Appended {count} parallel timer(s)."
                                                ));
                                            }
                                            InputMode::Chain => {
                                                session.chain_after_selected(specs);
                                                status_message = Some(format!(
                                                    "Chained {count} sequential timer(s)."
                                                ));
                                            }
                                        }
                                    }
                                    Err(e) => {
                                        status_message = Some(format!("Parse error: {e}"));
                                    }
                                }
                            }
                        }
                    }
                    ControlAction::StopAlarm => {
                        if self.audio.is_looping() {
                            self.audio.stop();
                            break Some("Looping alarm stopped.");
                        }
                    }
                    ControlAction::Quit => {
                        self.audio.stop();
                        break Some("Quit.");
                    }
                }
            }
        };

        drop(input);
        self.renderer
            .finish(final_exit_msg)
            .map_err(|e| format!("Cleanup error: {e}"))?;

        Ok(())
    }
}
