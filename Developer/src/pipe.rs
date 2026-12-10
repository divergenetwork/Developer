//! A pipe of one piece: what carries a layer's bytes from the stream
//! they arrive on to the stream they leave on, holding as little as
//! may be.
//!
//! A layer comes from a sandbox in frames of whatever size the proxy
//! cuts them, and goes to a provider in pieces, each sent when the
//! provider has taken the one before. The two do not keep step. The
//! rules:
//!
//! 1. **Never more than `capacity` bytes are held.** A frame that does
//!    not fit waits, in part or whole, until what is held is taken:
//!    so whoever sends is slowed to the pace of whoever takes, and
//!    nothing is buffered without bound.
//! 2. **Whoever takes has everything that is held, at once**, as one
//!    piece. So where it takes faster than frames come, each frame is
//!    passed on as it came, one for one; and where it takes slower,
//!    the frames that came meanwhile are joined into one piece, and
//!    not sent one by one behind it.
//! 3. **Nothing waits to be joined.** A piece is as large as what has
//!    come, and is never held back to grow.
//! 4. **The bytes are the same bytes, in the same order.**
//! 5. **The end is told once everything held is taken**: the sender is
//!    gone, and there is no more. A taker that is gone is told to the
//!    sender at its next send, which is how a layer nobody reads any
//!    more stops being fetched.

// Until the relay that carries a layer through it is here, it has no
// caller.
#![allow(dead_code)]

use std::sync::{Arc, Mutex, PoisonError};

use bytes::{Bytes, BytesMut};
use tokio::sync::Notify;

/// What the two ends share.
struct Held {
    /// The most that is held: rule 1.
    capacity: usize,
    inner: Mutex<Inner>,
    /// Told when something can be taken, or there is no more.
    readable: Notify,
    /// Told when there is room, or nobody takes any more.
    writable: Notify,
}

/// What the lock protects.
#[derive(Default)]
struct Inner {
    /// What is held now: rule 1.
    bytes: BytesMut,
    /// The sender is gone: rule 5.
    ended: bool,
    /// The taker is gone: rule 5.
    closed: bool,
}

