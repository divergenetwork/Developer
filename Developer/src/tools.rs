//! Tools: the MCP-server containers agents have. One is given to an
//! agent and taken from it, one is read, and they are listed.
//!
//! Nothing here makes a tool or deletes one. A tool is there while an
//! agent has it: its image declares the tool's template, or its record
//! lists it. It goes when no agent has it any more.
//!
//! The rules:
//!
//! 1. **A tool is named by its template's id and its owner**: the
//!    agent whose own it is, or no owner for one that agents share.
//!    Which it is, its image says, as its `scope`.
//! 2. **It is the caller's where an agent the caller made has it**,
//!    whenever and by whomever it was first started. So a shared one
//!    may be several agents' at once.
//! 3. **It is the caller's too where the caller itself was given it
//!    here**, by `add_tool`, and has it still. No other tool the
//!    caller has is the caller's: not this one, not a sandbox, and not
//!    one a person gave it, whatever its template says.
//! 4. **What an agent's image declares is what its last registration
//!    declared.** An agent that has never started has registered
//!    nothing, and so has only the tools its record lists.
//! 5. **A tool is given from a template the caller made**, to an agent
//!    the caller made or to the caller itself, and taken from no
//!    other: see [`templates`](crate::templates).
//! 6. **An agent that has a template already is given nothing**, and
//!    where that agent is the caller itself and the tool was not given
//!    here, that is this tool's error: rule 3 holds only if what was
//!    given here is told from what was there before.
//! 7. **This tool did not make it, so it tags it** with its own tag
//!    once the caller is shown to own it, and reaches it by that tag:
//!    see [`register`](crate::register).
//! 8. **A list with no agent named lists each once**: a shared one is
//!    not repeated for each agent that has it. A list that names an
//!    agent lists what that agent has, the shared ones among them.

use std::collections::{BTreeSet, HashSet};

use diverge_sdk::civilization::endpoints::agents::list::server::response::Agent as Record;
use diverge_sdk::civilization::endpoints::tools as civilization;
use diverge_sdk::civilization::key;
use diverge_sdk::civilization::patch::Operation;
use diverge_sdk::civilization::reference;
use diverge_sdk::shared::permission::{agents::Key as AgentKey, tools as keys};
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
use crate::store::failed;
use crate::target::{self, Reached};

/// The record the civilization answers of one.
pub type Listed = civilization::list::server::response::Listed;

/// A tool, as a caller names it: rule 1.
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

/// `list_tools`' parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only what this agent has: one the calling agent made, or
    /// the calling agent itself, by its `template` and `index`.
    /// Absent, what every agent the calling agent made has and what
    /// the calling agent was given, each once.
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

/// The parameters of `add_tool` and of `remove_tool`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Give {
    /// The tool template, by its id: one the calling agent made.
    pub template: String,
    /// The agent: one the calling agent made, by its `template` and
    /// `index`. Absent, the calling agent itself.
    #[serde(default)]
    pub agent: Option<At>,
}

/// A tool, by what names it: its template, and the agent whose own it
/// is, or `None` for a shared one.
pub type Named = (String, Option<(String, u64)>);

/// Where one stands in the order they are listed in: by template, a
/// shared one before the agents' own, and those by agent.
fn place(named: &Named) -> String {
    match &named.1 {
        None => format!("{}\n", named.0),
        Some((agent, index)) => format!("{}\n{agent}\n{index:020}", named.0),
    }
}

/// What giving an agent a tool, or taking one, came to, where it was
/// not done.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Refused {
    /// The agent has a call or a read into that tool unanswered: the
    /// civilization takes no tool from an agent in the middle of one.
    Active,
    /// The civilization does not let this tool do it.
    Forbidden,
    /// The civilization has no tool template of that id.
    NoTemplate,
    /// The civilization has no such agent.
    NoAgent,
    /// Anything else, in the civilization's words.
    Failed(String),
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::Active => f.write_str("the agent has a call or a read into that tool unanswered: it is taken once that is answered"),
            Refused::Forbidden => f.write_str("the civilization does not let this tool give that tool template to that agent, or take it"),
            Refused::NoTemplate => f.write_str("the civilization has no tool template of that id any more"),
            Refused::NoAgent => f.write_str("the civilization has no such agent any more"),
            Refused::Failed(why) => f.write_str(why),
        }
    }
}

