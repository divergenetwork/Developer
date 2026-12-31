//! `api_request` and `frontend_request`: one HTTP request to the API,
//! or to the frontend, of a tool the calling agent owns, and its
//! answer.
//!
//! The rules:
//!
//! 1. **The tool is one the caller owns**. An agent has neither an API
//!    nor a frontend. See [`target`](crate::target).
//! 2. **The request is plain HTTP**: a method, a path with its query,
//!    headers and a body. The civilization carries a status, headers and a
//!    body back, and no trailers, so gRPC is not carried; and a
//!    WebSocket is not carried here.
//! 3. **The path is beneath the door it goes through**: `/api` for an
//!    API request, `/frontend` for a frontend request. No other path
//!    of the tool's program is reached.
//! 4. **A body is sent with its length.** The proxy forwards a body
//!    only where the head says there is one, so `content-length` is
//!    set here to the body's own length, over whatever was given.
//! 5. **What is answered of the body is at most [`CAP`] bytes.** Past
//!    that the request is let go, and the answer says the body was
//!    cut.
//! 6. **An answer is read however the sending of the body ended.** One
//!    that is refused, or that a tool answers early, is answered before
//!    the body is all taken.
//! 7. **A status is an answer, whatever it is.** The tool's `404` or
//!    `500` is no error of this tool: a request that did not reach the
//!    tool is.

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use diverge_sdk::civilization::endpoints as civilization;
use diverge_sdk::shared::containers::api::request::Head;
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::fault::{Fault, once_more, said};
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::target::{self, Reached, Target};
use crate::why::For;

/// How many bytes of a body are answered at most: rule 5.
pub const CAP: usize = 1 << 20;

/// A request's headers, as a caller writes them.
#[derive(Debug, Clone, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Headers {
    /// Each name with its value.
    Named(BTreeMap<String, String>),
    /// Each a name and a value, in their order: a name may repeat.
    Listed(Vec<(String, String)>),
}

/// The parameters of `api_request` and of `frontend_request`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Ask {
    /// The tool: `{"type": "tool", "template", "owner"}`, `owner` the
    /// agent whose own it is, absent for one that agents share.
    pub tool: Target,
    /// The method, as HTTP writes it. Absent, `GET`.
    #[serde(default)]
    pub method: Option<String>,
    /// The path and the query: beneath `/api` for an API request, and
    /// beneath `/frontend` for a frontend request.
    pub path: String,
    /// The headers: an object of names and values, or a list of
    /// `[name, value]` pairs where a name repeats.
    #[serde(default)]
    pub headers: Option<Headers>,
    /// The body, as text.
    #[serde(default)]
    pub body: Option<String>,
    /// The body, as base64, where it is not text. Not beside `body`.
    #[serde(default)]
    pub body_base64: Option<String>,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// Which of a tool's two doors a request goes through: rule 3.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Door {
    /// Its API, beneath `/api`.
    Api,
    /// Its frontend, beneath `/frontend`.
    Frontend,
}

impl Door {
    /// What every path through it begins with.
    fn prefix(self) -> &'static str {
        match self {
            Door::Api => "/api",
            Door::Frontend => "/frontend",
        }
    }

    /// What it is called.
    fn called(self) -> &'static str {
        match self {
            Door::Api => "API",
            Door::Frontend => "frontend",
        }
    }
}

