//! The daemon, as the agent reaches it: through the proxy beside the
//! program, under the permissions the program declared at its
//! registration.

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::daemon::endpoints::info;

/// The daemon's version. Asking it needs no grant.
///
/// A connection is dialled for the one ask and dropped. An agent that
/// asks often keeps the handle `client.daemon()` answers, and dials
/// again when an ask finds it gone.
pub async fn version(client: &Client) -> Result<String, String> {
    let handle = client.daemon().await.map_err(|error| format!("the daemon could not be reached: {error}"))?;
    match info::client::execute::execute(&handle, &info::client::request::Frame::default()).await {
        Ok(info::server::response::Frame::Info(info)) => Ok(info.version),
        Ok(info::server::response::Frame::Forbidden) => Err("the daemon does not let the agent ask its version".to_string()),
        Ok(info::server::response::Frame::Error(error)) => Err(error.0.to_string()),
        Err(error) => Err(format!("the daemon did not answer: {error}")),
    }
}