/// One change to the tools the record of `agent` lists, of the tool
/// template `id`. The civilization judges it by this tool's leave to give
/// and take tools, and by nothing else, so an agent is changed in or
/// out of a run alike.
async fn change(state: &Shared, agent: reference::Agent, id: &str, operation: Operation) -> Result<(), Refused> {
    use diverge_sdk::civilization::endpoints::agents::edit::client::execute::execute;
    use diverge_sdk::civilization::endpoints::agents::edit::client::request::Frame as Request;
    use diverge_sdk::civilization::endpoints::agents::edit::server::response::{Frame as Answer, ToolRefusal};
    let request = &Request { agent, patch: vec![operation], relay: None };
    match state.civilization.open(&state.client, "the agent", |handle| async move { execute(&handle, request).await }).await.map_err(Refused::Failed)? {
        Answer::Edited => Ok(()),
        Answer::PartlyEdited { failed } => Err(match failed.into_iter().find(|failure| failure.template == id).map(|failure| failure.reason) {
            Some(ToolRefusal::Active) => Refused::Active,
            Some(ToolRefusal::Forbidden) => Refused::Forbidden,
            Some(ToolRefusal::NotFound) => Refused::NoTemplate,
            Some(ToolRefusal::Error(error)) => Refused::Failed(error.0.to_string()),
            None => Refused::Failed("the civilization did not say what came of it".to_string()),
        }),
        Answer::NotFound => Err(Refused::NoAgent),
        Answer::Forbidden => Err(Refused::Forbidden),
        Answer::Active => Err(Refused::Active),
        Answer::InUse => Err(Refused::Failed("the civilization says a name is taken, and no name was given".to_string())),
        Answer::Error(error) => Err(Refused::Failed(error.0.to_string())),
    }
}

/// The path of the tool template `id` among an agent's `tools`.
fn path(id: &str) -> String {
    format!("/tools/{id}")
}

/// Give `agent` the tool of the template `id`: its record lists it
/// from now on, and the tool is there.
pub async fn give(state: &Shared, agent: reference::Agent, id: &str) -> Result<(), Refused> {
    change(state, agent, id, Operation::Add { path: path(id), value: json!({}) }).await
}

/// Take the tool of the template `id` from `agent`: its record lists
/// it no more, and a tool no agent has is gone.
pub async fn take(state: &Shared, agent: reference::Agent, id: &str) -> Result<(), Refused> {
    change(state, agent, id, Operation::Remove { path: path(id) }).await
}

/// Tag the one `named`: rule 7. `false` where the civilization has none
/// such.
async fn tag(state: &Shared, named: &Named) -> Result<bool, String> {
    use civilization::tag::client::execute::execute;
    use civilization::tag::client::request::Frame as Request;
    use civilization::tag::server::response::Frame as Answer;
    let request = &Request { tool: reference(named), tags: vec![register::tag()?], relay: None };
    match state.civilization.open(&state.client, "the tool", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Tagged => Ok(true),
        Answer::NotFound => Ok(false),
        Answer::Forbidden => Err("the civilization does not let this tool tag that tool".to_string()),
        Answer::Error(error) => Err(format!("the tool could not be tagged: {}", error.0)),
    }
}

/// How a request names the one `named`.
fn reference(named: &Named) -> reference::Tool {
    target::tool(&named.0, named.1.as_ref())
}

/// The one `named`, as the civilization has it, with its arguments.
pub async fn read(state: &Shared, named: &Named) -> Result<Option<Listed>, String> {
    use civilization::get::client::execute::execute;
    use civilization::get::client::request::Frame as Request;
    use civilization::get::server::response::Frame as Answer;
    let request = &Request { tool: reference(named), arguments: true, relay: None };
    match state.civilization.open(&state.client, "the tool", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Found(listed) => Ok(Some(listed)),
        Answer::NotFound => Ok(None),
        Answer::Forbidden => Err("the civilization does not let this tool read that tool".to_string()),
        Answer::Error(error) => Err(format!("the tool could not be read: {}", error.0)),
    }
}

