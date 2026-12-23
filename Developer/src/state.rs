//! What every tool call shares.

use std::sync::Arc;

use diverge_sdk::container_proxy::inside::Client;

use crate::civilization::Civilization;
use crate::store::Store;

/// The container's own: its client of the proxy beside it, its client
/// of the world outside, its database's pool, and its connection to
/// the civilization.
#[derive(Default)]
pub struct State {
    /// The proxy, as one client: Postgres, and the way to the civilization.
    pub client: Client,
    /// HTTP, to GitHub.
    pub http: reqwest::Client,
    /// The GitHub accounts.
    pub store: Store,
    /// The connection to the civilization, kept.
    pub civilization: Civilization,
}

/// The state, shared.
pub type Shared = Arc<State>;