impl Held {
    /// What the lock protects. A lock a panic left is taken all the
    /// same: nothing here is left half done.
    fn inner(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

/// The end that is sent into.
pub struct Feed(Arc<Held>);

/// The end that is taken from.
pub struct Taken(Arc<Held>);

/// The taker is gone: rule 5.
#[derive(Debug, PartialEq, Eq)]
pub struct Closed;

/// A pipe that holds at most `capacity` bytes: its two ends.
pub fn pipe(capacity: usize) -> (Feed, Taken) {
    let held = Arc::new(Held { capacity: capacity.max(1), inner: Mutex::default(), readable: Notify::new(), writable: Notify::new() });
    (Feed(held.clone()), Taken(held))
}

impl Feed {
    /// Send `frame`: rules 1 and 4. It answers when all of it is held
    /// or taken, and waits for room for as long as that takes.
    pub async fn send(&self, mut frame: Bytes) -> Result<(), Closed> {
        while !frame.is_empty() {
            {
                let mut inner = self.0.inner();
                if inner.closed {
                    return Err(Closed);
                }
                let room = self.0.capacity - inner.bytes.len();
                if room > 0 {
                    let fitting = frame.split_to(room.min(frame.len()));
                    inner.bytes.extend_from_slice(&fitting);
                    self.0.readable.notify_one();
                    continue;
                }
            }
            self.0.writable.notified().await;
        }
        Ok(())
    }
}

/// Rule 5: there is no more.
impl Drop for Feed {
    fn drop(&mut self) {
        self.0.inner().ended = true;
        self.0.readable.notify_one();
    }
}

impl Taken {
    /// Everything that is held, as one piece, or `None` at the end:
    /// rules 2, 3 and 5. It waits while nothing is held and more may
    /// come.
    pub async fn next(&mut self) -> Option<Bytes> {
        loop {
            {
                let mut inner = self.0.inner();
                if !inner.bytes.is_empty() {
                    let piece = inner.bytes.split().freeze();
                    self.0.writable.notify_one();
                    return Some(piece);
                }
                if inner.ended {
                    return None;
                }
            }
            self.0.readable.notified().await;
        }
    }

    /// The pieces, as a stream of them.
    pub fn pieces(self) -> impl futures_util::Stream<Item = Bytes> + Send {
        futures_util::stream::unfold(self, |mut taken| async move { taken.next().await.map(|piece| (piece, taken)) })
    }
}

/// Rule 5: nobody takes any more.
impl Drop for Taken {
    fn drop(&mut self) {
        self.0.inner().closed = true;
        self.0.writable.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    /// Whether `future` is still waiting after a moment.
    async fn waits<T>(future: impl Future<Output = T>) -> bool {
        tokio::time::timeout(Duration::from_millis(40), future).await.is_err()
    }

    #[tokio::test]
    async fn what_is_taken_at_once_is_passed_on_frame_for_frame() {
        let (feed, mut taken) = pipe(8);
        for frame in [&b"ab"[..], &b"cde"[..], &b"f"[..]] {
            feed.send(Bytes::copy_from_slice(frame)).await.expect("sent");
            assert_eq!(taken.next().await.as_deref(), Some(frame));
        }
        // Nothing held, and more may come: the taker waits.
        assert!(waits(taken.next()).await);
        drop(feed);
        assert_eq!(taken.next().await, None);
    }

    #[tokio::test]
    async fn frames_that_come_while_none_is_taken_are_joined_into_one_piece() {
        let (feed, mut taken) = pipe(8);
        for frame in [&b"ab"[..], &b"cd"[..], &b"e"[..]] {
            feed.send(Bytes::copy_from_slice(frame)).await.expect("sent");
        }
        assert_eq!(taken.next().await.as_deref(), Some(&b"abcde"[..]));
        // The end is told once everything held is taken, and not before.
        feed.send(Bytes::from_static(b"z")).await.expect("sent");
        drop(feed);
        assert_eq!(taken.next().await.as_deref(), Some(&b"z"[..]));
        assert_eq!(taken.next().await, None);
        assert_eq!(taken.next().await, None);
    }

    #[tokio::test]
    async fn never_more_than_the_capacity_is_held_and_the_sender_waits_for_room() {
        let (feed, mut taken) = pipe(4);
        // A frame larger than the pipe is held in part, and the rest waits.
        let sending = tokio::spawn(async move {
            feed.send(Bytes::from_static(b"0123456789")).await.expect("sent");
            feed
        });
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(!sending.is_finished());
        let mut all = Vec::new();
        for _ in 0..3 {
            let piece = taken.next().await.expect("a piece");
            assert!(piece.len() <= 4, "{} bytes were held", piece.len());
            all.extend_from_slice(&piece);
        }
        // The same bytes, in the same order.
        assert_eq!(all, b"0123456789");
        let feed = sending.await.expect("the sender is done once all of it is taken");
        // A frame that fits is held whole, at once.
        assert!(!waits(feed.send(Bytes::from_static(b"abcd"))).await);
        // And one more waits, being no room for any of it.
        assert!(waits(feed.send(Bytes::from_static(b"e"))).await);
    }

    #[tokio::test]
    async fn a_taker_that_is_gone_is_told_to_the_sender() {
        let (feed, taken) = pipe(4);
        feed.send(Bytes::from_static(b"abcd")).await.expect("sent");
        // Full: the next send waits, until the taker is gone.
        let sending = tokio::spawn(async move { feed.send(Bytes::from_static(b"e")).await });
        tokio::time::sleep(Duration::from_millis(40)).await;
        assert!(!sending.is_finished());
        drop(taken);
        assert_eq!(sending.await.expect("the sender is told"), Err(Closed));
        // And an empty frame is nothing to send, to anyone.
        let (feed, taken) = pipe(4);
        drop(taken);
        assert_eq!(feed.send(Bytes::new()).await, Ok(()));
        assert_eq!(feed.send(Bytes::from_static(b"a")).await, Err(Closed));
    }

    #[tokio::test]
    async fn the_pieces_are_a_stream() {
        use futures_util::StreamExt as _;
        let (feed, taken) = pipe(1024);
        let sending = tokio::spawn(async move {
            for frame in 0..50u8 {
                feed.send(Bytes::from(vec![frame; 100])).await.expect("sent");
            }
        });
        let pieces: Vec<Bytes> = taken.pieces().collect().await;
        sending.await.expect("sent");
        assert!(pieces.iter().all(|piece| piece.len() <= 1024));
        let all: Vec<u8> = pieces.concat();
        assert_eq!(all.len(), 5000);
        assert!(all.chunks(100).enumerate().all(|(frame, bytes)| bytes.iter().all(|byte| *byte == frame as u8)));
    }
}
