//! Dependency tools: the tools an agent's image declares, which the
//! daemon makes and runs for it. One is read, and they are listed.
//! Nothing here makes one or deletes one: an agent declares it, and it
//! goes when no agent declares it any more.
//!
//! The rules:
//!
//! 1. **A dependency tool is named by its template's id and its
//!    owner**: the agent whose own it is, or no owner for one that
//!    agents share. Which it is, its image says, as its `scope`.
//! 2. **It is the caller's where an agent the caller made declares
//!    it**, whenever and by whomever it was first started. So a shared
//!    one may be several agents' at once.
//! 3. **What an agent declares is what its last registration
//!    declared.** An agent that has never started has registered
//!    nothing, and so has no dependency tools yet.
//! 4. **This tool did not make it, so it tags it** with its own tag
//!    once the caller is shown to own it, and reaches it by that tag:
//!    see [`register`](crate::register).
//! 5. **A list with no agent named lists each once**: a shared one is
//!    not repeated for each agent that declares it. A list that names
//!    an agent, which the caller made, lists what that agent declares,
//!    the shared ones among them.

use std::collections::{BTreeSet, HashSet};

use diverge_sdk::daemon::endpoints::dependency_tools as daemon;
use diverge_sdk::daemon::reference;
use diverge_sdk::shared::permission::{agents::Key as AgentKey, dependency_tools as keys};
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::instances::{self, At};
use crate::made::{self, Kind};
use crate::owned::Whose;
use crate::page::{self, Asked};
use crate::register;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::target::{self, Reached};

/// The record the daemon answers of one.
pub type Listed = daemon::list::server::response::Listed;

/// A dependency tool, as a caller names it: rule 1.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct One {
    /// Its template, by id.
    pub template: String,
    /// The agent whose own it is: its `template` and `index`. Absent,
    /// the one of that template that agents share.
    #[serde(default)]
    pub owner: Option<At>,
}

/// `list_dependency_tools`'s parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only what this agent declares: one the calling agent made,
    /// by its `template` and `index`. Absent, what every agent the
    /// calling agent made declares, each once.
    #[serde(default)]
    pub agent: Option<At>,
    /// List only the ones after this one: its `template` and its
    /// `owner`. The last of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<One>,
    /// List only the ones before this one. Alone, it asks for the page
    /// that ends just before it.
    #[serde(default)]
    pub before: Option<One>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// A dependency tool, by what names it: its template, and the agent
/// whose own it is, or `None` for a shared one.
pub type Named = (String, Option<(String, u64)>);

/// Where one stands in the order they are listed in: by template, a
/// shared one before the agents' own, and those by agent.
fn place(named: &Named) -> String {
    match &named.1 {
        None => format!("{}\n", named.0),
        Some((agent, index)) => format!("{}\n{agent}\n{index:020}", named.0),
    }
}

/// Tag the one `named`: rule 4. `false` where the daemon has none
/// such.
async fn tag(state: &Shared, named: &Named) -> Result<bool, String> {
    use daemon::tag::client::execute::execute;
    use daemon::tag::client::request::Frame as Request;
    use daemon::tag::server::response::Frame as Answer;
    let request = &Request { dependency: reference(named), tags: vec![register::tag()?], relay: None };
    match state.daemon.open(&state.client, "the dependency tool", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Tagged => Ok(true),
        Answer::NotFound => Ok(false),
        Answer::Forbidden => Err("the daemon does not let this tool tag that dependency tool".to_string()),
        Answer::Error(error) => Err(format!("the dependency tool could not be tagged: {}", error.0)),
    }
}

/// How a request names the one `named`.
fn reference(named: &Named) -> reference::Dependency {
    target::dependency(&named.0, named.1.as_ref())
}

/// The one `named`, as the daemon has it, with its arguments.
pub async fn read(state: &Shared, named: &Named) -> Result<Option<Listed>, String> {
    use daemon::get::client::execute::execute;
    use daemon::get::client::request::Frame as Request;
    use daemon::get::server::response::Frame as Answer;
    let request = &Request { dependency: reference(named), arguments: true, relay: None };
    match state.daemon.open(&state.client, "the dependency tool", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Found(listed) => Ok(Some(listed)),
        Answer::NotFound => Ok(None),
        Answer::Forbidden => Err("the daemon does not let this tool read that dependency tool".to_string()),
        Answer::Error(error) => Err(format!("the dependency tool could not be read: {}", error.0)),
    }
}

