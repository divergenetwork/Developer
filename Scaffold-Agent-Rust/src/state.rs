//! What every run shares.

use std::sync::Arc;

use diverge_sdk::container_proxy::inside::Client;

use crate::store::Store;

/// The container's own: its client of the proxy beside it, and its
/// databases' pools.
#[derive(Default)]
pub struct State {
    /// The proxy, as one client: the tools the agent is served, the
    /// civilization, Postgres, and a run of the agent's own.
    pub client: Client,
    /// What the agent keeps.
    pub store: Store,
}

/// The state, shared.
pub type Shared = Arc<State>;