/// The ones `named`, as the civilization lists them, without their
/// arguments: the ones it has, in no order.
pub async fn listed(state: &Shared, named: &[Named]) -> Result<Vec<Listed>, String> {
    use civilization::list::client::execute::execute;
    use civilization::list::client::request::{Filter, Frame as Request};
    use civilization::list::server::response::Frame as Answer;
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
    let (mut answers, cancel) = state.civilization.open(&state.client, "the tools", |handle| async move { execute(&handle, request).await }).await?;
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
            Some(Ok(Answer::Forbidden)) => break Err("the civilization does not let this tool list its tools".to_string()),
            Some(Ok(Answer::Error(error))) => break Err(error.0.to_string()),
            Some(Err(error)) => break Err(error.to_string()),
            None => break Err("the civilization ended the list before it was whole".to_string()),
        }
    };
    let _ = cancel.cancel().await;
    outcome
}

/// What names the one a record is of; `None` for one that another
/// civilization runs, which is no tool here to name.
pub fn named(listed: &Listed) -> Option<Named> {
    match &listed.owner {
        key::Owner::Agent(agent) => Some((listed.id.clone(), Some((agent.template.clone(), agent.index)))),
        key::Owner::Template => Some((listed.id.clone(), None)),
        key::Owner::Civilization(_) => None,
    }
}

/// A tool, as a tool states it: `template`, its id; `owner`, the
/// agent whose own it is, absent for a shared one; what its template
/// says; and everything else the civilization has of it.
fn stated(listed: &Listed) -> Value {
    let mut record = serde_json::to_value(listed).unwrap_or_default();
    let mut stated = Map::new();
    stated.insert("template".to_string(), json!(listed.id));
    if let Some((_, Some((agent, index)))) = named(listed) {
        stated.insert("owner".to_string(), json!({ "template": agent, "index": index }));
    }
    let Some(members) = record.as_object_mut() else {
        return Value::Object(stated);
    };
    members.remove("id");
    members.remove("owner");
    // What its template says: the civilization keeps that apart, as `template`.
    if let Some(Value::Object(said)) = members.remove("template") {
        stated.extend(said);
    }
    stated.extend(std::mem::take(members));
    Value::Object(stated)
}

/// Whether the agent `record` has a tool of the template `template`:
/// its record lists it, or its image declares it. Rules 2 and 4.
fn has(record: &Record, template: &str) -> bool {
    record.tools.contains_key(template) || record.dependencies.iter().any(|declared| declared == template)
}

/// The agents of `whose`, as the civilization has them: the ones whose
/// tools are `whose`. Rule 2.
async fn agents(state: &Shared, whose: Whose<'_>) -> Result<Vec<Record>, String> {
    let made = made::instances(state.store.pool(&state.client).await?, whose, Kind::Agent, None).await?;
    instances::agent::listed(state, &made).await
}

/// The calling agent of `whose`, as the civilization has it.
async fn caller(state: &Shared, whose: Whose<'_>) -> Result<Record, String> {
    instances::agent::read(state, target::agent(&whose.owner.template, whose.owner.index)).await?.ok_or_else(|| "the civilization has no record of the calling agent that this tool may read".to_string())
}

/// Whether `whose` itself was given the template `template` here, and
/// has it still: rule 3.
async fn given(state: &Shared, whose: Whose<'_>, template: &str) -> Result<bool, String> {
    if !made::owns(state.store.pool(&state.client).await?, whose, Kind::Given, template).await? {
        return Ok(false);
    }
    Ok(caller(state, whose).await?.tools.contains_key(template))
}

/// Whether `at` is the calling agent of `whose` itself.
fn itself(whose: Whose<'_>, at: &At) -> bool {
    at.template.trim() == whose.owner.template && at.index == whose.owner.index
}