/// The head and the body these parameters say: rules 2 to 4.
fn request(door: Door, parameters: &Ask) -> Result<(Head, Option<Vec<u8>>), String> {
    let body = match (&parameters.body, &parameters.body_base64) {
        (Some(_), Some(_)) => return Err("a request has one body: `body`, as text, or `body_base64`, and not both".to_string()),
        (Some(text), None) => Some(text.clone().into_bytes()),
        (None, Some(encoded)) => Some(STANDARD.decode(encoded.trim()).map_err(|error| format!("`body_base64` is not base64: {error}"))?),
        (None, None) => None,
    };
    let method = parameters.method.as_deref().unwrap_or("GET").trim().to_ascii_uppercase();
    if method.is_empty() || !method.bytes().all(|byte| byte.is_ascii_alphabetic()) {
        return Err(format!("`method` is an HTTP method, as `GET` or `POST`, and {:?} is not", parameters.method.as_deref().unwrap_or_default()));
    }
    let mut headers: Vec<(String, String)> = match &parameters.headers {
        Some(Headers::Named(named)) => named.iter().map(|(name, value)| (name.clone(), value.clone())).collect(),
        Some(Headers::Listed(listed)) => listed.clone(),
        None => Vec::new(),
    };
    if let Some((name, _)) = headers.iter().find(|(name, value)| name.is_empty() || name.bytes().any(|byte| byte.is_ascii_whitespace() || byte == b':') || value.contains(['\r', '\n'])) {
        return Err(format!("the header {name:?} is not one HTTP carries: a name has no space and no `:`, and a value is one line"));
    }
    // Rule 4.
    headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-length") && !name.eq_ignore_ascii_case("transfer-encoding"));
    if let Some(body) = &body {
        headers.push(("content-length".to_string(), body.len().to_string()));
    }
    let head = Head { method, path: parameters.path.clone(), headers };
    // Rule 3.
    if !head.beneath(door.prefix()) {
        return Err(format!("the path of {} {} request is `{prefix}` or beneath it, as `{prefix}/items?page=2`, with no `.` or `..` segment, and {:?} is not", article(door), door.called(), parameters.path, prefix = door.prefix()));
    }
    Ok((head, body))
}

/// `a` or `an`, before what `door` is called.
fn article(door: Door) -> &'static str {
    match door {
        Door::Api => "an",
        Door::Frontend => "a",
    }
}

/// What is kept of an answer's body: rule 5.
#[derive(Debug, Default)]
struct Body {
    /// The first [`CAP`] bytes of it.
    bytes: Vec<u8>,
    /// Whether there was more.
    cut: bool,
}

impl Body {
    /// One piece of the body. `false` once the cap is passed, and no
    /// more is to be read.
    fn take(&mut self, piece: &[u8]) -> bool {
        let room = CAP - self.bytes.len();
        self.cut |= piece.len() > room;
        self.bytes.extend_from_slice(&piece[..room.min(piece.len())]);
        !self.cut
    }
}

/// What a request answers: `status`, `headers`, and the body, as
/// `body` where it is text and as `body_base64` where it is not.
fn answered(status: u16, headers: Vec<(String, String)>, body: Body) -> Value {
    let mut answer = Map::new();
    answer.insert("status".to_string(), json!(status));
    answer.insert("headers".to_string(), json!(headers));
    let Body { mut bytes, cut } = body;
    // A body cut in the middle of a character is text up to that character.
    if let (true, Err(error)) = (cut, std::str::from_utf8(&bytes))
        && error.error_len().is_none()
    {
        bytes.truncate(error.valid_up_to());
    }
    match String::from_utf8(bytes) {
        Ok(text) => answer.insert("body".to_string(), json!(text)),
        Err(binary) => answer.insert("body_base64".to_string(), json!(STANDARD.encode(binary.as_bytes()))),
    };
    if cut {
        answer.insert("body_truncated".to_string(), json!(true));
    }
    Value::Object(answer)
}

