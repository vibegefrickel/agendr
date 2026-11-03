//! Channel sends whose failure needs no handling.
//!
//! A send in agendr fails only when nobody listens. An mpsc receiver closes only at shutdown.
//! A broadcast without subscribers has nobody to tell. A full bounded queue already holds the
//! same wake-up. In each case, the value drops. This module is the one place that says so.

use tokio::sync::{broadcast, mpsc};

/// A send that drops its value when nobody receives it.
pub trait SendOrDrop<T> {
    /// Sends `value`, or drops it when the receiving side is gone (see the module docs).
    fn send_or_drop(&self, value: T);
}

impl<T> SendOrDrop<T> for mpsc::UnboundedSender<T> {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "the receiver closes only at shutdown"
    )]
    fn send_or_drop(&self, value: T) {
        let _ = self.send(value);
    }
}

impl<T> SendOrDrop<T> for mpsc::Sender<T> {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a full queue already holds a wake-up, and a closed one means shutdown"
    )]
    fn send_or_drop(&self, value: T) {
        let _ = self.try_send(value);
    }
}

impl<T> SendOrDrop<T> for broadcast::Sender<T> {
    #[expect(
        clippy::let_underscore_must_use,
        reason = "a broadcast without subscribers has nobody to tell"
    )]
    fn send_or_drop(&self, value: T) {
        let _ = self.send(value);
    }
}

#[cfg(test)]
mod tests {
    use super::SendOrDrop as _;
    use tokio::sync::{broadcast, mpsc};

    #[test]
    fn sends_reach_a_live_receiver() {
        let (sender, mut receiver) = mpsc::unbounded_channel();
        sender.send_or_drop(1);
        assert_eq!(receiver.try_recv().ok(), Some(1));
    }

    #[test]
    fn sends_without_a_receiver_do_not_panic() {
        let (sender, receiver) = mpsc::unbounded_channel::<u8>();
        drop(receiver);
        sender.send_or_drop(1);
        let (bounded, _keep) = mpsc::channel(1);
        bounded.send_or_drop(1);
        bounded.send_or_drop(2);
        let (broadcaster, _) = broadcast::channel::<u8>(1);
        broadcaster.send_or_drop(1);
    }
}