/// The tool of `template` named with the owner `of`, where it is
/// `whose`, tagged: rules 2, 3 and 7.
pub async fn owned(state: &Shared, whose: Whose<'_>, template: &str, of: Option<&At>) -> Result<Reached, String> {
    let named: Named = match of {
        // Rule 3.
        Some(at) if itself(whose, at) => {
            if !given(state, whose, template).await? {
                return Err(format!("this agent was given no tool of the template {template} through this tool: of its own tools it reaches only the ones `add_tool` gave it"));
            }
            (template.to_string(), Some((whose.owner.template.clone(), whose.owner.index)))
        }
        // Rule 2: the agent is the caller's, and has it.
        Some(at) => {
            let kept = instances::agent::owned(state, whose, at).await?;
            let record = instances::agent::read(state, target::agent(&kept.template, at.index)).await?.ok_or_else(|| format!("the civilization no longer has the agent {} of the template {}", at.index, kept.template))?;
            if !has(&record, template) {
                return Err(format!("the agent {} of the template {} has no tool of the template {template}: `add_tool` gives it one, and what its image declares it has once it has started", at.index, kept.template));
            }
            (template.to_string(), Some((kept.template, at.index)))
        }
        None => {
            if !agents(state, whose).await?.iter().any(|agent| has(agent, template)) && !given(state, whose, template).await? {
                return Err(format!("no agent this agent made has a tool of the template {template}, and this agent was given none through this tool: a tool is reached through an agent the calling agent made, or once `add_tool` gave it to the calling agent"));
            }
            (template.to_string(), None)
        }
    };
    // Rule 7.
    if !tag(state, &named).await? {
        return Err(match of {
            Some(_) => format!("the civilization has no tool of the template {template} that is that agent's own: one that agents share is named without `owner`"),
            None => format!("the civilization has no shared tool of the template {template}: one that is an agent's own is named with `owner`, the agent"),
        });
    }
    Ok(Reached::Tool { template: named.0, owner: named.1 })
}

/// `get_tool`: one tool of `owner`'s, as the civilization has it, with its
/// arguments.
pub async fn get(state: &Shared, owner: &Owner, parameters: One) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let Reached::Tool { template, owner } = owned(state, whose, parameters.template.trim(), parameters.owner.as_ref()).await? else {
        return Err("that is no tool".to_string());
    };
    match read(state, &(template, owner)).await? {
        Some(listed) => Ok(stated(&listed)),
        None => Err("the civilization no longer has that tool".to_string()),
    }
}

/// `list_tools`: a page of `owner`'s tools, as `tools`, with
/// `more_before` and `more_after`. Rule 8.
pub async fn list(state: &Shared, owner: &Owner, parameters: List) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let all = had(state, whose, parameters.agent.as_ref()).await?;
    let cursor = |one: &Option<One>| one.as_ref().map(|one| place(&(one.template.trim().to_string(), one.owner.as_ref().map(|at| (at.template.trim().to_string(), at.index)))));
    let (after, before) = (cursor(&parameters.after), cursor(&parameters.before));
    let asked = Asked { after: after.as_deref(), before: before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(all, asked, |sorted, cursor| page::by_key(sorted, cursor, |(place, _)| place.as_str()))?;
    let page: Vec<Named> = page.into_iter().map(|(_, named)| named).collect();
    let mut found = listed(state, &page).await?;
    let mut stating = Vec::with_capacity(page.len());
    for one in &page {
        if let Some(at) = found.iter().position(|listed| named(listed).as_ref() == Some(one)) {
            stating.push(stated(&found.swap_remove(at)));
        }
    }
    Ok(page::answered("tools", stating, more_before, more_after))
}

/// The tool of the template `template` that the agent `agent` has,
/// tagged: its own, or the shared one, whichever the civilization has.
/// `None` where it has neither, as for a tool another civilization runs.
/// Rule 7.
async fn which(state: &Shared, template: &str, agent: &(String, u64)) -> Result<Option<Named>, String> {
    let own: Named = (template.to_string(), Some(agent.clone()));
    if tag(state, &own).await? {
        return Ok(Some(own));
    }
    let shared: Named = (template.to_string(), None);
    Ok(tag(state, &shared).await?.then_some(shared))
}

