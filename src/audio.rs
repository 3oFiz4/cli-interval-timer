use rodio::{Decoder, OutputStream, Sink, Source};
use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::Arc;
use std::thread;

/// Polymorphic audio playback interface for interval alarms.
pub trait AlarmPlayer: Send {
    fn play_once(&self, ringtone: Option<&str>);
    fn play_loop(&self, ringtone: Option<&str>);
    fn stop(&self);
    fn is_looping(&self) -> bool;
}

enum AudioCommand {
    PlayOnce(PathBuf),
    PlayLoop(PathBuf),
    Stop,
    Shutdown,
}

/// High-performance native audio player backed by a dedicated `rodio` worker thread.
pub struct RodioAlarmPlayer {
    ringtone_dir: PathBuf,
    tx: Sender<AudioCommand>,
    looping: Arc<AtomicBool>,
}

impl RodioAlarmPlayer {
    pub fn new(ringtone_dir: PathBuf) -> Self {
        let (tx, rx) = mpsc::channel::<AudioCommand>();
        let looping = Arc::new(AtomicBool::new(false));
        let looping_worker = Arc::clone(&looping);

        thread::Builder::new()
            .name("alarm-audio".into())
            .spawn(move || {
                // Keep OutputStream alive on the dedicated audio thread.
                let audio_ctx = OutputStream::try_default().ok();
                let mut active_sinks: Vec<Sink> = Vec::new();
                let mut loop_sink: Option<Sink> = None;

                while let Ok(cmd) = rx.recv() {
                    // Reap finished one-shot sinks so memory stays bounded.
                    active_sinks.retain(|s| !s.empty());

                    match cmd {
                        AudioCommand::PlayOnce(path) => {
                            if let Some((_, ref handle)) = audio_ctx {
                                if let (Ok(file), Ok(sink)) =
                                    (File::open(&path), Sink::try_new(handle))
                                {
                                    if let Ok(source) = Decoder::new(BufReader::new(file)) {
                                        sink.append(source);
                                        active_sinks.push(sink);
                                    }
                                }
                            }
                        }
                        AudioCommand::PlayLoop(path) => {
                            if let Some(sink) = loop_sink.take() {
                                sink.stop();
                            }
                            if let Some((_, ref handle)) = audio_ctx {
                                if let (Ok(file), Ok(sink)) =
                                    (File::open(&path), Sink::try_new(handle))
                                {
                                    if let Ok(source) = Decoder::new(BufReader::new(file)) {
                                        sink.append(source.repeat_infinite());
                                        loop_sink = Some(sink);
                                        looping_worker.store(true, Ordering::Release);
                                    }
                                }
                            }
                        }
                        AudioCommand::Stop => {
                            if let Some(sink) = loop_sink.take() {
                                sink.stop();
                            }
                            for sink in active_sinks.drain(..) {
                                sink.stop();
                            }
                            looping_worker.store(false, Ordering::Release);
                        }
                        AudioCommand::Shutdown => {
                            if let Some(sink) = loop_sink.take() {
                                sink.stop();
                            }
                            for sink in active_sinks.drain(..) {
                                sink.stop();
                            }
                            looping_worker.store(false, Ordering::Release);
                            break;
                        }
                    }
                }
            })
            .expect("Failed to spawn alarm audio thread");

        Self {
            ringtone_dir,
            tx,
            looping,
        }
    }

    pub fn resolve_ringtone(&self, requested: Option<&str>) -> Option<PathBuf> {
        resolve_ringtone_in_dir(&self.ringtone_dir, requested)
    }
}

impl AlarmPlayer for RodioAlarmPlayer {
    fn play_once(&self, ringtone: Option<&str>) {
        if let Some(path) = self.resolve_ringtone(ringtone) {
            let _ = self.tx.send(AudioCommand::PlayOnce(path));
        }
    }

    fn play_loop(&self, ringtone: Option<&str>) {
        if let Some(path) = self.resolve_ringtone(ringtone) {
            self.looping.store(true, Ordering::Release);
            let _ = self.tx.send(AudioCommand::PlayLoop(path));
        }
    }

    fn stop(&self) {
        self.looping.store(false, Ordering::Release);
        let _ = self.tx.send(AudioCommand::Stop);
    }

    fn is_looping(&self) -> bool {
        self.looping.load(Ordering::Acquire)
    }
}

impl Drop for RodioAlarmPlayer {
    fn drop(&mut self) {
        let _ = self.tx.send(AudioCommand::Shutdown);
    }
}

fn resolve_ringtone_in_dir(dir: &Path, requested: Option<&str>) -> Option<PathBuf> {
    if !dir.is_dir() {
        return None;
    }
    let mut audio_files: Vec<PathBuf> = fs::read_dir(dir)
        .ok()?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.is_file()
                && path
                    .extension()
                    .and_then(|e| e.to_str())
                    .map(|ext| matches!(ext.to_ascii_lowercase().as_str(), "mp3" | "wav"))
                    .unwrap_or(false)
        })
        .collect();

    audio_files.sort();
    if audio_files.is_empty() {
        return None;
    }

    if let Some(name) = requested {
        let lower_req = name.to_ascii_lowercase();
        if let Some(found) = audio_files.iter().find(|path| {
            path.file_name()
                .and_then(|n| n.to_str())
                .map(|fname| fname.to_ascii_lowercase().starts_with(&lower_req))
                .unwrap_or(false)
        }) {
            return Some(found.clone());
        }
    }

    Some(audio_files.remove(0))
}

/// No-op alarm player for tests and headless runs.
#[cfg(test)]
pub struct SilentAlarmPlayer {
    looping: AtomicBool,
}

#[cfg(test)]
impl SilentAlarmPlayer {
    pub fn new() -> Self {
        Self {
            looping: AtomicBool::new(false),
        }
    }
}

#[cfg(test)]
impl AlarmPlayer for SilentAlarmPlayer {
    fn play_once(&self, _ringtone: Option<&str>) {}

    fn play_loop(&self, _ringtone: Option<&str>) {
        self.looping.store(true, Ordering::Release);
    }

    fn stop(&self) {
        self.looping.store(false, Ordering::Release);
    }

    fn is_looping(&self) -> bool {
        self.looping.load(Ordering::Acquire)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn silent_alarm_tracks_loop_state() {
        let player = SilentAlarmPlayer::new();
        assert!(!player.is_looping());
        player.play_once(Some("bowl"));
        assert!(!player.is_looping());
        player.play_loop(Some("bowl"));
        assert!(player.is_looping());
        player.stop();
        assert!(!player.is_looping());
    }
}
