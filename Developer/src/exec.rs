//! `exec`: one command run in the container of something the calling
//! agent owns, and its result answered. That is all it does.
//!
//! The rules:
//!
//! 1. **It runs where the caller owns**: in an agent the caller
//!    made, or a tool of its own. See [`target`](crate::target).
//! 2. **The command is run as it is written**, with no shell between:
//!    `argv`'s first item is a path, or a name looked up on the
//!    container's `PATH`. A shell is asked for by name, as
//!    `["sh", "-c", "…"]`.
//! 3. **What is answered of each output is at most [`CAP`] bytes.**
//!    The command's output past that is read and dropped, so that the
//!    command is not held up, and the answer says it was cut.
//! 4. **A time limit is the caller's to set.** At the limit the
//!    command is cancelled, and what it wrote until then is answered,
//!    with `timed_out`. With none, the call waits for the command.
//! 5. **The answer is the command's own**: the code it exited with, or
//!    the signal that ended it. A command that fails is no error of
//!    this tool: one that never ran is.

use std::collections::BTreeMap;

use diverge_sdk::civilization::endpoints as civilization;
use diverge_sdk::shared::containers::exec::request::Request as Command;
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::fault::{Fault, once_more};
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::target::{self, Reached, Target};
use crate::why::For;

/// How many bytes of each output are answered at most: rule 3.
pub const CAP: usize = 1 << 20;

/// `exec`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Exec {
    /// Where the command runs: `{"type": "agent", "template", "index"}`,
    /// or `{"type": "tool", "template", "owner"}`, `owner` the agent
    /// whose own it is, absent for one that agents share.
    #[serde(rename = "in")]
    pub within: Target,
    /// The command and its arguments, run as they are, with no shell
    /// between. At least one item.
    pub argv: Vec<String>,
    /// The directory it runs in, an absolute path in the container.
    /// Absent, the container's own working directory.
    #[serde(default)]
    pub cwd: Option<String>,
    /// Variables set for it, over the container's own environment.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// How many seconds the command may take: at the limit it is cancelled,
    /// and the answer says `timed_out`. Absent, as long as it takes.
    #[serde(default)]
    pub timeout_seconds: Option<u64>,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// What is kept of one output: rule 3.
#[derive(Debug, Default)]
struct Kept {
    /// The first [`CAP`] bytes of it.
    bytes: Vec<u8>,
    /// Whether there was more.
    cut: bool,
}

impl Kept {
    /// One read of the output.
    fn take(&mut self, piece: &[u8]) {
        let room = CAP - self.bytes.len();
        self.cut |= piece.len() > room;
        self.bytes.extend_from_slice(&piece[..room.min(piece.len())]);
    }

    /// The output, as text: what is not UTF-8 is replaced.
    fn text(&self) -> String {
        String::from_utf8_lossy(&self.bytes).into_owned()
    }
}

/// How a command ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Ended {
    /// It exited, with this code.
    Exited(i32),
    /// This signal ended it.
    Signaled(i32),
    /// Its time ran out, and it was cancelled: rule 4.
    TimedOut,
}

/// `cwd` as the civilization takes it: the path's components from the
/// container's root.
fn components(cwd: &str) -> Result<Vec<String>, String> {
    if !cwd.starts_with('/') {
        return Err(format!("`cwd` is an absolute path in the container, and {cwd:?} is not"));
    }
    Ok(cwd.split('/').filter(|part| !part.is_empty()).map(str::to_string).collect())
}

/// The command these parameters say: rule 2.
fn command(parameters: &Exec) -> Result<Command, String> {
    if parameters.argv.is_empty() {
        return Err("`argv` is the command and its arguments, and has at least one item".to_string());
    }
    if parameters.timeout_seconds == Some(0) {
        return Err("`timeout_seconds` is how long the command may take, and is at least 1".to_string());
    }
    Ok(Command { argv: parameters.argv.clone(), cwd: parameters.cwd.as_deref().map(components).transpose()?, env: parameters.env.clone().into_iter().collect() })
}

