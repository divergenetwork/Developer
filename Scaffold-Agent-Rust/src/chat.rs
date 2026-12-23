//! A chat run, and a run of the agent's own: messages taken, each
//! answered, until none waits.
//!
//! The rules:
//!
//! 1. **What is taken is said back first.** Every message's parts go
//!    out as user chunks, each under the `key` the message came with,
//!    before any of them is answered. That is how the civilization logs a
//!    message with its sender, and how a sender watching finds it.
//! 2. **Every message is answered**, in order: see [`answer`].
//! 3. **Then the run looks for more.** Messages that arrived while it
//!    worked are one more turn, by rules 1 and 2.
//! 4. **Nothing waiting ends the run**, and closes the queue in the
//!    same look: see [`queue`](crate::queue).
//! 5. **A run of the agent's own was handed nothing.** It says what it
//!    has to say, and then goes on from rule 3.
//!
//! The scaffold answers with fixed words. A real agent puts the
//! conversation to its model in [`answer`], and keeps the conversation
//! in its `Instance` database between runs.

use diverge_sdk::container_proxy::inside::agent::run::request::Message;
use diverge_sdk::provider::endpoints::containers::agents::run::server::response::user_parts;
use rmcp::model::ContentBlock;

use crate::chunks::{Out, notification, said};
use crate::claim::Claim;
use crate::queue::{CloseOnDrop, QUEUE};
use crate::state::Shared;
use crate::{civilization, register, tools};

/// The run. `first` is the messages `/run` was handed, or `None` for
/// a run of the agent's own.
pub async fn run(state: Shared, claim: Claim, generation: u64, first: Option<Vec<Message>>, out: Out) -> Option<()> {
    // Both held for the run's life: one run at a time, and its queue
    // closed however it ends.
    let (_claim, _closing) = (claim, CloseOnDrop(&QUEUE, generation));
    let mut calls = 0;
    let mut turn = match first {
        Some(messages) => Some(messages),
        // Rule 5.
        None => {
            out.say(said("This is a run of my own: nobody asked for it, and I was handed nothing.")).await?;
            QUEUE.take_or_close().await
        }
    };
    while let Some(messages) = turn {
        // Rule 1.
        for message in &messages {
            for part in user_parts(&message.key, message.content.clone()) {
                out.say(part).await?;
            }
        }
        // Rule 2.
        for message in &messages {
            answer(&state, &text(&message.content), &mut calls, &out).await?;
        }
        // Rules 3 and 4.
        turn = QUEUE.take_or_close().await;
    }
    Some(())
}

/// A message's text: its text parts, joined. The scaffold reads
/// nothing else of a message, and its `.diverge/DIVERGE.md` says so:
/// it takes no image, no audio and no file.
fn text(content: &[ContentBlock]) -> String {
    content.iter().filter_map(|block| if let ContentBlock::Text(text) = block { Some(text.text.as_str()) } else { None }).collect::<Vec<_>>().join("\n")
}

/// What one message asks for, by its first word.
#[derive(Debug, PartialEq, Eq)]
enum Asked<'a> {
    /// `call <tool> [arguments]`: call a tool the agent is served.
    Call { tool: &'a str, arguments: Option<&'a str> },
    /// `later`: ask for a run of the agent's own.
    Later,
    /// `civilization`: ask the civilization its version.
    Civilization,
    /// Anything else: a greeting.
    Greeting,
}

/// Read what `text` asks for.
fn asked(text: &str) -> Asked<'_> {
    let text = text.trim();
    let (word, rest) = text.split_once(char::is_whitespace).map_or((text, ""), |(word, rest)| (word, rest.trim()));
    match word {
        "call" if !rest.is_empty() => {
            let (tool, arguments) = rest.split_once(char::is_whitespace).map_or((rest, None), |(tool, arguments)| (tool, Some(arguments.trim())));
            Asked::Call { tool, arguments: arguments.filter(|arguments| !arguments.is_empty()) }
        }
        "later" if rest.is_empty() => Asked::Later,
        "civilization" if rest.is_empty() => Asked::Civilization,
        _ => Asked::Greeting,
    }
}

/// Answer one message. Each arm is one thing an agent can do in a
/// run; whatever fails is said as a notification, and the run goes on.
async fn answer(state: &Shared, text: &str, calls: &mut u64, out: &Out) -> Option<()> {
    match asked(text) {
        // A tool the agent is served, called: the call, then the
        // tool's response, tied by the call's id.
        Asked::Call { tool, arguments } => {
            *calls += 1;
            let (called, response) = tools::call(&state.client, &format!("call-{calls}"), tool, arguments).await;
            out.say(called).await?;
            match response {
                Ok(response) => out.say(response).await,
                Err(why) => out.say(notification("tool", why, false)).await,
            }
        }
        // A run of the agent's own: the proxy starts it when this run
        // has ended, and hands it nothing.
        Asked::Later => match state.client.autonomous().await {
            Ok(()) => out.say(said("I have asked for a run of my own. It begins when this one has ended.")).await,
            Err(error) => out.say(notification("autonomous", error.to_string(), false)).await,
        },
        // The civilization, asked through the proxy.
        Asked::Civilization => match civilization::version(&state.client).await {
            Ok(version) => out.say(said(format!("The civilization I run under is Diverge {version}."))).await,
            Err(why) => out.say(notification("civilization", why, false)).await,
        },
        // The databases, and the tools, read.
        Asked::Greeting => {
            let greeting = register::arguments().map_or("Hello", |arguments| arguments.greeting.as_str());
            out.say(said(format!("{greeting}! You said: {text}"))).await?;
            match state.store.one_more(&state.client).await {
                Ok(answered) => out.say(said(format!("That is message {} I have answered, and message {} that agents of my image have answered.", answered.mine, answered.everyones))).await?,
                Err(why) => out.say(notification("store", why, false)).await?,
            }
            match tools::names(&state.client).await {
                Ok(names) if names.is_empty() => out.say(said("I am served no tools.")).await,
                Ok(names) => out.say(said(format!("I am served {} tools: {}. Say `call <tool> {{…}}` and I call one.", names.len(), names.join(", ")))).await,
                Err(why) => out.say(notification("tools", why, false)).await,
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_message_asks_for() {
        assert_eq!(asked("hello there"), Asked::Greeting);
        assert_eq!(asked("  later "), Asked::Later);
        assert_eq!(asked("later on"), Asked::Greeting);
        assert_eq!(asked("civilization"), Asked::Civilization);
        assert_eq!(asked("call"), Asked::Greeting);
        assert_eq!(asked("call memory_remember"), Asked::Call { tool: "memory_remember", arguments: None });
        assert_eq!(asked("call memory_remember {\"text\": \"hi\"}"), Asked::Call { tool: "memory_remember", arguments: Some("{\"text\": \"hi\"}") });
    }

    #[test]
    fn a_message_is_its_text() {
        assert_eq!(text(&[ContentBlock::text("one"), ContentBlock::text("two")]), "one\ntwo");
        assert_eq!(text(&[]), "");
    }
}
