//! Waking a GPUI view from another thread: a watcher, a hook, a Windows callback or a worker
//! calls [`Waker::wake`] (from any thread, as often as it likes) and the view's `on_wake` runs on
//! the UI thread, once per burst. No polling timer, so an idle shell surface costs nothing.

use gpui::Context;

/// A handle any thread can use to wake one view. Cheap to clone.
#[derive(Clone)]
pub struct Waker {
    tx: async_channel::Sender<()>,
}

impl Waker {
    /// Asks for the view's `on_wake` to run. Wakes sent while one is pending are merged.
    pub fn wake(&self) {
        let _ = self.tx.try_send(());
    }

    /// The waker as a plain callback, for APIs that take one (`shellman_core::watch::Watcher`).
    pub fn as_fn(&self) -> impl Fn() + Send + Sync + 'static {
        let w = self.clone();
        move || w.wake()
    }
}

/// Makes a [`Waker`] for the view `cx` belongs to. `on_wake` runs on the UI thread; it should
/// read what changed and call `cx.notify()` if anything shows differently. Stops when the view
/// goes away.
pub fn waker<V: 'static>(
    cx: &mut Context<V>,
    on_wake: impl Fn(&mut V, &mut Context<V>) + 'static,
) -> Waker {
    let (tx, rx) = async_channel::bounded::<()>(1);
    cx.spawn(async move |this, cx| {
        while rx.recv().await.is_ok() {
            if this.update(cx, |view, cx| on_wake(view, cx)).is_err() {
                break;
            }
        }
    })
    .detach();
    Waker { tx }
}
