//! Whose a thing is: what every tool that acts on a container, its log
//! or its databases asks before it acts.
//!
//! The rules:
//!
//! 1. **An agent or a standalone tool is the caller's where the caller
//!    made it** through this tool: see [`made`](crate::made).
//! 2. **A dependency tool is the caller's where an agent the caller
//!    made declares it**, whenever and by whomever that tool was first
//!    started: see [`dependencies`](crate::dependencies).
//! 3. **The caller itself is not the caller's**, nor is what the caller
//!    declares, nor a sandbox, nor anything else on the daemon.
//! 4. **What is not the caller's is answered as though it were not
//!    there.**

use diverge_sdk::daemon::reference;
use serde::Deserialize;

use crate::instances::{self, At};
use crate::owned::Whose;
use crate::register;
use crate::sandboxes::Owner;
use crate::state::Shared;

/// A thing, as a caller names it, in the shape the daemon's own `logs`
/// names one.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum Target {
    /// An agent the caller made.
    Agent {
        /// Its template, by id.
        template: String,
        /// Its number among the agents of that template.
        index: u64,
    },
    /// A standalone tool the caller made.
    StandaloneTool {
        /// Its template, by id.
        template: String,
        /// Its number among the tools of that template.
        index: u64,
    },
    /// A dependency tool that an agent the caller made declares.
    DependencyTool {
        /// Its template, by id.
        template: String,
        /// The agent whose own it is: its `template` and `index`.
        /// Absent, the one of that template that agents share.
        #[serde(default)]
        owner: Option<At>,
    },
}

/// A thing that was found to be the caller's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Reached {
    /// An agent.
    Agent { template: String, index: u64 },
    /// A standalone tool.
    Tool { template: String, index: u64 },
    /// A dependency tool: an agent's own, or the shared one where
    /// `owner` is `None`.
    Dependency { template: String, owner: Option<(String, u64)> },
}

impl Reached {
    /// How a caller names it: what a [`Target`] of it is written as.
    pub fn named(&self) -> serde_json::Value {
        match self {
            Reached::Agent { template, index } => serde_json::json!({ "type": "agent", "template": template, "index": index }),
            Reached::Tool { template, index } => serde_json::json!({ "type": "standalone_tool", "template": template, "index": index }),
            Reached::Dependency { template, owner: Some((agent, index)) } => serde_json::json!({ "type": "dependency_tool", "template": template, "owner": { "template": agent, "index": index } }),
            Reached::Dependency { template, owner: None } => serde_json::json!({ "type": "dependency_tool", "template": template }),
        }
    }

    /// What it is called, in an answer.
    pub fn called(&self) -> String {
        match self {
            Reached::Agent { template, index } => format!("the agent {index} of the template {template}"),
            Reached::Tool { template, index } => format!("the standalone tool {index} of the template {template}"),
            Reached::Dependency { template, owner: Some((agent, index)) } => format!("the dependency tool of the template {template} of the agent {index} of the template {agent}"),
            Reached::Dependency { template, owner: None } => format!("the shared dependency tool of the template {template}"),
        }
    }
}

/// How a request names an agent.
pub fn agent(template: &str, index: u64) -> reference::Agent {
    reference::Agent::TemplateIndex { template: template.to_string(), index }
}

/// How a request names a standalone tool.
pub fn tool(template: &str, index: u64) -> reference::Tool {
    reference::Tool::TemplateIndex { template: template.to_string(), index }
}

/// How a request names a dependency tool: an agent's own, or the
/// shared one where `owner` is `None`.
pub fn dependency(template: &str, owner: Option<&(String, u64)>) -> reference::Dependency {
    let owner = match owner {
        Some((template, index)) => reference::Owner::Agent(agent(template, *index)),
        None => reference::Owner::Template,
    };
    reference::Dependency { template: template.to_string(), owner }
}

/// The thing `target` names, where it is `owner`'s: rules 1 to 4.
pub async fn reach(state: &Shared, owner: &Owner, target: &Target) -> Result<Reached, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    match target {
        Target::Agent { template, index } => {
            let kept = instances::agent::owned(state, whose, &At { template: template.clone(), index: *index }).await?;
            Ok(Reached::Agent { template: kept.template, index: *index })
        }
        Target::StandaloneTool { template, index } => {
            let kept = instances::tool::owned(state, whose, &At { template: template.clone(), index: *index }).await?;
            Ok(Reached::Tool { template: kept.template, index: *index })
        }
        Target::DependencyTool { template, owner: of } => crate::dependencies::owned(state, whose, template.trim(), of.as_ref()).await,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_thing_is_named_as_the_daemons_logs_name_one() {
        let agent: Target = serde_json::from_value(json!({ "type": "agent", "template": "ab", "index": 2 })).expect("a target");
        assert_eq!(agent, Target::Agent { template: "ab".to_string(), index: 2 });
        let tool: Target = serde_json::from_value(json!({ "type": "standalone_tool", "template": "ab", "index": 0 })).expect("a target");
        assert_eq!(tool, Target::StandaloneTool { template: "ab".to_string(), index: 0 });
        // A dependency tool is an agent's own, or the shared one.
        let own: Target = serde_json::from_value(json!({ "type": "dependency_tool", "template": "cd", "owner": { "template": "ab", "index": 2 } })).expect("a target");
        assert_eq!(own, Target::DependencyTool { template: "cd".to_string(), owner: Some(At { template: "ab".to_string(), index: 2 }) });
        let shared: Target = serde_json::from_value(json!({ "type": "dependency_tool", "template": "cd" })).expect("a target");
        assert_eq!(shared, Target::DependencyTool { template: "cd".to_string(), owner: None });
        // No other kind of thing, a member a kind has none of, and a thing with no number are refused.
        for wrong in [json!({ "type": "account", "issuer": "i", "subject": "s" }), json!({ "type": "agent", "template": "ab" }), json!({ "type": "agent", "name": "main" }), json!({ "type": "agent", "template": "ab", "index": 0, "owner": null }), json!({ "template": "ab", "index": 0 })] {
            assert!(serde_json::from_value::<Target>(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_thing_reached_is_named_to_the_daemon_by_its_template_and_its_number() {
        assert_eq!(serde_json::to_value(agent("ab", 2)).expect("JSON"), json!({ "template": "ab", "index": 2 }));
        assert_eq!(serde_json::to_value(tool("ab", 0)).expect("JSON"), json!({ "template": "ab", "index": 0 }));
        assert_eq!(serde_json::to_value(dependency("cd", Some(&("ab".to_string(), 2)))).expect("JSON"), json!({ "template": "cd", "owner": { "agent": { "template": "ab", "index": 2 } } }));
        assert_eq!(serde_json::to_value(dependency("cd", None)).expect("JSON"), json!({ "template": "cd", "owner": "template" }));
        let own = Reached::Dependency { template: "cd".to_string(), owner: Some(("ab".to_string(), 2)) };
        assert!(own.called().contains("cd") && own.called().contains("the agent 2"));
        assert!(Reached::Agent { template: "ab".to_string(), index: 2 }.called().starts_with("the agent 2 "));
        // What it is named as is what names it.
        for reached in [own, Reached::Dependency { template: "cd".to_string(), owner: None }, Reached::Agent { template: "ab".to_string(), index: 2 }, Reached::Tool { template: "ef".to_string(), index: 0 }] {
            assert!(serde_json::from_value::<Target>(reached.named()).is_ok(), "{reached:?}");
        }
    }
}
