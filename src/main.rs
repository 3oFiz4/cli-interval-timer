mod app;
mod audio;
mod config;
mod input;
mod notify;
mod parser;
mod template;
mod timer;
mod ui;

use app::TimerApp;
use audio::RodioAlarmPlayer;
use config::AppPaths;
use notify::DesktopNotifier;
use parser::TimerParser;
use std::env;
use std::process;
use template::JsonTemplateStore;
use ui::TerminalTableRenderer;

fn main() {
    let paths = AppPaths::discover();
    let storage = Box::new(JsonTemplateStore::new(paths.template_file().to_path_buf()));
    let parser = TimerParser::new();
    let audio = Box::new(RodioAlarmPlayer::new(paths.ringtone_dir().to_path_buf()));
    let notifier = Box::new(DesktopNotifier::new());
    let renderer = Box::new(TerminalTableRenderer::new());

    let mut app = TimerApp::new(storage, parser, audio, notifier, renderer);
    let args: Vec<String> = env::args().skip(1).collect();

    if let Err(err) = app.run(&args) {
        eprintln!("Error: {err}");
        process::exit(1);
    }
}
