//! A request to the civilization that did not do what it was made for.

use std::future::Future;

use diverge_sdk::shared::error::Error;

/// Why a request came to nothing, in words the agent is told.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Fault {
    /// The authorizer could not decide, and nothing was done.
    Undecided(String),
    /// The authorizer refused, and nothing was done. It is respected: the
    /// request is not made again until the agent asks for it again.
    Refused(String),
    /// Nothing was done, for the civilization's own reason or this
    /// tool's.
    Settled(String),
    /// The request was sent and no answer to it was read. It may have
    /// been done.
    Lost(String),
}

impl Fault {
    /// The authorizer refused to let this Developer tool do `doing`, with the
    /// message it gave, if any.
    pub fn refused(doing: &str, message: Option<String>) -> Fault {
        Fault::Refused(match message {
            Some(message) => format!("this Developer tool is not authorized to {doing}: {message}"),
            None => format!("this Developer tool is not authorized to {doing}"),
        })
    }

    /// The authorizer could not decide whether this Developer tool may do `doing`.
    pub fn undecided(doing: &str, error: &Error) -> Fault {
        Fault::Undecided(format!("whether this Developer tool may {doing} could not be decided by its authorizer: {}", said(error)))
    }

    /// The civilization failed to do `doing`.
    pub fn failed(doing: &str, error: &Error) -> Fault {
        Fault::Settled(format!("the civilization could not {doing}: {}", said(error)))
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Fault::Undecided(why) | Fault::Refused(why) | Fault::Settled(why) | Fault::Lost(why)) = self;
        f.write_str(why)
    }
}

impl From<Fault> for String {
    fn from(fault: Fault) -> String {
        fault.to_string()
    }
}

/// An error in the words of whoever gave it.
pub fn said(error: &Error) -> String {
    match error.0.as_str() {
        Some(text) => text.to_string(),
        None => error.0.to_string(),
    }
}

/// A request made, and made once more where the authorizer could not
/// decide on it. Nothing else is made again: a refusal is respected.
pub async fn once_more<T, F: Future<Output = Result<T, Fault>>>(request: impl Fn() -> F) -> Result<T, Fault> {
    match request().await {
        Err(Fault::Undecided(_)) => request().await,
        done => done,
    }
}