/// Every tool that the agents of `whose` have and that `whose` was
/// given, or that the one agent `of` has, each once, tagged, in the
/// order they are listed in, each with its place in it: rules 2, 3, 7
/// and 8.
pub async fn had(state: &Shared, whose: Whose<'_>, of: Option<&At>) -> Result<Vec<(String, Named)>, String> {
    let pool = state.store.pool(&state.client).await?;
    // Each agent, and the templates of its that count: all a made
    // agent has, and what the calling agent was given here.
    let mut having: Vec<((String, u64), Vec<String>)> = Vec::new();
    let mine = |record: Record, given: &[String]| ((record.template.clone(), record.index), given.iter().filter(|template| record.tools.contains_key(*template)).cloned().collect::<Vec<_>>());
    let all = |record: Record| ((record.template.clone(), record.index), record.tools.keys().cloned().chain(record.dependencies.iter().cloned()).collect::<Vec<_>>());
    match of {
        Some(at) if itself(whose, at) => having.push(mine(caller(state, whose).await?, &made::templates(pool, whose, Kind::Given).await?)),
        Some(at) => {
            let kept = instances::agent::owned(state, whose, at).await?;
            having.extend(instances::agent::read(state, target::agent(&kept.template, at.index)).await?.map(all));
        }
        None => {
            having.extend(agents(state, whose).await?.into_iter().map(all));
            let given = made::templates(pool, whose, Kind::Given).await?;
            if !given.is_empty() {
                having.push(mine(caller(state, whose).await?, &given));
            }
        }
    }
    // Which of the two each one is, its agent's own or the shared
    // one, the civilization says by which of them it has: rule 7.
    let (mut found, mut shared): (BTreeSet<(String, Named)>, HashSet<String>) = (BTreeSet::new(), HashSet::new());
    for (agent, templates) in &having {
        for template in templates {
            if shared.contains(template) {
                continue;
            }
            if let Some(named) = which(state, template, agent).await? {
                if named.1.is_none() {
                    shared.insert(template.clone());
                }
                found.insert((place(&named), named));
            }
        }
    }
    Ok(found.into_iter().collect())
}

/// The agent a tool is given to or taken from: one of `whose`, or
/// `whose` itself where none is named, and whether it is. Rule 5.
async fn receiver(state: &Shared, whose: Whose<'_>, agent: Option<&At>) -> Result<((String, u64), bool), String> {
    match agent {
        None => Ok(((whose.owner.template.clone(), whose.owner.index), true)),
        Some(at) if itself(whose, at) => Ok(((whose.owner.template.clone(), whose.owner.index), true)),
        Some(at) => instances::agent::owned(state, whose, at).await.map(|kept| ((kept.template, at.index), false)).map_err(|_| format!("the agent {} of the template {} is neither one this agent made nor this agent itself: a tool is given to no other, and taken from no other", at.index, at.template.trim())),
    }
}

/// The calling agent of `whose` was given the template `template`
/// here, or was not: rule 3.
async fn keep(state: &Shared, whose: Whose<'_>, template: &str, given: bool) -> Result<(), String> {
    let mut connection = state.store.pool(&state.client).await?.acquire().await.map_err(failed)?;
    match given {
        true => made::own(&mut connection, whose, Kind::Given, template).await,
        false => made::disown(&mut connection, whose, Kind::Given, template).await,
    }
}

/// `add_tool`: rules 5 and 6. The answer is `added`, true; the
/// `agent`; and `tool`, what names the tool the agent now has.
pub async fn add(state: &Shared, owner: &Owner, parameters: Give) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let template = parameters.template.trim();
    let pool = state.store.pool(&state.client).await?;
    // Rule 5.
    if !made::owns(pool, whose, Kind::ToolTemplate, template).await? {
        return Err(format!("this agent has no tool template {template}: a tool is given from a template the calling agent made, which `create_tool_template` makes"));
    }
    let (agent, own) = receiver(state, whose, parameters.agent.as_ref()).await?;
    let record = instances::agent::read(state, target::agent(&agent.0, agent.1)).await?.ok_or("the civilization no longer has that agent")?;
    let answer = |named: Option<Named>| {
        let mut answer = json!({ "added": true, "agent": { "template": agent.0, "index": agent.1 } });
        if let Some((template, owner)) = named {
            answer["tool"] = Reached::Tool { template, owner }.named();
        }
        answer
    };
    // Rule 6.
    if has(&record, template) {
        if own && !made::owns(pool, whose, Kind::Given, template).await? {
            return Err(format!("this agent has a tool of the template {template} already, which it was not given through this tool: it is left as it is, and is not this agent's to act on"));
        }
        return Ok(answer(which(state, template, &agent).await?));
    }
    // Rule 3: kept before it is given, so that one given is never one
    // that is not kept.
    if own {
        keep(state, whose, template, true).await?;
    }
    if let Err(refused) = give(state, target::agent(&agent.0, agent.1), template).await {
        if own {
            let _ = keep(state, whose, template, false).await;
        }
        return Err(format!("the tool was not given: {refused}"));
    }
    Ok(answer(which(state, template, &agent).await?))
}