/// The ones `named`, as the daemon lists them, without their
/// arguments: the ones it has, in no order.
pub async fn listed(state: &Shared, named: &[Named]) -> Result<Vec<Listed>, String> {
    use daemon::list::client::execute::execute;
    use daemon::list::client::request::{Filter, Frame as Request};
    use daemon::list::server::response::Frame as Answer;
    if named.is_empty() {
        return Ok(Vec::new());
    }
    let tools = named
        .iter()
        .map(|(template, owner)| keys::Key {
            template: template.clone(),
            owner: match owner {
                Some((agent, index)) => keys::Owner::Agent(AgentKey { template: agent.clone(), index: *index }),
                None => keys::Owner::Template,
            },
        })
        .collect();
    let request = &Request { filter: Filter { tools, ..Filter::default() }, arguments: false, count: None, relay: None };
    let (mut answers, cancel) = state.daemon.open(&state.client, "the dependency tools", |handle| async move { execute(&handle, request).await }).await?;
    let mut found: Vec<Listed> = Vec::new();
    let same = |one: &Listed, other: &Listed| one.id == other.id && one.owner == other.owner;
    let outcome = loop {
        match answers.next().await {
            Some(Ok(Answer::Added(listed) | Answer::Changed(listed))) => {
                found.retain(|known| !same(known, &listed));
                found.push(listed);
            }
            Some(Ok(Answer::Removed(listed))) => found.retain(|known| !same(known, &listed)),
            Some(Ok(Answer::Listed)) => break Ok(found),
            Some(Ok(Answer::Forbidden)) => break Err("the daemon does not let this tool list its dependency tools".to_string()),
            Some(Ok(Answer::Error(error))) => break Err(error.0.to_string()),
            Some(Err(error)) => break Err(error.to_string()),
            None => break Err("the daemon ended the list before it was whole".to_string()),
        }
    };
    let _ = cancel.cancel().await;
    outcome
}

/// What names the one a record is of.
pub fn named(listed: &Listed) -> Named {
    let owner = match &listed.owner {
        diverge_sdk::daemon::key::Owner::Agent(agent) => Some((agent.template.clone(), agent.index)),
        diverge_sdk::daemon::key::Owner::Template => None,
    };
    (listed.id.clone(), owner)
}

/// A dependency tool, as a tool states it: `template`, its id;
/// `owner`, the agent whose own it is, absent for a shared one; what
/// its template says; and everything else the daemon has of it.
fn stated(listed: &Listed) -> Value {
    let (template, owner) = named(listed);
    let mut record = serde_json::to_value(listed).unwrap_or_default();
    let mut stated = Map::new();
    stated.insert("template".to_string(), json!(template));
    if let Some((agent, index)) = owner {
        stated.insert("owner".to_string(), json!({ "template": agent, "index": index }));
    }
    let Some(members) = record.as_object_mut() else {
        return Value::Object(stated);
    };
    members.remove("id");
    members.remove("owner");
    // What its template says: the daemon keeps that apart, as `template`.
    if let Some(Value::Object(said)) = members.remove("template") {
        stated.extend(said);
    }
    stated.extend(std::mem::take(members));
    Value::Object(stated)
}

/// The agents of `whose`, as the daemon has them: the ones whose
/// declarations make a dependency tool `whose`. Rule 2.
async fn agents(state: &Shared, whose: Whose<'_>) -> Result<Vec<diverge_sdk::daemon::endpoints::agents::list::server::response::Agent>, String> {
    let made = made::instances(state.store.pool(&state.client).await?, whose, Kind::Agent, None).await?;
    instances::agent::listed(state, &made).await
}

/// The dependency tool of `template` named with the owner `of`, where
/// it is `whose`, tagged: rules 2 to 4.
pub async fn owned(state: &Shared, whose: Whose<'_>, template: &str, of: Option<&At>) -> Result<Reached, String> {
    let named: Named = match of {
        Some(at) => {
            // Rule 2: the agent is the caller's, and declares it.
            let kept = instances::agent::owned(state, whose, at).await?;
            let record = instances::agent::read(state, target::agent(&kept.template, at.index)).await?.ok_or_else(|| format!("the daemon no longer has the agent {} of the template {}", at.index, kept.template))?;
            if !record.dependencies.iter().any(|declared| declared == template) {
                return Err(format!("the agent {} of the template {} declares no dependency tool of the template {template}: an agent declares its dependency tools when it starts, and one that has never started has none yet", at.index, kept.template));
            }
            (template.to_string(), Some((kept.template, at.index)))
        }
        None => {
            if !agents(state, whose).await?.iter().any(|agent| agent.dependencies.iter().any(|declared| declared == template)) {
                return Err(format!("no agent this agent made declares a dependency tool of the template {template}: a dependency tool is reached through an agent the calling agent made, once that agent has started"));
            }
            (template.to_string(), None)
        }
    };
    // Rule 4.
    if !tag(state, &named).await? {
        return Err(match of {
            Some(_) => format!("the daemon has no dependency tool of the template {template} that is that agent's own: one that agents share is named without `owner`"),
            None => format!("the daemon has no shared dependency tool of the template {template}: one that is an agent's own is named with `owner`, the agent"),
        });
    }
    Ok(Reached::Dependency { template: named.0, owner: named.1 })
}

