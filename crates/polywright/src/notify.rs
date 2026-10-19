//! Desktop notifications, off the window's thread.
//!
//! [`OsNotifier`] is the shell's [`Notifier`]. Each notification is shown
//! by a [`ShowNotification`] function on a thread of its own: showing one
//! and waiting to hear whether it was clicked lasts as long as it stays on
//! screen or in the notification center. A click is queued for the window's
//! next frame, which is asked for at once, and the window then comes
//! forward on the project and the task the notification is about.
//!
//! `main.rs` passes the platform's own (notify-rust: Notification Center on
//! macOS, the freedesktop notification service on Linux, toasts on
//! Windows); tests pass a fake.

use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender};

use polywright_core::Repaint;
use polywright_ui::{Notification, NotificationTarget, Notifier};

/// Shows a notification and waits until it is acted on or goes away.
/// Returns whether the user clicked it.
pub type ShowNotification = Arc<dyn Fn(&Notification) -> bool + Send + Sync>;

/// The name of each notification's thread.
pub const THREAD_NAME: &str = "polywright-notification";

/// The shell's notifier: each notification on its own thread, clicks back
/// to the window.
pub struct OsNotifier {
    show: ShowNotification,
    repaint: Repaint,
    clicks: Sender<NotificationTarget>,
    clicked: Receiver<NotificationTarget>,
}

impl OsNotifier {
    /// A notifier that shows notifications with `show`, and wakes the
    /// window with `repaint` when one is clicked.
    pub fn new(show: ShowNotification, repaint: Repaint) -> Self {
        let (clicks, clicked) = mpsc::channel();
        Self {
            show,
            repaint,
            clicks,
            clicked,
        }
    }
}

impl Notifier for OsNotifier {
    fn notify(&mut self, notification: Notification) {
        let show = Arc::clone(&self.show);
        let repaint = Arc::clone(&self.repaint);
        let clicks = self.clicks.clone();
        // A notification the OS cannot spare a thread for is not shown: the
        // window says nothing about it, as it would for a notification the
        // user turned off in the system's settings.
        let _ = std::thread::Builder::new()
            .name(THREAD_NAME.to_string())
            .spawn(move || {
                if show(&notification) {
                    // Fails only once the window has gone.
                    let _ = clicks.send(notification.target);
                    repaint();
                }
            });
    }

    fn clicked(&mut self) -> Vec<NotificationTarget> {
        self.clicked.try_iter().collect()
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use polywright_testkit::wait_until;

    use super::*;

    fn note(title: &str) -> Notification {
        Notification {
            title: title.to_string(),
            body: "Setting it up finished.".to_string(),
            target: NotificationTarget {
                project: PathBuf::from(format!("/p/{title}")),
                task: None,
            },
        }
    }

    #[test]
    fn notifications_show_off_the_window_s_thread_and_clicks_come_back() {
        let shown = Arc::new(Mutex::new(Vec::new()));
        let seen = Arc::clone(&shown);
        let show: ShowNotification = Arc::new(move |note: &Notification| {
            let thread = std::thread::current().name().map(str::to_string);
            seen.lock().unwrap().push((note.title.clone(), thread));
            // The user clicks the first one, and lets the other go.
            note.title == "clicked"
        });
        let repaints = Arc::new(AtomicUsize::new(0));
        let woke = Arc::clone(&repaints);
        let repaint: Repaint = Arc::new(move || {
            woke.fetch_add(1, Ordering::SeqCst);
        });
        let mut notifier = OsNotifier::new(show, repaint);
        assert!(notifier.clicked().is_empty());
        notifier.notify(note("clicked"));
        notifier.notify(note("ignored"));
        wait_until("both to be shown", &mut || shown.lock().unwrap().len() == 2);
        wait_until("the click to wake the window", &mut || {
            repaints.load(Ordering::SeqCst) == 1
        });
        assert_eq!(notifier.clicked(), [note("clicked").target]);
        assert!(notifier.clicked().is_empty(), "each click once");
        for (_, thread) in shown.lock().unwrap().iter() {
            assert_eq!(thread.as_deref(), Some(THREAD_NAME));
        }
    }

    #[test]
    fn a_click_after_the_window_has_gone_is_dropped_quietly() {
        let show: ShowNotification = Arc::new(|_: &Notification| true);
        let repaints = Arc::new(AtomicUsize::new(0));
        let woke = Arc::clone(&repaints);
        let repaint: Repaint = Arc::new(move || {
            woke.fetch_add(1, Ordering::SeqCst);
        });
        let mut notifier = OsNotifier::new(show, repaint);
        // The window's end goes, as when the app closes.
        let (closed, gone) = mpsc::channel();
        drop(gone);
        notifier.clicks = closed;
        notifier.notify(note("late"));
        wait_until("the click to be handled", &mut || {
            repaints.load(Ordering::SeqCst) == 1
        });
        assert!(notifier.clicked().is_empty());
    }
}
