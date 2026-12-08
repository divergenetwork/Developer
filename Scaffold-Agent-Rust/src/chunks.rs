//! The chunks a run says, and the way out for them.
//!
//! A run is a stream of chunks, and only chunks. What the agent says
//! is an assistant chunk; what it was handed is said back first, as
//! user chunks; a tool it calls is a call chunk and then its response;
//! anything that went wrong is a notification.

use diverge_sdk::provider::endpoints::containers::agents::run::server::response::{AgenticLoopChunk, AssistantTextContentChunk, NotificationChunk};
use rmcp::model::TextContent;
use serde_json::Value;
use tokio::sync::mpsc::Sender;

/// What the agent says, as text.
pub fn said(text: impl Into<String>) -> AgenticLoopChunk {
    AgenticLoopChunk::AssistantTextContent(AssistantTextContentChunk { r#type: Default::default(), parent_tool_call_id: None, logprobs: None, inner: TextContent::new(text.into()) })
}

/// Something that went wrong, for whoever reads the log. Not fatal:
/// the run goes on. A fatal one is the run's last word.
pub fn notification(kind: &str, error: impl Into<String>, is_fatal: bool) -> AgenticLoopChunk {
    AgenticLoopChunk::Notification(NotificationChunk { r#type: Default::default(), is_fatal, message: Value::Object([("kind".to_string(), Value::from(kind)), ("error".to_string(), Value::from(error.into()))].into_iter().collect()), meta: None })
}

/// A run's way out: every chunk it says goes down this, to the stream
/// `/run` answered with.
pub struct Out(pub Sender<AgenticLoopChunk>);

impl Out {
    /// Say one chunk. `None` is nobody listening any more: the proxy
    /// let go of the run, and the run ends there, which `?` does.
    pub async fn say(&self, chunk: AgenticLoopChunk) -> Option<()> {
        self.0.send(chunk).await.ok()
    }
}