/// Send one request through one door of the tool `$reached`, and read its
/// answer: `$door` is the door's module in the SDK, and `$none` the answer
/// of a tool that has no such door.
macro_rules! send {
    ($state:expr, $why:expr, $reached:expr, $door:ident, $reference:expr, $head:expr, $body:expr, $none:ident) => {{
        use civilization::tools::$door::client::execute::execute;
        use civilization::tools::$door::client::request::Frame as Request;
        use civilization::tools::$door::server::response::Frame as Answer;
        let doing = &format!("send {} {} to {}", $head.method, $head.path.split('?').next().unwrap_or_default(), $reached.called());
        let request = &Request { justification: Some($why.says(doing)), tool: $reference, head: $head, relay: None };
        let sent: &Option<Vec<u8>> = &$body;
        once_more(|| async {
            let (mut answers, sending) = $state.civilization.open(&$state.client, |handle| async move { execute(&handle, request).await }).await?;
            // Rule 6. A piece is at most what one frame carries.
            for piece in sent.iter().flat_map(|body| body.chunks(1 << 20)) {
                if sending.body(piece).await.is_err() {
                    break;
                }
            }
            let _ = sending.end().await;
            let head = match answers.next().await {
                Some(Ok(Answer::Head(head))) => head,
                Some(Ok(Answer::Body(_))) => return Err(Fault::Lost("the tool answered a body before a status".to_string())),
                Some(Ok(Answer::NotFound)) => return Err(Fault::Settled($reached.absent())),
                Some(Ok(Answer::$none)) => return Err(Fault::Settled("the tool's image serves none: its `DIVERGE.md` says whether it has an `api` and a `frontend`".to_string())),
                Some(Ok(Answer::Unauthorized)) => return Err(Fault::refused(doing, None)),
                Some(Ok(Answer::UnauthorizedWithMessage(message))) => return Err(Fault::refused(doing, Some(message))),
                Some(Ok(Answer::UnauthorizedWithError(error))) => return Err(Fault::undecided(doing, &error)),
                Some(Ok(Answer::Error(error))) => return Err(Fault::failed(doing, &error)),
                Some(Err(error)) => return Err(Fault::Lost(format!("the answer did not arrive: {error}"))),
                None => return Err(Fault::Lost("the tool answered nothing".to_string())),
            };
            let mut body = Body::default();
            loop {
                match answers.next().await {
                    Some(Ok(Answer::Body(bytes))) => {
                        // Rule 5.
                        if !body.take(&bytes) {
                            let _ = sending.cancel().await;
                            break;
                        }
                    }
                    Some(Ok(Answer::Error(error))) => return Err(Fault::Lost(format!("the answer broke off: {}", said(&error)))),
                    Some(Ok(_)) => return Err(Fault::Lost("the answer broke off".to_string())),
                    Some(Err(error)) => return Err(Fault::Lost(format!("the answer broke off: {error}"))),
                    None => break,
                }
            }
            Ok(answered(head.status, head.headers.into_iter().collect(), body))
        })
        .await
    }};
}