/// What `exec` answers: rule 5.
fn answered(ended: Ended, out: &Kept, err: &Kept) -> Value {
    let mut answer = Map::new();
    match ended {
        Ended::Exited(code) => answer.insert("exit_code".to_string(), json!(code)),
        Ended::Signaled(signal) => answer.insert("signal".to_string(), json!(signal)),
        Ended::TimedOut => answer.insert("timed_out".to_string(), json!(true)),
    };
    answer.insert("stdout".to_string(), json!(out.text()));
    answer.insert("stderr".to_string(), json!(err.text()));
    for (name, kept) in [("stdout_truncated", out), ("stderr_truncated", err)] {
        if kept.cut {
            answer.insert(name.to_string(), json!(true));
        }
    }
    Value::Object(answer)
}

/// Run `$command` in one kind of container, `$reached`, and read it to its
/// end: `$family` is the SDK's module of that kind's requests, `$member`
/// the request's member that names the container.
macro_rules! run {
    ($state:expr, $why:expr, $reached:expr, $family:ident, $member:ident, $reference:expr, $command:expr, $deadline:expr) => {{
        use civilization::$family::exec::client::execute::execute;
        use civilization::$family::exec::client::request::Frame as Request;
        use civilization::$family::exec::server::response::Frame as Answer;
        let doing = &format!("run a command in {}", $reached.called());
        let request = &Request { justification: Some($why.says(doing)), $member: $reference, command: $command, relay: None };
        once_more(|| async {
            let (mut answers, cancel) = $state.civilization.open(&$state.client, |handle| async move { execute(&handle, request).await }).await?;
            let (mut out, mut err) = (Kept::default(), Kept::default());
            let ended = loop {
                let next = match $deadline {
                    Some(deadline) => match tokio::time::timeout_at(deadline, answers.next()).await {
                        Ok(next) => next,
                        // Rule 4.
                        Err(_) => break Ok(Ended::TimedOut),
                    },
                    None => answers.next().await,
                };
                match next {
                    Some(Ok(Answer::Stdout(bytes))) => out.take(&bytes),
                    Some(Ok(Answer::Stderr(bytes))) => err.take(&bytes),
                    Some(Ok(Answer::Exited(code))) => break Ok(Ended::Exited(code)),
                    Some(Ok(Answer::Signaled(signal))) => break Ok(Ended::Signaled(signal)),
                    Some(Ok(Answer::NotFound)) => break Err(Fault::Settled($reached.absent())),
                    Some(Ok(Answer::Unauthorized)) => break Err(Fault::refused(doing, None)),
                    Some(Ok(Answer::UnauthorizedWithMessage(message))) => break Err(Fault::refused(doing, Some(message))),
                    Some(Ok(Answer::UnauthorizedWithError(error))) => break Err(Fault::undecided(doing, &error)),
                    Some(Ok(Answer::Error(error))) => break Err(Fault::failed(doing, &error)),
                    Some(Err(error)) => break Err(Fault::Lost(error.to_string())),
                    None => break Err(Fault::Lost("the civilization ended the command's stream before the command ended".to_string())),
                }
            };
            // A command that ended has nothing left to cancel.
            if !matches!(ended, Ok(Ended::Exited(_) | Ended::Signaled(_))) {
                let _ = cancel.cancel().await;
            }
            ended.map(|ended| answered(ended, &out, &err))
        })
        .await
    }};
}

