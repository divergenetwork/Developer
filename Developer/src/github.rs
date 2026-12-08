//! GitHub, asked: a sign-in by device code, and who it signed in.
//!
//! The sign-in is the one the GitHub CLI makes, through GitHub's own
//! "GitHub CLI" application, so the token it ends with is one `gh`
//! and `git` use as they are. It is OAuth's device authorization
//! grant, RFC 8628:
//!
//! 1. A code is asked for: [`begin`]. GitHub answers a short code for
//!    a person to enter at its page, and a long one the poll is made
//!    with, which is never shown.
//! 2. The token endpoint is polled until the person decides:
//!    [`Device::wait`].
//! 3. The token says nothing of whose it is, so GitHub is asked:
//!    [`user`].

use std::time::Duration;

use serde::Deserialize;

/// The GitHub CLI's application at GitHub: public, and the same in
/// every copy of `gh`.
const CLIENT_ID: &str = "178c6fc778ccc68e1d6a";

/// What the token may do: what `gh` asks for itself, and `workflow`,
/// without which GitHub refuses a push that adds or changes a
/// workflow file.
pub const SCOPE: &str = "repo read:org gist workflow";

/// Where a device code is asked for.
const DEVICE: &str = "https://github.com/login/device/code";

/// Where it is spent.
const TOKEN: &str = "https://github.com/login/oauth/access_token";

/// Where GitHub says whose a token is.
const USER: &str = "https://api.github.com/user";

/// The grant a device code is spent by, RFC 8628 §3.4.
const GRANT: &str = "urn:ietf:params:oauth:grant-type:device_code";

/// What GitHub is told this program is: it answers no request that
/// does not say.
const USER_AGENT: &str = concat!("diverge-developer/", env!("CARGO_PKG_VERSION"));

/// Why a sign-in did not end with a token.
#[derive(Debug, PartialEq, Eq)]
pub enum Failed {
    /// The person refused at GitHub's page.
    Denied,
    /// Nobody entered the code while it was good.
    Expired,
    /// Anything else: GitHub could not be asked, or refused.
    Other(String),
}

/// A sign-in begun: what to show the person, and the code the poll is
/// made with.
#[derive(Debug, Deserialize)]
pub struct Device {
    /// The code the poll spends. Never shown.
    device_code: String,
    /// The code the person enters.
    pub user_code: String,
    /// Where the person enters it: GitHub's own page.
    pub verification_uri: String,
    /// The seconds the code is good for.
    pub expires_in: u64,
    /// The seconds between two polls, at least.
    #[serde(default = "interval")]
    interval: u64,
}

/// The interval RFC 8628 §3.2 has a client poll at when none is named.
fn interval() -> u64 {
    5
}

/// What the token endpoint answers: a token, or why not yet.
#[derive(Debug, Deserialize)]
struct Polled {
    access_token: Option<String>,
    scope: Option<String>,
    error: Option<String>,
    error_description: Option<String>,
}

/// A GitHub user, as GitHub says of a token.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct User {
    /// The user's id: a number, which never changes.
    pub id: i64,
    /// The user's login: the name it is known by, which it may change.
    pub login: String,
}

/// A token, and what it may do.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Granted {
    /// The token.
    pub token: String,
    /// The scopes GitHub granted it, separated by spaces.
    pub scopes: String,
}

/// What the poll's answer means: a token, a wait of so many more
/// seconds between polls, or the end.
fn read(polled: Polled) -> Result<Option<Granted>, Result<u64, Failed>> {
    if let Some(token) = polled.access_token {
        // GitHub writes the scopes with commas.
        return Ok(Some(Granted { token, scopes: polled.scope.unwrap_or_default().replace(',', " ") }));
    }
    match polled.error.as_deref() {
        Some("authorization_pending") => Ok(None),
        // RFC 8628 §3.5: five seconds more, from now on.
        Some("slow_down") => Err(Ok(5)),
        Some("access_denied") => Err(Err(Failed::Denied)),
        Some("expired_token") => Err(Err(Failed::Expired)),
        Some(other) => Err(Err(Failed::Other(format!("GitHub refused, `{other}`: {}", polled.error_description.unwrap_or_default())))),
        None => Err(Err(Failed::Other("GitHub answered neither a token nor why not".to_string()))),
    }
}