/// `api_request` and `frontend_request`: rules 1 to 7.
pub async fn ask(state: &Shared, owner: &Owner, door: Door, parameters: Ask) -> Result<Value, String> {
    let (head, body) = request(door, &parameters)?;
    // Rule 1.
    if matches!(parameters.tool, Target::Agent { .. }) {
        return Err(format!("an agent has no {}: `tool` is a tool", door.called()));
    }
    let why = For::asked(owner, &parameters.justification)?;
    let reached = target::reach(state, owner, why, &parameters.tool).await?;
    let Reached::Tool { template, owner } = &reached else {
        return Err("an agent has neither an API nor a frontend".to_string());
    };
    let reference = target::tool(template, owner.as_ref());
    let sent: Result<Value, Fault> = match door {
        Door::Api => send!(state, why, reached, api, reference, head, body, NoApi),
        Door::Frontend => send!(state, why, reached, frontend, reference, head, body, NoFrontend),
    };
    sent.map_err(|fault| match fault {
        Fault::Lost(why) => format!("the {} of {} was asked, and its answer was not had whole: {why}", door.called(), reached.called()),
        other => format!("the {} of {} was not asked: {other}", door.called(), reached.called()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(mut value: Value) -> Ask {
        value["justification"] = json!("why");
        serde_json::from_value(value).expect("parameters")
    }

    fn tool() -> Value {
        json!({ "type": "tool", "template": "ab", "owner": { "template": "cd", "index": 0 } })
    }

    #[test]
    fn the_parameters_are_a_request() {
        // The least: a path, and so a GET with no body.
        let (head, body) = request(Door::Api, &asked(json!({ "tool": tool(), "path": "/api/items?page=2" }))).expect("a request");
        assert_eq!((head.method.as_str(), head.path.as_str(), head.headers.len(), body), ("GET", "/api/items?page=2", 0, None));
        // A body is sent with its own length, over whatever was said of it.
        let (head, body) = request(Door::Api, &asked(json!({ "tool": tool(), "method": "post", "path": "/api/items", "headers": { "Content-Type": "application/json", "Content-Length": "999" }, "body": "{\"a\":1}" }))).expect("a request");
        assert_eq!(head.method, "POST");
        assert_eq!(head.headers, vec![("Content-Type".to_string(), "application/json".to_string()), ("content-length".to_string(), "7".to_string())]);
        assert_eq!(body.as_deref(), Some(&b"{\"a\":1}"[..]));
        // Headers as pairs, where a name repeats; and a body that is not text.
        let (head, body) = request(Door::Frontend, &asked(json!({ "tool": tool(), "method": "PUT", "path": "/frontend", "headers": [["accept", "a"], ["accept", "b"]], "body_base64": "AP8=" }))).expect("a request");
        assert_eq!(head.headers, vec![("accept".to_string(), "a".to_string()), ("accept".to_string(), "b".to_string()), ("content-length".to_string(), "2".to_string())]);
        assert_eq!(body, Some(vec![0, 0xff]));
    }

    #[test]
    fn what_is_no_request_is_refused() {
        let refused = |door: Door, value: Value| request(door, &asked(value)).is_err();
        // A path is beneath its own door, and climbs out of nothing.
        assert!(refused(Door::Api, json!({ "tool": tool(), "path": "/frontend/x" })));
        assert!(refused(Door::Frontend, json!({ "tool": tool(), "path": "/api/x" })));
        assert!(refused(Door::Api, json!({ "tool": tool(), "path": "/apix" })));
        assert!(refused(Door::Api, json!({ "tool": tool(), "path": "/api/../mcp" })));
        assert!(refused(Door::Api, json!({ "tool": tool(), "path": "/mcp" })));
        assert!(!refused(Door::Api, json!({ "tool": tool(), "path": "/api" })));
        // Two bodies, base64 that is none, a method that is none, a header that is two lines.
        assert!(refused(Door::Api, json!({ "tool": tool(), "path": "/api", "body": "a", "body_base64": "YQ==" })));
        assert!(refused(Door::Api, json!({ "tool": tool(), "path": "/api", "body_base64": "not base64!" })));
        assert!(refused(Door::Api, json!({ "tool": tool(), "path": "/api", "method": "GET /x" })));
        assert!(refused(Door::Api, json!({ "tool": tool(), "path": "/api", "headers": { "x": "a\r\nb: c" } })));
        assert!(refused(Door::Api, json!({ "tool": tool(), "path": "/api", "headers": { "x y": "a" } })));
        // A member there is none of, and no path, are no parameters at all.
        assert!(serde_json::from_value::<Ask>(json!({ "tool": tool(), "justification": "why" })).is_err());
        assert!(serde_json::from_value::<Ask>(json!({ "tool": tool(), "path": "/api", "url": "x", "justification": "why" })).is_err());
    }

    #[test]
    fn a_body_is_answered_as_text_where_it_is_text_and_up_to_its_cap() {
        let whole = |bytes: &[u8]| {
            let mut body = Body::default();
            assert!(body.take(bytes));
            body
        };
        assert_eq!(answered(200, vec![("content-type".to_string(), "text/plain".to_string())], whole(b"hi")), json!({ "status": 200, "headers": [["content-type", "text/plain"]], "body": "hi" }));
        assert_eq!(answered(404, Vec::new(), whole(b"")), json!({ "status": 404, "headers": [], "body": "" }));
        assert_eq!(answered(200, Vec::new(), whole(&[0, 0xff])), json!({ "status": 200, "headers": [], "body_base64": "AP8=" }));
        // Past the cap it is cut, and says so; no more is to be read.
        let mut long = Body::default();
        assert!(long.take(&vec![b'a'; CAP]));
        assert!(!long.take(b"b"));
        let answer = answered(200, Vec::new(), long);
        assert_eq!((answer["body"].as_str().map(str::len), answer["body_truncated"].clone()), (Some(CAP), json!(true)));
        // One cut in the middle of a character is text up to that character.
        let mut split = Body::default();
        split.take(&vec![b'a'; CAP - 1]);
        assert!(!split.take("é".as_bytes()));
        let answer = answered(200, Vec::new(), split);
        assert_eq!((answer["body"].as_str().map(str::len), answer.get("body_base64")), (Some(CAP - 1), None));
    }
}
