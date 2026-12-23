//! What every door of the program shares: the MCP server, the
//! frontend and the API.

use std::sync::Arc;

use diverge_sdk::container_proxy::inside::Client;

use crate::register;
use crate::store::{Greeting, Store};

/// The container's own: its client of the proxy beside it, and its
/// database's pool.
#[derive(Default)]
pub struct State {
    /// The proxy, as one client: the civilization and Postgres.
    pub client: Client,
    /// The greetings.
    pub store: Store,
}

/// The state, shared.
pub type Shared = Arc<State>;

impl State {
    /// Greet `name`, for the caller `greeter`: the greeting is the
    /// arguments' `greeting`, then the name, and it is kept. A name
    /// that is absent or blank is `world`.
    pub async fn greet(&self, name: Option<&str>, greeter: &str) -> Result<Greeting, String> {
        let arguments = register::arguments().ok_or("the tool is not registered")?;
        self.store.keep(&self.client, &said(&arguments.greeting, name), greeter).await
    }
}

/// What a greeting says.
fn said(greeting: &str, name: Option<&str>) -> String {
    let name = name.map(str::trim).filter(|name| !name.is_empty()).unwrap_or("world");
    format!("{greeting}, {name}!")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_greeting_says() {
        assert_eq!(said("Hello", None), "Hello, world!");
        assert_eq!(said("Hello", Some("  ")), "Hello, world!");
        assert_eq!(said("Howdy", Some(" Ada ")), "Howdy, Ada!");
    }
}