/// Begin a sign-in: a device code, asked of GitHub.
pub async fn begin(http: &reqwest::Client) -> Result<Device, String> {
    let response = http.post(DEVICE).header(reqwest::header::ACCEPT, "application/json").header(reqwest::header::USER_AGENT, USER_AGENT).form(&[("client_id", CLIENT_ID), ("scope", SCOPE)]).send().await.map_err(|error| format!("GitHub could not be asked for a code: {error}"))?;
    let status = response.status();
    let body = response.bytes().await.map_err(|error| format!("GitHub's answer did not arrive: {error}"))?;
    serde_json::from_slice(&body).map_err(|_| format!("GitHub would not begin a sign-in ({status}): {}", String::from_utf8_lossy(&body)))
}

impl Device {
    /// Poll GitHub until the person decides: every `interval` seconds,
    /// five more after each `slow_down`. The answer is the token.
    /// Nothing is kept here.
    pub async fn wait(self, http: &reqwest::Client) -> Result<Granted, Failed> {
        let mut interval = self.interval.max(1);
        loop {
            tokio::time::sleep(Duration::from_secs(interval)).await;
            let asked = http.post(TOKEN).header(reqwest::header::ACCEPT, "application/json").header(reqwest::header::USER_AGENT, USER_AGENT).form(&[("client_id", CLIENT_ID), ("device_code", self.device_code.as_str()), ("grant_type", GRANT)]).send().await;
            let polled = match asked {
                Ok(response) => response.json::<Polled>().await.map_err(|error| Failed::Other(format!("GitHub's answer does not read: {error}")))?,
                // A poll that did not arrive is asked again: the code
                // is still good, and the next may arrive.
                Err(_) => continue,
            };
            match read(polled) {
                Ok(Some(granted)) => return Ok(granted),
                Ok(None) => {}
                Err(Ok(more)) => interval += more,
                Err(Err(failed)) => return Err(failed),
            }
        }
    }
}

/// Whose `token` is, as GitHub says. `None` where GitHub no longer
/// takes the token: it was revoked.
pub async fn user(http: &reqwest::Client, token: &str) -> Result<Option<User>, String> {
    let response = http.get(USER).bearer_auth(token).header(reqwest::header::ACCEPT, "application/vnd.github+json").header(reqwest::header::USER_AGENT, USER_AGENT).send().await.map_err(|error| format!("GitHub could not be asked whose the token is: {error}"))?;
    match response.status().as_u16() {
        200 => response.json().await.map(Some).map_err(|error| format!("GitHub's answer does not read: {error}")),
        401 => Ok(None),
        status => Err(format!("GitHub would not say whose the token is ({status})")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn polled(text: &str) -> Polled {
        serde_json::from_str(text).expect("a poll's answer")
    }

    #[test]
    fn what_a_poll_means() {
        assert_eq!(read(polled(r#"{"error":"authorization_pending"}"#)), Ok(None));
        assert_eq!(read(polled(r#"{"error":"slow_down","interval":10}"#)), Err(Ok(5)));
        assert_eq!(read(polled(r#"{"error":"access_denied"}"#)), Err(Err(Failed::Denied)));
        assert_eq!(read(polled(r#"{"error":"expired_token"}"#)), Err(Err(Failed::Expired)));
        assert_eq!(read(polled(r#"{"access_token":"gho_x","token_type":"bearer","scope":"gist,read:org,repo,workflow"}"#)), Ok(Some(Granted { token: "gho_x".to_string(), scopes: "gist read:org repo workflow".to_string() })));
        assert!(matches!(read(polled(r#"{"error":"incorrect_client_credentials","error_description":"bad"}"#)), Err(Err(Failed::Other(_)))));
    }

    #[test]
    fn a_code_and_a_user_are_read() {
        let device: Device = serde_json::from_str(r#"{"device_code":"d","user_code":"ABCD-1234","verification_uri":"https://github.com/login/device","expires_in":899,"interval":5}"#).expect("a device code");
        assert_eq!((device.user_code.as_str(), device.expires_in, device.interval), ("ABCD-1234", 899, 5));
        let user: User = serde_json::from_str(r#"{"login":"octocat","id":583231,"name":"The Octocat"}"#).expect("a user");
        assert_eq!(user, User { id: 583231, login: "octocat".to_string() });
    }
}
