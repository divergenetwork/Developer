//! The civilization, as the agent reaches it: through the proxy beside the
//! program, under the permissions the program declared at its
//! registration.

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::civilization::endpoints::info;

/// The civilization's version. Asking it needs no grant.
///
/// A connection is dialled for the one ask and dropped. An agent that
/// asks often keeps the handle `client.civilization()` answers, and dials
/// again when an ask finds it gone.
pub async fn version(client: &Client) -> Result<String, String> {
    let handle = client.civilization().await.map_err(|error| format!("the civilization could not be reached: {error}"))?;
    match info::client::execute::execute(&handle, &info::client::request::Frame::default()).await {
        Ok(info::server::response::Frame::Info(info)) => Ok(info.version),
        Ok(info::server::response::Frame::Forbidden) => Err("the civilization does not let the agent ask its version".to_string()),
        Ok(info::server::response::Frame::Error(error)) => Err(error.0.to_string()),
        Err(error) => Err(format!("the civilization did not answer: {error}")),
    }
}
