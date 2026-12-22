//! The messages that reach the agent while a run is in progress.
//!
//! The proxy posts a run's first messages to `/run`, and every message
//! that arrives while that run goes on to `/enqueue`. [`QUEUE`] is
//! what the two share: `/enqueue` appends and answers at once, and
//! the run takes everything waiting, as one more turn, each time it
//! has finished the turn before.
//!
//! The rules:
//!
//! 1. **`204` is a message delivered.** Once accepted, nothing takes
//!    a message back, so a run takes everything it accepted.
//! 2. **The run's last look closes the queue.** [`Queue::take_or_close`]
//!    takes what waits or, finding nothing, closes the queue under the
//!    same lock. So no message is ever accepted by a run that has
//!    already decided to end.
//! 3. **A closed queue refuses**, `409 {"kind":"closed"}`, and the
//!    proxy starts the next run on the messages it kept.
//! 4. **One run, one queue.** [`Queue::open`] numbers the run, and a
//!    close names the run it closes, so a close that arrives late
//!    cannot touch the run that came after.
//! 5. **Decisions have a queue of their own**, [`DECISIONS`], by the
//!    same rules: a run a structured decision started takes further
//!    decisions from it. A run has one of the two open, so the other
//!    kind is refused `closed`, and waits at the proxy for the run's
//!    end.

use diverge_sdk::container_proxy::inside::agent::run::request::Message;
use diverge_sdk::shared::containers::structured_decisions::Decision;
use tokio::sync::Mutex;

/// The messages waiting for a chat run. Closed to begin with: no run,
/// no queue.
pub static QUEUE: Queue<Message> = Queue::new();

/// The decisions waiting for a run a decision started: rule 5.
pub static DECISIONS: Queue<Decision> = Queue::new();

/// An `/enqueue` after the run closed: nothing was accepted.
#[derive(Debug, PartialEq, Eq)]
pub struct Closed;

/// The queue itself.
pub struct Queue<T> {
    state: Mutex<State<T>>,
}

/// What the lock protects.
struct State<T> {
    /// The messages accepted and not yet taken, in order.
    messages: Vec<T>,
    /// Whether the run is over.
    closed: bool,
    /// Which run the queue is: rule 4.
    generation: u64,
}

impl<T> Queue<T> {
    /// A queue, closed: no run, no queue.
    pub const fn new() -> Self {
        Queue { state: Mutex::const_new(State { messages: Vec::new(), closed: true, generation: 0 }) }
    }

    /// The next run's queue: open, and one run on.
    pub async fn open(&self) -> u64 {
        let mut state = self.state.lock().await;
        state.closed = false;
        state.messages.clear();
        state.generation += 1;
        state.generation
    }

    /// Accept the messages, behind whatever already waits: rule 1. Or
    /// [`Closed`], rule 3.
    pub async fn enqueue(&self, messages: Vec<T>) -> Result<(), Closed> {
        let mut state = self.state.lock().await;
        if state.closed {
            return Err(Closed);
        }
        state.messages.extend(messages);
        Ok(())
    }

    /// The run's look for more: rule 2.
    pub async fn take_or_close(&self) -> Option<Vec<T>> {
        let mut state = self.state.lock().await;
        if state.messages.is_empty() {
            state.closed = true;
            return None;
        }
        Some(std::mem::take(&mut state.messages))
    }

    /// The run numbered `generation` is over, however it ended: its
    /// queue is closed and emptied. Rule 4: a close of any other run
    /// does nothing.
    pub async fn close(&self, generation: u64) {
        let mut state = self.state.lock().await;
        if state.generation == generation {
            state.closed = true;
            state.messages.clear();
        }
    }
}

/// Closes [`QUEUE`] when dropped, for the run it was made for.
///
/// A run holds one, so that every way it ends leaves the queue
/// closed: its own last look, a failure, or its caller gone. `Drop`
/// cannot wait, so the close runs on a task of its own, which is why
/// it names its run.
pub struct CloseOnDrop<T: Send + Sync + 'static>(pub &'static Queue<T>, pub u64);

impl<T: Send + Sync + 'static> Drop for CloseOnDrop<T> {
    fn drop(&mut self) {
        tokio::spawn(self.0.close(self.1));
    }
}

#[cfg(test)]
mod tests {
    use rmcp::model::ContentBlock;

    use super::*;

    /// A queue of a test's own, closed as [`QUEUE`] begins.
    fn queue() -> Queue<Message> {
        Queue::new()
    }

    fn message(key: &str) -> Message {
        Message { key: key.to_string(), content: vec![ContentBlock::text("hi")] }
    }

    #[test]
    fn a_run_takes_what_it_accepted_and_its_last_look_closes() {
        tokio::runtime::Builder::new_current_thread().build().expect("a runtime").block_on(async {
            let queue = queue();
            // No run: nothing is accepted.
            assert_eq!(queue.enqueue(vec![message("a")]).await, Err(Closed));
            // A run: what is accepted is taken, in order.
            let run = queue.open().await;
            assert_eq!(queue.enqueue(vec![message("a")]).await, Ok(()));
            assert_eq!(queue.enqueue(vec![message("b"), message("c")]).await, Ok(()));
            let taken = queue.take_or_close().await.expect("three messages");
            assert_eq!(taken.iter().map(|message| message.key.as_str()).collect::<Vec<_>>(), ["a", "b", "c"]);
            // The look that finds nothing closes.
            assert!(queue.take_or_close().await.is_none());
            assert_eq!(queue.enqueue(vec![message("d")]).await, Err(Closed));
            // A late close of that run does nothing to the next.
            let next = queue.open().await;
            assert_ne!(run, next);
            queue.close(run).await;
            assert_eq!(queue.enqueue(vec![message("e")]).await, Ok(()));
            queue.close(next).await;
            assert_eq!(queue.enqueue(vec![message("f")]).await, Err(Closed));
        });
    }
}
