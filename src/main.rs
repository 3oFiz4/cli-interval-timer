mod app;
mod audio;
mod config;
mod input;
mod parser;
mod template;
mod timer;
mod ui;

use app::TimerApp;
use audio::RodioAlarmPlayer;
use config::AppPaths;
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
    let renderer = Box::new(TerminalTableRenderer::new());

    let mut app = TimerApp::new(storage, parser, audio, renderer);
    let args: Vec<String> = env::args().skip(1).collect();

    if let Err(err) = app.run(&args) {
        eprintln!("Error: {err}");
        process::exit(1);
    }
}
