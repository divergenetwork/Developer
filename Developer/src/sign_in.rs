//! `add_github_account`: a GitHub account, signed in by a person, and
//! kept.
//!
//! An account is signed in at GitHub's own page, by a device code:
//! the tool asks GitHub for a code, a person opens the page and enters
//! it, and the tool's poll is answered the account's token. The tool
//! has no page of its own to show the code on. It puts a request,
//! which carries the page and the code, to whoever the caller names,
//! and withdraws it once the sign-in has ended. The request takes no
//! answer: signing in at GitHub is the answer.

use std::time::Duration;

use diverge_sdk::civilization::endpoints::requests::create::client::execute::execute;
use diverge_sdk::civilization::endpoints::requests::create::client::request::{Frame as Request, Only, To};
use diverge_sdk::civilization::endpoints::requests::create::server::response::Frame as Answer;
use futures_util::StreamExt as _;
use rmcp::model::ContentBlock;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::fault::{Fault, once_more};
use crate::github::{self, Failed};
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::why::For;

/// `add_github_account`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Add {
    /// Who is asked to sign in: any of accounts, agents and tools,
    /// each by name or by tag, and more than one of each. The request
    /// goes to every one named. Absent, it goes to everyone the tool
    /// may ask.
    #[serde(default)]
    pub recipients: Option<Only>,
    /// How many seconds to wait for the sign-in. Absent, for as long
    /// as GitHub's code is good, which is also the most: about fifteen
    /// minutes.
    #[serde(default)]
    pub timeout_seconds: Option<u64>,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// What the request says: where to go, the code to enter there, and
/// what signing in gives.
fn asked(page: &str, code: &str, minutes: u64) -> String {
    format!(
        "Please sign in to GitHub, to add your GitHub account to the Diverge Developer tool.\n\nOpen {page} and enter the code {code}.\n\nGitHub will name the application as GitHub CLI, and ask you to let it reach your repositories, your organizations, your gists and your workflows: {scopes}. The Developer tool keeps the sign-in, and uses it to clone, push and make repositories as you.\n\nThe code is good for {minutes} minutes. There is nothing to answer here: this request is withdrawn once the sign-in has gone through.",
        scopes = github::SCOPE.replace(' ', ", ")
    )
}

/// What is asked of the civilization.
const DOING: &str = "ask for a GitHub account to be signed in, which this Developer tool then keeps";

/// The request, made: read to the civilization's `created`. A request that
/// goes to nobody, or that the authorizer does not let the tool make, is
/// the failure, and no sign-in is waited for.
async fn made(answers: &mut (impl futures_util::Stream<Item = Result<Answer, impl std::fmt::Display>> + Unpin)) -> Result<(), Fault> {
    loop {
        return match answers.next().await {
            Some(Ok(Answer::Created(_))) => Ok(()),
            Some(Ok(Answer::Responded(_))) => continue,
            Some(Ok(Answer::NoRecipient)) => Err(Fault::Settled("the request to sign in would go to nobody: none of the recipients named exists and may be asked".to_string())),
            Some(Ok(Answer::Unauthorized)) => Err(Fault::refused(DOING, None)),
            Some(Ok(Answer::UnauthorizedWithMessage(message))) => Err(Fault::refused(DOING, Some(message))),
            Some(Ok(Answer::UnauthorizedWithError(error))) => Err(Fault::undecided(DOING, &error)),
            Some(Ok(Answer::Error(error))) => Err(Fault::failed(DOING, &error)),
            Some(Err(error)) => Err(Fault::Settled(format!("the request to sign in could not be made: {error}"))),
            None => Err(Fault::Settled("the civilization ended the request to sign in before it was made".to_string())),
        };
    }
}

