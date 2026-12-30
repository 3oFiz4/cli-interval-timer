use notify_rust::Notification;
use std::sync::mpsc::{self, Sender};
use std::thread::{self, JoinHandle};
use std::time::Duration;

/// Abstraction for sending desktop alert notifications when a timer completes.
pub trait Notifier {
    fn notify_interval_complete(&self, label: &str, is_final: bool, has_ringtone: bool);
}

struct NotifyJob {
    summary: String,
    body: String,
    play_system_sound: bool,
}

/// Cross-platform desktop notifier backed by `notify-rust`.
/// Uses a dedicated worker thread so the terminal UI loop never blocks,
/// and flushes pending notifications on drop so alerts are never lost on exit.
pub struct DesktopNotifier {
    tx: Option<Sender<NotifyJob>>,
    worker: Option<JoinHandle<()>>,
}

impl DesktopNotifier {
    pub fn new() -> Self {
        let app_name = "CLI Interval Timer".to_string();
        let (tx, rx) = mpsc::channel::<NotifyJob>();

        let worker = thread::Builder::new()
            .name("desktop-notifier".to_string())
            .spawn(move || {
                while let Ok(job) = rx.recv() {
                    let mut notification = Notification::new();
                    notification
                        .appname(&app_name)
                        .summary(&job.summary)
                        .body(&job.body);

                    #[cfg(target_os = "windows")]
                    if job.play_system_sound {
                        notification.sound_name("Default");
                    }

                    let _ = notification.show();

                    // Give the OS notification service a brief moment to accept the toast
                    // before the process can exit on a non-looping final timer.
                    #[cfg(target_os = "windows")]
                    thread::sleep(Duration::from_millis(150));
                }
            })
            .ok();

        Self {
            tx: Some(tx),
            worker,
        }
    }

    pub fn format_message(label: &str, is_final: bool) -> (String, String) {
        let display_label = if label.trim().is_empty() {
            "Timer"
        } else {
            label.trim()
        };

        if is_final {
            (
                "Timer Complete".to_string(),
                format!("'{display_label}' finished — all intervals completed!"),
            )
        } else {
            (
                "Interval Complete".to_string(),
                format!("'{display_label}' finished."),
            )
        }
    }
}

impl Default for DesktopNotifier {
    fn default() -> Self {
        Self::new()
    }
}

impl Notifier for DesktopNotifier {
    fn notify_interval_complete(&self, label: &str, is_final: bool, has_ringtone: bool) {
        let (summary, body) = Self::format_message(label, is_final);
        if let Some(tx) = &self.tx {
            let _ = tx.send(NotifyJob {
                summary,
                body,
                play_system_sound: !has_ringtone,
            });
        }
    }
}

impl Drop for DesktopNotifier {
    fn drop(&mut self) {
        // Close the channel first so the worker exits after flushing queued notifications.
        self.tx.take();
        if let Some(handle) = self.worker.take() {
            let _ = handle.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_intermediate_and_final_messages() {
        let (summary, body) = DesktopNotifier::format_message("Meditation", false);
        assert_eq!(summary, "Interval Complete");
        assert_eq!(body, "'Meditation' finished.");

        let (summary, body) = DesktopNotifier::format_message("Meditation", true);
        assert_eq!(summary, "Timer Complete");
        assert_eq!(
            body,
            "'Meditation' finished — all intervals completed!"
        );
    }

    #[test]
    fn falls_back_when_label_is_blank() {
        let (summary, body) = DesktopNotifier::format_message("   ", true);
        assert_eq!(summary, "Timer Complete");
        assert_eq!(body, "'Timer' finished — all intervals completed!");
    }
}
