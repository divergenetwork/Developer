//! The civilization, as the tool reaches it: through the proxy beside the
//! program, by whatever authorizer the tool's template
//! names.

use diverge_sdk::container_proxy::inside::Client;
use diverge_sdk::civilization::endpoints::info;

/// Why the version is asked, for the tool's authorizer to read.
const JUSTIFICATION: &str = "To answer an agent that asked the version of the civilization this tool runs under";

/// The civilization's version.
///
/// The tool's authorizer judges this, as it does every request the
/// tool makes: where its template says `"none"`, it is refused. Every
/// request says why it is made, for the authorizer to read. A refusal is
/// final, and is not asked again.
///
/// A connection is dialled for the one ask and dropped. A tool that
/// asks often keeps the handle `client.civilization()` answers, and dials
/// again when an ask finds it gone.
pub async fn version(client: &Client) -> Result<String, String> {
    let handle = client.civilization().await.map_err(|error| format!("the civilization could not be reached: {error}"))?;
    match info::client::execute::execute(&handle, &info::client::request::Frame { justification: Some(JUSTIFICATION.to_string()), relay: None }).await {
        Ok(info::server::response::Frame::Info(info)) => Ok(info.version),
        Ok(info::server::response::Frame::Unauthorized) => Err("the tool is not authorized to ask the civilization's version".to_string()),
        Ok(info::server::response::Frame::UnauthorizedWithMessage(message)) => Err(format!("the tool is not authorized to ask the civilization's version: {message}")),
        Ok(info::server::response::Frame::UnauthorizedWithError(error)) => Err(format!("the tool's authorizer could not decide: {}", error.0)),
        Ok(info::server::response::Frame::Error(error)) => Err(error.0.to_string()),
        Err(error) => Err(format!("the civilization did not answer: {error}")),
    }
}