/// `add_github_account`: the account signed in, and kept.
///
/// The rules:
///
/// 1. **A code is asked of GitHub first.** No request is made for a
///    sign-in that cannot begin.
/// 2. **The request carries the page and the code**, and goes to the
///    recipients named, or to everyone. It is made before anything is
///    waited for: one that goes to nobody ends the call there.
/// 3. **What is waited for is the sign-in, not an answer.** The tool
///    polls GitHub until a person has entered the code. An answer to
///    the request ends the request, as any answer does, and the
///    sign-in is still waited for.
/// 4. **For `timeout_seconds`, and no longer than the code is good.**
/// 5. **The request is withdrawn when the wait ends**, however it
///    ends: signed in, denied, expired or timed out.
/// 6. **Whose the token is, GitHub says.** The request names no
///    account: the one added is the one of whoever signed in.
/// 7. **An account signed in is kept**, in place of what was kept of
///    it before. The answer is its `login`, its `id` and the `scopes`
///    its token has. The token is not answered.
pub async fn add(state: &Shared, owner: &Owner, parameters: Add) -> Result<Value, String> {
    if parameters.timeout_seconds == Some(0) {
        return Err("`timeout_seconds` is how long to wait, and is at least 1".to_string());
    }
    let why = For::asked(owner, &parameters.justification)?;
    // Rule 1.
    let device = github::begin(&state.http).await?;
    // Rule 4.
    let seconds = parameters.timeout_seconds.map_or(device.expires_in, |asked| asked.min(device.expires_in));
    // Rule 2.
    let request = &Request { justification: Some(why.says(DOING)), request: vec![ContentBlock::text(asked(&device.verification_uri, &device.user_code, device.expires_in / 60))], to: parameters.recipients.map_or(To::All, To::Only), respondable: false, relay: None };
    let (mut answers, withdraw) = once_more(|| async {
        let (mut answers, withdraw) = state.civilization.open(&state.client, |handle| async move { execute(&handle, request).await }).await?;
        made(&mut answers).await?;
        Ok((answers, withdraw))
    })
    .await?;
    // Rule 3.
    let waited = async {
        let signing_in = device.wait(&state.http);
        tokio::pin!(signing_in);
        let timeout = tokio::time::sleep(Duration::from_secs(seconds));
        tokio::pin!(timeout);
        let mut open = true;
        loop {
            tokio::select! {
                signed_in = &mut signing_in => break signed_in.map_err(|failed| match failed {
                    Failed::Denied => "the sign-in was denied at GitHub".to_string(),
                    Failed::Expired => "GitHub's code expired before anyone signed in".to_string(),
                    Failed::Other(why) => format!("the sign-in at GitHub failed: {why}"),
                }),
                () = &mut timeout => break Err(format!("nobody signed in at GitHub within {seconds} seconds")),
                // An answer, which ends the request and not the wait.
                answer = answers.next(), if open => open = matches!(answer, Some(Ok(Answer::Created(_)))),
            }
        }
    }
    .await;
    // Rule 5.
    let _ = withdraw.cancel().await;
    let granted = waited?;
    // Rule 6.
    let user = github::user(&state.http, &granted.token).await?.ok_or("GitHub answered a token, and then would not say whose it is")?;
    // Rule 7.
    state.store.add(&state.client, crate::register::namespace()?, &user, &granted).await?;
    Ok(json!({ "login": user.login, "id": user.id, "scopes": granted.scopes.split_whitespace().collect::<Vec<_>>() }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_request_says_the_page_the_code_and_what_is_asked_for() {
        let text = asked("https://github.com/login/device", "ABCD-1234", 14);
        assert!(text.contains("Open https://github.com/login/device and enter the code ABCD-1234."), "{text}");
        assert!(text.contains("GitHub CLI"), "{text}");
        assert!(text.contains("repo, read:org, gist, workflow"), "{text}");
        assert!(text.contains("good for 14 minutes"), "{text}");
    }

    #[test]
    fn the_parameters_are_read() {
        let add: Add = serde_json::from_value(json!({ "justification": "why" })).expect("nothing more is required");
        assert!(add.recipients.is_none() && add.timeout_seconds.is_none());
        let add: Add = serde_json::from_value(json!({
            "timeout_seconds": 120,
            "recipients": { "accounts": [{ "issuer": "https://identity.diverge.network", "subject": "ronald.admin" }], "agent_tags": ["oncall"] },
            "justification": "why",
        }))
        .expect("every member");
        assert_eq!(add.recipients.expect("recipients").accounts.len(), 1);
        assert!(serde_json::from_value::<Add>(json!({ "issuer": "github", "justification": "why" })).is_err());
    }
}