/// `remove_tool`: rule 5. The answer is `removed`, true, and the
/// `agent`; and `declared`, true, where the agent's image declares the
/// same template, and so the agent has the tool still.
pub async fn remove(state: &Shared, owner: &Owner, parameters: Give) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let template = parameters.template.trim();
    let pool = state.store.pool(&state.client).await?;
    let (agent, own) = receiver(state, whose, parameters.agent.as_ref()).await?;
    // Rule 5: from the caller itself, only what was given here.
    let mine = match own {
        true => made::owns(pool, whose, Kind::Given, template).await?,
        false => made::owns(pool, whose, Kind::ToolTemplate, template).await?,
    };
    if !mine {
        return Err(match own {
            true => format!("this agent was given no tool of the template {template} through this tool: it takes from itself only what `add_tool` gave it"),
            false => format!("this agent has no tool template {template}: a tool is taken only where it is of a template the calling agent made"),
        });
    }
    let record = instances::agent::read(state, target::agent(&agent.0, agent.1)).await?;
    if record.as_ref().is_some_and(|record| record.tools.contains_key(template)) {
        take(state, target::agent(&agent.0, agent.1), template).await.or_else(|refused| if refused == Refused::NoAgent { Ok(()) } else { Err(format!("the tool was not taken: {refused}. Nothing was done")) })?;
    }
    if own {
        keep(state, whose, template, false).await?;
    }
    let mut answer = json!({ "removed": true, "agent": { "template": agent.0, "index": agent.1 } });
    if record.is_some_and(|record| record.dependencies.iter().any(|declared| declared == template)) {
        answer["declared"] = json!(true);
    }
    Ok(answer)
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
        // A tool is given by its template, to an agent or to the caller itself.
        let own: Give = serde_json::from_value(json!({ "template": "cd" })).expect("to the caller");
        assert!(own.agent.is_none());
        assert!(serde_json::from_value::<Give>(json!({ "template": "cd", "agent": { "template": "ab", "index": 1 } })).is_ok());
        // Not by a number: a tool has none.
        assert!(serde_json::from_value::<Give>(json!({ "tool": { "template": "cd", "index": 0 } })).is_err());
        assert!(serde_json::from_value::<Give>(json!({ "agent": { "template": "ab", "index": 1 } })).is_err());
    }

    #[test]
    fn they_are_listed_by_template_the_shared_one_first() {
        let own = |agent: &str, index: u64| ("cd".to_string(), Some((agent.to_string(), index)));
        let shared: Named = ("cd".to_string(), None);
        let mut places = vec![place(&own("ab", 10)), place(&own("ab", 2)), place(&shared), place(&("ce".to_string(), None)), place(&own("aa", 3))];
        places.sort();
        assert_eq!(places, [place(&shared), place(&own("aa", 3)), place(&own("ab", 2)), place(&own("ab", 10)), place(&("ce".to_string(), None))]);
    }

    #[test]
    fn a_tool_is_given_and_taken_by_its_templates_id_among_the_agents_tools() {
        assert_eq!(path("abc"), "/tools/abc");
        assert_eq!(serde_json::to_value(Operation::Add { path: path("abc"), value: json!({}) }).expect("JSON"), json!({ "op": "add", "path": "/tools/abc", "value": {} }));
        assert_eq!(serde_json::to_value(Operation::Remove { path: path("abc") }).expect("JSON"), json!({ "op": "remove", "path": "/tools/abc" }));
        assert!(Refused::Active.to_string().contains("unanswered"));
    }

    #[test]
    fn an_agent_has_what_its_record_lists_and_what_its_image_declares() {
        let agent = |tools: Value, dependencies: Value| serde_json::from_value::<Record>(json!({ "template": "ab", "index": 0, "creator": { "type": "agent", "template": "x", "index": 0 }, "created": "2026-01-01T00:00:00Z", "active": false, "deployed": false, "logs_index": 0, "tools": tools, "dependencies": dependencies, "permissions": [], "tags": [] }));
        let record = agent(json!({ "cd": {} }), json!(["ef"])).expect("an agent's record");
        assert!(has(&record, "cd") && has(&record, "ef") && !has(&record, "gh"));
    }
}
