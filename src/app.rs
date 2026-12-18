use crate::audio::AlarmPlayer;
use crate::input::{ControlAction, InputController};
use crate::parser::TimerParser;
use crate::template::TemplateStorage;
use crate::timer::IntervalSession;
use crate::ui::Renderer;

/// Top-level application object composing storage, parser, audio player, and renderer.
pub struct TimerApp {
    storage: Box<dyn TemplateStorage>,
    parser: TimerParser,
    audio: Box<dyn AlarmPlayer>,
    renderer: Box<dyn Renderer>,
}

impl TimerApp {
    pub fn new(
        storage: Box<dyn TemplateStorage>,
        parser: TimerParser,
        audio: Box<dyn AlarmPlayer>,
        renderer: Box<dyn Renderer>,
    ) -> Self {
        Self {
            storage,
            parser,
            audio,
            renderer,
        }
    }

    pub fn run(&mut self, args: &[String]) -> Result<(), String> {
        if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
            Self::print_usage();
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

            // Validate syntax before saving.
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

        self.run_session(IntervalSession::new(specs))
    }

    fn run_session(&mut self, mut session: IntervalSession) -> Result<(), String> {
        let input = InputController::acquire()
            .map_err(|e| format!("Failed to initialize terminal input: {e}"))?;

        let mut status_message: Option<String> = None;
        let mut confirming_quit = false;

        self.renderer
            .render(&session, status_message.as_deref(), confirming_quit)
            .map_err(|e| format!("Render error: {e}"))?;

        let final_exit_msg = loop {
            if let Some(completed) = session.tick() {
                if completed.is_final {
                    self.audio.play_loop(completed.ringtone.as_deref());
                    status_message = Some(
                        "Final alarm is looping. Press ESC to stop, W to pause/resume, Q to quit."
                            .to_string(),
                    );
                } else {
                    self.audio.play_once(completed.ringtone.as_deref());
                }
            }

            self.renderer
                .render(&session, status_message.as_deref(), confirming_quit)
                .map_err(|e| format!("Render error: {e}"))?;

            // If all timers are finished and no looping alarm is active, exit cleanly.
            if session.is_finished() && !self.audio.is_looping() {
                break Some("All intervals completed.");
            }

            let timeout = session.poll_timeout();
            if let Some(action) = input
                .poll_action(timeout, confirming_quit)
                .map_err(|e| format!("Input error: {e}"))?
            {
                match action {
                    ControlAction::TogglePause => {
                        let paused = session.toggle_pause();
                        status_message = Some(if paused {
                            "Paused. Press W to resume.".to_string()
                        } else {
                            "Resumed.".to_string()
                        });
                    }
                    ControlAction::StopAlarm => {
                        if self.audio.is_looping() {
                            self.audio.stop();
                            break Some("Looping alarm stopped.");
                        }
                    }
                    ControlAction::ForceQuit => {
                        self.audio.stop();
                        break Some("Force quit.");
                    }
                    ControlAction::RequestInterrupt => {
                        confirming_quit = true;
                    }
                    ControlAction::ConfirmYes => {
                        self.audio.stop();
                        break Some("Interrupted.");
                    }
                    ControlAction::ConfirmNo => {
                        confirming_quit = false;
                        status_message = Some("Termination cancelled.".to_string());
                    }
                }
            }
        };

        // Drop raw mode before printing final message.
        drop(input);
        self.renderer
            .finish(final_exit_msg)
            .map_err(|e| format!("Cleanup error: {e}"))?;

        Ok(())
    }

    fn print_usage() {
        println!(
            "Usage:\n\
             \x20 timer <duration>'<label>'[<ringtone>]; ...\n\
             \x20 timer --save-template <name> <sequence>\n\
             \x20 timer -l | --list\n\
             \x20 timer {{template_name}}\n\n\
             Examples:\n\
             \x20 timer 1h20m'X'[bowl]\n\
             \x20 timer \"1h20m'X'[bowl]; 5m'Y'[bell]\"\n\
             \x20 timer --save-template meditation \"10s'Ready'[bowl]; 30m'Session'[tingle]\"\n\
             \x20 timer {{meditation}}\n\n\
             Controls:\n\
             \x20 W           Pause / Resume\n\
             \x20 Esc         Stop looping final alarm\n\
             \x20 Q           Force quit\n\
             \x20 Ctrl+C Y/N  Prompt to terminate"
        );
    }
}
