//! The civilization, as the tool reaches it: one connection, kept.
//!
//! The proxy beside the program carries the civilization's whole protocol
//! over one WebSocket, and any number of requests share it, each a
//! scope of its own. So the connection is dialled once and kept, and
//! not once for every call.
//!
//! Every request is made by [`asked`] or [`gathered`], or states its
//! justification by [`For`](crate::why::For) where its answer is a stream.

use std::fmt::Display;
use std::future::Future;

use diverge_sdk::civilization::client::one_shot::Error;
use diverge_sdk::civilization::client::stream::OpenError;
use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::wire::client::handle::Handle;
use tokio::sync::Mutex;

use crate::fault::Fault;

/// The connection to the civilization: dialled on first use, and again when
/// an ask finds it gone.
#[derive(Default)]
pub struct Civilization {
    handle: Mutex<Option<Handle>>,
}

impl Civilization {
    /// The connection held, or a new one dialled. One dial at a time:
    /// callers that find none wait for the one that is dialling, and
    /// share what it made.
    async fn handle(&self, client: &Client) -> Result<Handle, Fault> {
        let mut held = self.handle.lock().await;
        if let Some(handle) = held.as_ref() {
            return Ok(handle.clone());
        }
        let handle = client.civilization().await.map_err(|error| Fault::Settled(format!("the civilization could not be reached: {error}")))?;
        *held = Some(handle.clone());
        Ok(handle)
    }

    /// Ask the civilization one thing: `ask`, handed the connection. The
    /// rules:
    ///
    /// 1. The connection kept is tried first.
    /// 2. A request that could not be sent on it has reached nobody: the
    ///    connection is gone. It is forgotten, a new one dialled, and
    ///    the request sent on that, once.
    /// 3. One that was sent and not answered is [`Fault::Lost`], and is
    ///    not sent again.
    pub async fn ask<T, Q: Display, A: Display, O>(&self, client: &Client, ask: impl Fn(Handle) -> O) -> Result<T, Fault>
    where
        O: Future<Output = Result<T, Error<Q, A>>>,
    {
        // Rule 1.
        let mut answered = ask(self.handle(client).await?).await;
        if let Err(Error::Send(_)) = answered {
            // Rule 2.
            *self.handle.lock().await = None;
            answered = ask(self.handle(client).await?).await;
        }
        answered.map_err(|error| match error {
            Error::Send(_) | Error::Request(_) => Fault::Settled(format!("the civilization could not be asked: {error}")),
            // Rule 3.
            _ => Fault::Lost(format!("the civilization was asked, and its answer could not be read, so it may have been done: {error}")),
        })
    }

    /// Open a request that is answered as a stream: `open`, handed the
    /// connection. One that does not open has reached nobody, so it is
    /// opened once more on a new connection, as [`ask`](Self::ask) does.
    pub async fn open<T, Q: Display, O>(&self, client: &Client, open: impl Fn(Handle) -> O) -> Result<T, Fault>
    where
        O: Future<Output = Result<T, OpenError<Q>>>,
    {
        let mut opened = open(self.handle(client).await?).await;
        if let Err(OpenError::Send(_)) = opened {
            *self.handle.lock().await = None;
            opened = open(self.handle(client).await?).await;
        }
        opened.map_err(|error| Fault::Settled(format!("the civilization could not be asked: {error}")))
    }
}

/// Ask the civilization one thing, answered once: `asked!(state,
/// agents::delete, why, doing, { the request's members }, { Answer::… =>
/// …, })`. `why` is a [`For`](crate::why::For) and `doing` what is done, as
/// `delete the agent 3`: together they are the request's justification, and
/// `doing` names it in a refusal. The arms are the answers that are the
/// request's own; a refusal and an error are read here. It is a
/// `Result<_, Fault>`.
macro_rules! asked {
    ($state:expr, $($family:ident)::+, $why:expr, $doing:expr, { $($member:tt)* }, { $($pattern:pat => $value:expr),+ $(,)? }) => {{
        use $($family)::+::client::execute::execute;
        use $($family)::+::client::request::Frame as Request;
        use $($family)::+::server::response::Frame as Answer;
        let state: &$crate::state::State = $state;
        let doing: &str = &$doing;
        let request = &Request { justification: Some($crate::why::For::says(&$why, doing)), relay: None, $($member)* };
        $crate::fault::once_more(|| async {
            match state.civilization.ask(&state.client, |handle| async move { execute(&handle, request).await }).await? {
                Answer::Unauthorized => Err($crate::fault::Fault::refused(doing, None)),
                Answer::UnauthorizedWithMessage(message) => Err($crate::fault::Fault::refused(doing, Some(message))),
                Answer::UnauthorizedWithError(error) => Err($crate::fault::Fault::undecided(doing, &error)),
                Answer::Error(error) => Err($crate::fault::Fault::failed(doing, &error)),
                $($pattern => $value),+
            }
        })
        .await
    }};
}

/// Read a list of the civilization's to where it is whole:
/// `gathered!(state, agents::list, why, doing, { the request's members },
/// same)`, `same` being whether two items are of one thing. It is a
/// `Result<Vec<_>, Fault>`, in no order.
macro_rules! gathered {
    ($state:expr, $($family:ident)::+, $why:expr, $doing:expr, { $($member:tt)* }, $same:expr) => {{
        use $($family)::+::client::execute::execute;
        use $($family)::+::client::request::Frame as Request;
        use $($family)::+::server::response::Frame as Answer;
        let state: &$crate::state::State = $state;
        let doing: &str = &$doing;
        let request = &Request { justification: Some($crate::why::For::says(&$why, doing)), relay: None, count: None, $($member)* };
        $crate::fault::once_more(|| async {
            use futures_util::StreamExt as _;
            use $crate::fault::Fault;
            let same = $same;
            let (mut answers, cancel) = state.civilization.open(&state.client, |handle| async move { execute(&handle, request).await }).await?;
            let mut found = Vec::new();
            let outcome = loop {
                match answers.next().await {
                    Some(Ok(Answer::Added(item) | Answer::Changed(item))) => {
                        found.retain(|known| !same(known, &item));
                        found.push(item);
                    }
                    Some(Ok(Answer::Removed(item))) => found.retain(|known| !same(known, &item)),
                    Some(Ok(Answer::Listed)) => break Ok(found),
                    Some(Ok(Answer::Unauthorized)) => break Err(Fault::refused(doing, None)),
                    Some(Ok(Answer::UnauthorizedWithMessage(message))) => break Err(Fault::refused(doing, Some(message))),
                    Some(Ok(Answer::UnauthorizedWithError(error))) => break Err(Fault::undecided(doing, &error)),
                    Some(Ok(Answer::Error(error))) => break Err(Fault::failed(doing, &error)),
                    Some(Err(error)) => break Err(Fault::Settled(format!("the civilization's list did not arrive: {error}"))),
                    None => break Err(Fault::Settled("the civilization ended the list before it was whole".to_string())),
                }
            };
            let _ = cancel.cancel().await;
            outcome
        })
        .await
    }};
}

pub(crate) use {asked, gathered};