/// `get_dependency_tool`: one dependency tool of `owner`'s, as the
/// daemon has it, with its arguments.
pub async fn get(state: &Shared, owner: &Owner, parameters: One) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let reached = owned(state, whose, parameters.template.trim(), parameters.owner.as_ref()).await?;
    let Reached::Dependency { template, owner } = reached else {
        return Err("that is no dependency tool".to_string());
    };
    match read(state, &(template, owner)).await? {
        Some(listed) => Ok(stated(&listed)),
        None => Err("the daemon no longer has that dependency tool".to_string()),
    }
}

/// `list_dependency_tools`: a page of `owner`'s dependency tools, as
/// `dependency_tools`, with `more_before` and `more_after`. Rule 5.
pub async fn list(state: &Shared, owner: &Owner, parameters: List) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let all = declared(state, whose, parameters.agent.as_ref()).await?;
    let cursor = |one: &Option<One>| one.as_ref().map(|one| place(&(one.template.trim().to_string(), one.owner.as_ref().map(|at| (at.template.trim().to_string(), at.index)))));
    let (after, before) = (cursor(&parameters.after), cursor(&parameters.before));
    let asked = Asked { after: after.as_deref(), before: before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(all, asked, |sorted, cursor| page::by_key(sorted, cursor, |(place, _)| place.as_str()))?;
    let page: Vec<Named> = page.into_iter().map(|(_, named)| named).collect();
    let mut found = listed(state, &page).await?;
    let mut stating = Vec::with_capacity(page.len());
    for one in &page {
        if let Some(at) = found.iter().position(|listed| named(listed) == *one) {
            stating.push(stated(&found.swap_remove(at)));
        }
    }
    Ok(page::answered("dependency_tools", stating, more_before, more_after))
}

/// Every dependency tool that the agents of `whose` declare, or that
/// the one agent `of` declares, each once, tagged, in the order they
/// are listed in, each with its place in it: rules 2 to 5.
pub async fn declared(state: &Shared, whose: Whose<'_>, of: Option<&At>) -> Result<Vec<(String, Named)>, String> {
    let declaring = match of {
        Some(at) => {
            let kept = instances::agent::owned(state, whose, at).await?;
            instances::agent::read(state, target::agent(&kept.template, at.index)).await?.into_iter().collect()
        }
        None => agents(state, whose).await?,
    };
    // Which of the two each declared one is, its agent's own or the
    // shared one, the daemon says by which of them it has: rule 4.
    let (mut all, mut shared): (BTreeSet<(String, Named)>, HashSet<String>) = (BTreeSet::new(), HashSet::new());
    for agent in &declaring {
        for template in &agent.dependencies {
            if shared.contains(template) {
                continue;
            }
            let own: Named = (template.clone(), Some((agent.template.clone(), agent.index)));
            let both: Named = (template.clone(), None);
            if tag(state, &own).await? {
                all.insert((place(&own), own));
            } else if tag(state, &both).await? {
                shared.insert(template.clone());
                all.insert((place(&both), both));
            }
        }
    }
    Ok(all.into_iter().collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameters_are_read() {
        let shared: One = serde_json::from_value(json!({ "template": "cd" })).expect("one");
        assert!(shared.owner.is_none());
        assert!(serde_json::from_value::<One>(json!({ "template": "cd", "owner": { "template": "ab", "index": 1 } })).is_ok());
        assert!(serde_json::from_value::<One>(json!({ "owner": { "template": "ab", "index": 1 } })).is_err());
        assert!(serde_json::from_value::<One>(json!({ "template": "cd", "index": 1 })).is_err());
        assert!(serde_json::from_value::<List>(json!({})).is_ok());
        assert!(serde_json::from_value::<List>(json!({ "agent": { "template": "ab", "index": 1 }, "after": { "template": "cd" }, "count": 5 })).is_ok());
        assert!(serde_json::from_value::<List>(json!({ "agent": "main" })).is_err());
    }

    #[test]
    fn they_are_listed_by_template_the_shared_one_first() {
        let own = |agent: &str, index: u64| ("cd".to_string(), Some((agent.to_string(), index)));
        let shared: Named = ("cd".to_string(), None);
        assert!(place(&shared) < place(&own("ab", 0)));
        // Numbers are in the order of numbers, and not of their digits.
        assert!(place(&own("ab", 9)) < place(&own("ab", 10)) && place(&own("ab", 10)) < place(&own("b", 0)));
        assert!(place(&own("zz", 9)) < place(&("ce".to_string(), None)));
        // How each is named to the daemon.
        assert_eq!(serde_json::to_value(reference(&shared)).expect("JSON"), json!({ "template": "cd", "owner": "template" }));
        assert_eq!(serde_json::to_value(reference(&own("ab", 3))).expect("JSON"), json!({ "template": "cd", "owner": { "agent": { "template": "ab", "index": 3 } } }));
    }
}