/// `exec`: rules 1 to 5. The answer is `exit_code` or `signal`,
/// `stdout` and `stderr`.
pub async fn exec(state: &Shared, owner: &Owner, parameters: Exec) -> Result<Value, String> {
    let command = command(&parameters)?;
    let why = For::asked(owner, &parameters.justification)?;
    // Rule 1.
    let reached = target::reach(state, owner, why, &parameters.within).await?;
    let deadline = parameters.timeout_seconds.map(|seconds| tokio::time::Instant::now() + std::time::Duration::from_secs(seconds));
    let ran: Result<Value, Fault> = match &reached {
        Reached::Agent { template, index } => run!(state, why, reached, agents, agent, target::agent(template, *index), command, deadline),
        Reached::Tool { template, owner } => run!(state, why, reached, tools, tool, target::tool(template, owner.as_ref()), command, deadline),
    };
    ran.map_err(|fault| match fault {
        Fault::Lost(why) => format!("the command may have run in {}, and how it ended is not known: {why}", reached.called()),
        other => format!("the command did not run: {other}"),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn asked(value: Value) -> Result<Exec, serde_json::Error> {
        serde_json::from_value(value)
    }

    #[test]
    fn the_parameters_are_a_command() {
        let within = json!({ "type": "agent", "template": "ab", "index": 0 });
        let least = asked(json!({ "in": within, "argv": ["ls"], "justification": "why" })).expect("a command");
        assert_eq!(serde_json::to_value(command(&least).expect("a command")).expect("JSON"), json!({ "argv": ["ls"] }));
        let whole = asked(json!({ "in": within, "argv": ["sh", "-c", "echo $A"], "cwd": "/var//log/", "env": { "A": "1" }, "timeout_seconds": 5, "justification": "why" })).expect("a command");
        assert_eq!(serde_json::to_value(command(&whole).expect("a command")).expect("JSON"), json!({ "argv": ["sh", "-c", "echo $A"], "cwd": ["var", "log"], "env": { "A": "1" } }));
        // The root is a directory too.
        assert_eq!(components("/"), Ok(Vec::new()));
        // No command, a directory that is not absolute, and no time at all are refused.
        assert!(command(&asked(json!({ "in": within, "argv": [], "justification": "why" })).expect("parameters")).is_err());
        assert!(command(&asked(json!({ "in": within, "argv": ["ls"], "cwd": "var/log", "justification": "why" })).expect("parameters")).is_err());
        assert!(command(&asked(json!({ "in": within, "argv": ["ls"], "timeout_seconds": 0, "justification": "why" })).expect("parameters")).is_err());
        // Where it runs is required, and a member there is none of is refused.
        assert!(asked(json!({ "argv": ["ls"], "justification": "why" })).is_err());
        assert!(asked(json!({ "in": within, "argv": ["ls"], "shell": true, "justification": "why" })).is_err());
        assert!(asked(json!({ "in": { "type": "account" }, "argv": ["ls"], "justification": "why" })).is_err());
    }

    #[test]
    fn an_output_is_answered_up_to_its_cap_and_says_when_it_was_cut() {
        let mut kept = Kept::default();
        kept.take(b"one ");
        kept.take(b"two");
        assert_eq!((kept.text().as_str(), kept.cut), ("one two", false));
        // Exactly the cap is whole.
        let mut full = Kept::default();
        full.take(&vec![b'a'; CAP - 1]);
        full.take(b"b");
        assert_eq!((full.bytes.len(), full.cut), (CAP, false));
        // One byte more is cut, and what follows is dropped.
        full.take(b"c");
        full.take(b"more");
        assert_eq!((full.bytes.len(), full.cut, full.bytes.last()), (CAP, true, Some(&b'b')));
        // One read that crosses the cap keeps what fits.
        let mut crossing = Kept::default();
        crossing.take(&vec![b'a'; CAP + 10]);
        assert_eq!((crossing.bytes.len(), crossing.cut), (CAP, true));
        // What is not UTF-8 is replaced, and not refused.
        let mut binary = Kept::default();
        binary.take(&[b'a', 0xff, b'b']);
        assert_eq!(binary.text(), "a\u{fffd}b");
    }

    #[test]
    fn the_answer_is_the_commands_own() {
        let (mut out, mut err) = (Kept::default(), Kept::default());
        out.take(b"hello\n");
        assert_eq!(answered(Ended::Exited(3), &out, &err), json!({ "exit_code": 3, "stdout": "hello\n", "stderr": "" }));
        assert_eq!(answered(Ended::Signaled(9), &out, &err), json!({ "signal": 9, "stdout": "hello\n", "stderr": "" }));
        err.cut = true;
        assert_eq!(answered(Ended::TimedOut, &out, &err), json!({ "timed_out": true, "stdout": "hello\n", "stderr": "", "stderr_truncated": true }));
    }
}
