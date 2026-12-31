//! Tools: the MCP-server containers agents have. One is given to an
//! agent and taken from it, read, listed and deleted.
//!
//! A tool is made by giving an agent its template: attaching it. Taken
//! from an agent it is detached, and stays, with its data, until it is
//! deleted.
//!
//! The rules:
//!
//! 1. **A tool is named by its template's id and its owner**: the
//!    agent whose own it is, or no owner for one that agents share.
//!    Which it is, its image says, as its `scope`.
//! 2. **It is the caller's where it is an agent's own that the caller
//!    made**, whether that agent has it now or not.
//! 3. **A shared one is the caller's where an agent the caller made has
//!    it, or had it**: that is kept when it is given, since a tool no
//!    agent has says nothing of who did: see [`made`](crate::made).
//! 4. **It is the caller's too where the caller itself was given it
//!    here**, by `add_tool`, until it is deleted. No other tool the
//!    caller has is the caller's: not this one, not a sandbox, and not
//!    one a person gave it, whatever its template says.
//! 5. **A tool is given from a template the caller made**, to an agent
//!    the caller made or to the caller itself, and taken from no
//!    other: see [`templates`](crate::templates).
//! 6. **An agent that has a template already is given nothing**, and
//!    where that agent is the caller itself and the tool was not given
//!    here, that is this tool's error: rule 4 holds only if what was
//!    given here is told from what was there before.
//! 7. **A tool its agent's own template lists is that agent's for as long
//!    as the agent exists**, and is not taken from it.
//! 8. **Only a tool that nothing has is deleted**, and that nothing names
//!    as its authorizer.
//! 9. **A list with no agent named lists each once**: a shared one is
//!    not repeated for each agent that has it. A list that names an
//!    agent lists what that agent has, the shared ones among them, and
//!    its own that were taken from it.

use diverge_sdk::civilization::authorizer::Named as Naming;
use diverge_sdk::civilization::endpoints::agents;
use diverge_sdk::civilization::endpoints::tools as civilization;
use diverge_sdk::civilization::endpoints::tools::list::client::request::Filter;
use diverge_sdk::civilization::key;
use diverge_sdk::civilization::key::exact;
use diverge_sdk::civilization::reference;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::civilization::{asked, gathered};
use crate::fault::Fault;
use crate::instances::{self, At};
use crate::made::{self, Kind};
use crate::owned::Whose;
use crate::page::{self, Asked};
use crate::register;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::store::failed;
use crate::target::{self, Reached};
use crate::why::For;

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

/// `delete_tool`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Delete {
    /// Its template, by id.
    pub template: String,
    /// The agent whose own it is. Absent, the one agents share.
    #[serde(default)]
    pub owner: Option<At>,
    /// Why, for whoever authorizes it.
    pub justification: String,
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
    /// Why, for whoever authorizes it.
    pub justification: String,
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

/// How a filter names the one `named`.
pub fn exactly(named: &Named) -> exact::Tool {
    exact::Tool {
        template: named.0.clone(),
        owner: match &named.1 {
            Some((template, index)) => exact::Owner::Agent(exact::Agent { template: template.clone(), index: *index }),
            None => exact::Owner::Template,
        },
    }
}

/// What still has a tool, or names it as its authorizer, in words: rule 8.
pub fn in_use(agents: &[key::Agent], named: &Naming) -> String {
    let mut said = Vec::new();
    let mut say = |what: &str, which: Vec<String>, does: &str| {
        if !which.is_empty() {
            said.push(format!("{what}{} {} {does}", if which.len() == 1 { "" } else { "s" }, which.join(", ")));
        }
    };
    say("the agent", agents.iter().map(|agent| format!("{}/{}", agent.template, agent.index)).collect(), "had it when asked");
    say("the account", named.accounts.iter().map(|account| format!("{} of {}", account.subject, account.issuer)).collect(), "named it an authorizer");
    say("the agent template", named.agent_templates.clone(), "named it an authorizer");
    say("the tool template", named.tool_templates.clone(), "named it an authorizer");
    said.join("; ")
}

/// Take the tool of the template `id` from the agent `from`, which is
/// `doing`. `None` where the agent has it no more, or why it has it
/// still.
pub async fn take(state: &Shared, why: For<'_>, doing: &str, from: &Owner, id: &str) -> Result<Option<String>, Fault> {
    asked!(state, agents::detach, why, doing, { agent: target::agent(&from.template, from.index), templates: vec![id.to_string()] }, {
        Answer::Detached | Answer::NotFound => Ok(None),
        Answer::Active { .. } => Ok(Some("its agent is in the middle of a call into it, and a tool is not taken from an agent that is".to_string())),
        // Rule 7.
        Answer::InTemplate { .. } => Ok(Some("its agent's own template lists it, so the agent has it for as long as it exists".to_string())),
    })
}

/// The one `named`, as the civilization has it, with its arguments where
/// `arguments` asks for them.
pub async fn read(state: &Shared, why: For<'_>, named: &Named, arguments: bool) -> Result<Option<Listed>, Fault> {
    let reached = Reached::Tool { template: named.0.clone(), owner: named.1.clone() };
    asked!(state, civilization::get, why, format!("read {}", reached.called()), { tool: target::tool(&named.0, named.1.as_ref()), arguments }, {
        Answer::Found(listed) => Ok(Some(listed)),
        Answer::NotFound => Ok(None),
    })
}

/// The tools `filter` lets through, without their arguments, in no order.
async fn filtered(state: &Shared, why: For<'_>, filter: Filter) -> Result<Vec<Listed>, Fault> {
    gathered!(state, civilization::list, why, "list the tools of the agents it made", { filter: filter.clone(), arguments: false }, |one: &Listed, other: &Listed| one.id == other.id && one.owner == other.owner)
}

/// The ones `named`, as the civilization lists them, without their
/// arguments: the ones it has, in no order.
pub async fn listed(state: &Shared, why: For<'_>, named: &[Named]) -> Result<Vec<Listed>, Fault> {
    // A filter that names none names every one.
    if named.is_empty() {
        return Ok(Vec::new());
    }
    filtered(state, why, Filter { tools: named.iter().map(exactly).collect(), ..Filter::default() }).await
}

/// What names the one a record is of.
pub fn named(listed: &Listed) -> Named {
    match &listed.owner {
        key::Owner::Agent(agent) => (listed.id.clone(), Some((agent.template.clone(), agent.index))),
        key::Owner::Template => (listed.id.clone(), None),
    }
}

/// A tool, as a tool states it: `template`, its id; `owner`, the
/// agent whose own it is, absent for a shared one; what its template
/// says; and everything else the civilization has of it.
fn stated(listed: &Listed) -> Value {
    let mut record = serde_json::to_value(listed).unwrap_or_default();
    let mut stated = Map::new();
    stated.insert("template".to_string(), json!(listed.id));
    if let (_, Some((agent, index))) = named(listed) {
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

/// What a template that is not the caller's is answered with: rule 5.
pub fn unmade(template: &str) -> String {
    format!("this agent has no tool template {template}: a tool is given from a template the calling agent made, which `create_tool_template` makes")
}

/// Whether `at` is the calling agent of `whose` itself.
fn itself(whose: Whose<'_>, at: &At) -> bool {
    at.template.trim() == whose.owner.template && at.index == whose.owner.index
}

/// The template `template` is kept as `kind` for `whose`, or no longer:
/// rules 3 and 4.
async fn keep(state: &Shared, whose: Whose<'_>, kind: Kind, template: &str, kept: bool) -> Result<(), String> {
    let mut connection = state.store.pool(&state.client).await?.acquire().await.map_err(failed)?;
    match kept {
        true => made::own(&mut connection, whose, kind, template).await,
        false => made::disown(&mut connection, whose, kind, template).await,
    }
}

/// The shared tools that the agent named `name`, just made, has by its
/// template are `whose`: rule 3. One that cannot be kept now is kept when
/// it is next named: see [`owned`].
pub async fn shared(state: &Shared, whose: Whose<'_>, why: For<'_>, name: &str) {
    for has in filtered(state, why, Filter { agents: vec![name.to_string()], ..Filter::default() }).await.unwrap_or_default() {
        if has.owner == key::Owner::Template {
            let _ = keep(state, whose, Kind::Shared, &has.id, true).await;
        }
    }
}

/// The tool of `template` named with the owner `of`, where it is
/// `whose`: rules 2 to 4. Whether the civilization has it is for the
/// request that is then made of it to say.
pub async fn owned(state: &Shared, whose: Whose<'_>, why: For<'_>, template: &str, of: Option<&At>) -> Result<Reached, String> {
    let pool = state.store.pool(&state.client).await?;
    let owner = match of {
        // Rule 4.
        Some(at) if itself(whose, at) => {
            if !made::owns(pool, whose, Kind::Given, template).await? {
                return Err(format!("this agent was given no tool of the template {template} through this tool: of its own tools it reaches only the ones `add_tool` gave it"));
            }
            Some((whose.owner.template.clone(), whose.owner.index))
        }
        // Rule 2.
        Some(at) => Some((instances::agent::owned(state, whose, at).await?.template, at.index)),
        // Rules 3 and 4.
        None => {
            if !made::owns(pool, whose, Kind::Shared, template).await? && !made::owns(pool, whose, Kind::Given, template).await? {
                let made = made::instances(pool, whose, Kind::Agent, None).await?;
                let has = |agent: &key::Agent| made.iter().any(|made| made.template == agent.template && made.index == Some(agent.index));
                if made.is_empty() || !listed(state, why, &[(template.to_string(), None)]).await?.iter().any(|listed| listed.agents.iter().any(has)) {
                    return Err(format!("no agent this agent made has or had a shared tool of the template {template}, and this agent was given none through this tool"));
                }
                keep(state, whose, Kind::Shared, template, true).await?;
            }
            None
        }
    };
    Ok(Reached::Tool { template: template.to_string(), owner })
}

/// `get_tool`: one tool of `owner`'s, as the civilization has it, with its
/// arguments.
pub async fn get(state: &Shared, owner: &Owner, parameters: One) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let why = For::agent(owner);
    let reached = owned(state, whose, why, parameters.template.trim(), parameters.owner.as_ref()).await?;
    let Reached::Tool { template, owner } = &reached else {
        return Err("that is no tool".to_string());
    };
    match read(state, why, &(template.clone(), owner.clone()), true).await? {
        Some(listed) => Ok(stated(&listed)),
        None => Err(reached.absent()),
    }
}

/// `list_tools`: a page of `owner`'s tools, as `tools`, with
/// `more_before` and `more_after`. Rule 9.
pub async fn list(state: &Shared, owner: &Owner, parameters: List) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let all = had(state, whose, For::agent(owner), parameters.agent.as_ref()).await?;
    let cursor = |one: &Option<One>| one.as_ref().map(|one| place(&(one.template.trim().to_string(), one.owner.as_ref().map(|at| (at.template.trim().to_string(), at.index)))));
    let (after, before) = (cursor(&parameters.after), cursor(&parameters.before));
    let asked = Asked { after: after.as_deref(), before: before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(all, asked, |sorted, cursor| page::by_key(sorted, cursor, |(place, _)| place.as_str()))?;
    Ok(page::answered("tools", page.iter().map(|(_, listed)| stated(listed)).collect(), more_before, more_after))
}

/// The tool of the template `template` that the agent `agent` has: its
/// own, or the shared one, whichever the civilization has.
async fn which(state: &Shared, why: For<'_>, template: &str, agent: &(String, u64)) -> Result<Option<Named>, Fault> {
    Ok(listed(state, why, &[(template.to_string(), Some(agent.clone())), (template.to_string(), None)]).await?.iter().map(named).max())
}

/// Every tool that is `whose`, or that the one agent `of` has, each once,
/// in the order they are listed in, each with its place in it: rules 2 to
/// 4 and 9.
pub async fn had(state: &Shared, whose: Whose<'_>, why: For<'_>, of: Option<&At>) -> Result<Vec<(String, Listed)>, String> {
    let pool = state.store.pool(&state.client).await?;
    let own = (whose.owner.template.clone(), whose.owner.index);
    // The templates kept for the caller, each named as both a tool of it may be.
    let given = made::templates(pool, whose, Kind::Given).await?;
    let given = given.iter().flat_map(|template| [(template.clone(), Some(own.clone())), (template.clone(), None)]);
    let mut found = match of {
        Some(at) if itself(whose, at) => listed(state, why, &given.collect::<Vec<_>>()).await?,
        Some(at) => {
            let kept = instances::agent::owned(state, whose, at).await?;
            let mut found = filtered(state, why, Filter { agents: vec![kept.name], ..Filter::default() }).await?;
            found.extend(filtered(state, why, Filter { owners: vec![reference::Owner::Agent(target::agent(&kept.template, at.index))], ..Filter::default() }).await?);
            found
        }
        None => {
            let owners: Vec<reference::Owner> = made::instances(pool, whose, Kind::Agent, None).await?.iter().filter_map(|made| made.index.map(|index| reference::Owner::Agent(target::agent(&made.template, index)))).collect();
            // A filter that names no owner names every one.
            let mut found = if owners.is_empty() { Vec::new() } else { filtered(state, why, Filter { owners, ..Filter::default() }).await? };
            let shared = made::templates(pool, whose, Kind::Shared).await?.into_iter().map(|template| (template, None));
            found.extend(listed(state, why, &given.chain(shared).collect::<Vec<_>>()).await?);
            found
        }
    };
    let mut placed: Vec<(String, Listed)> = found.drain(..).map(|listed| (place(&named(&listed)), listed)).collect();
    placed.sort_by(|one, other| one.0.cmp(&other.0));
    placed.dedup_by(|one, other| one.0 == other.0);
    Ok(placed)
}

/// The agent a tool is given to or taken from: one of `whose`, or
/// `whose` itself where none is named, and whether it is. Rule 5.
async fn receiver(state: &Shared, whose: Whose<'_>, agent: Option<&At>) -> Result<(Owner, bool), String> {
    match agent {
        Some(at) if !itself(whose, at) => {
            instances::agent::owned(state, whose, at).await.map(|kept| (Owner { template: kept.template, index: at.index }, false)).map_err(|_| format!("the agent {} of the template {} is neither one this agent made nor this agent itself: a tool is given to no other, and taken from no other", at.index, at.template.trim()))
        }
        _ => Ok((whose.owner.clone(), true)),
    }
}

/// `add_tool`: rules 5 and 6. The answer is `added`, true; the
/// `agent`; and `tool`, what names the tool the agent now has.
pub async fn add(state: &Shared, owner: &Owner, parameters: Give) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let why = For::asked(owner, &parameters.justification)?;
    let template = parameters.template.trim();
    let pool = state.store.pool(&state.client).await?;
    // Rule 5.
    if !made::owns(pool, whose, Kind::ToolTemplate, template).await? {
        return Err(unmade(template));
    }
    let (agent, own) = receiver(state, whose, parameters.agent.as_ref()).await?;
    let given = made::owns(pool, whose, Kind::Given, template).await?;
    // Rule 6.
    let theirs = || format!("this agent has a tool of the template {template} already, which it was not given through this tool: it is left as it is, and is not this agent's to act on");
    if own && !given {
        let record = instances::agent::read(state, why, target::agent(&agent.template, agent.index)).await?.ok_or("the civilization has no record of the calling agent")?;
        if record.tools.contains_key(template) {
            return Err(theirs());
        }
        // Rule 4: kept before it is given, so that one given is never one
        // that is not kept.
        keep(state, whose, Kind::Given, template, true).await?;
    }
    let attached: Result<Result<(), String>, Fault> = asked!(state, agents::attach, why, format!("attach the tool template {template} to the agent {agent}"), { agent: target::agent(&agent.template, agent.index), template: template.to_string() }, {
        Answer::Attached => Ok(Ok(())),
        Answer::InTemplate => Ok(if own { Err(theirs()) } else { Ok(()) }),
        Answer::NotFound => Ok(Err("the civilization no longer has that agent".to_string())),
        Answer::TemplateNotFound => Ok(Err("the civilization no longer has that tool template".to_string())),
    });
    let undone = match attached {
        Ok(Ok(())) => None,
        Ok(Err(why)) => Some(why),
        // It may have been given, and stays kept.
        Err(lost @ Fault::Lost(_)) => return Err(format!("whether the tool was given is not known: {lost}")),
        Err(fault) => Some(fault.to_string()),
    };
    if let Some(undone) = undone {
        if own && !given {
            keep(state, whose, Kind::Given, template, false).await?;
        }
        return Err(format!("the tool was not given: {undone}"));
    }
    let mut answer = json!({ "added": true, "agent": { "template": agent.template, "index": agent.index } });
    if let Some((template, of)) = which(state, why, template, &(agent.template.clone(), agent.index)).await? {
        // Rule 3.
        if of.is_none() && !own {
            keep(state, whose, Kind::Shared, &template, true).await?;
        }
        answer["tool"] = Reached::Tool { template, owner: of }.named();
    }
    Ok(answer)
}

/// `remove_tool`: rules 5 and 7. The answer is `removed`, true, and the
/// `agent`. The tool stays the caller's.
pub async fn remove(state: &Shared, owner: &Owner, parameters: Give) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let why = For::asked(owner, &parameters.justification)?;
    let template = parameters.template.trim();
    let pool = state.store.pool(&state.client).await?;
    let (agent, own) = receiver(state, whose, parameters.agent.as_ref()).await?;
    // Rule 5: from the caller itself, only what was given here.
    let mine = made::owns(pool, whose, if own { Kind::Given } else { Kind::ToolTemplate }, template).await?;
    if !mine {
        return Err(match own {
            true => format!("this agent was given no tool of the template {template} through this tool: it takes from itself only what `add_tool` gave it"),
            false => unmade(template),
        });
    }
    match take(state, why, &format!("detach the tool template {template} from the agent {agent}"), &agent, template).await? {
        None => Ok(json!({ "removed": true, "agent": { "template": agent.template, "index": agent.index } })),
        Some(why) => Err(format!("the tool was not taken, and nothing was done: {why}")),
    }
}

/// `delete_tool`: rule 8. The answer is `deleted`, true.
pub async fn delete(state: &Shared, owner: &Owner, parameters: Delete) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let why = For::asked(owner, &parameters.justification)?;
    let reached = owned(state, whose, why, parameters.template.trim(), parameters.owner.as_ref()).await?;
    let Reached::Tool { template, owner: of } = &reached else {
        return Err("that is no tool".to_string());
    };
    let deleted: Result<Result<(), String>, Fault> = asked!(state, civilization::delete, why, format!("delete {}, with its data", reached.called()), { tool: target::tool(template, of.as_ref()) }, {
        Answer::Deleted => Ok(Ok(())),
        Answer::NotFound => Ok(Err(reached.absent())),
        Answer::InUse { agents, named } => Err(Fault::Settled(format!("{} was not deleted: {}. `remove_tool` takes it from an agent", reached.called(), in_use(&agents, &named)))),
    });
    let deleted = deleted?;
    // Gone either way: nothing is kept of whose it was.
    if of.is_none() {
        keep(state, whose, Kind::Shared, template, false).await?;
    }
    if of.is_none() || of.as_ref().is_some_and(|(template, index)| *template == whose.owner.template && *index == whose.owner.index) {
        keep(state, whose, Kind::Given, template, false).await?;
    }
    deleted?;
    Ok(json!({ "deleted": true }))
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
        let own: Give = serde_json::from_value(json!({ "template": "cd", "justification": "why" })).expect("to the caller");
        assert!(own.agent.is_none());
        assert!(serde_json::from_value::<Give>(json!({ "template": "cd", "agent": { "template": "ab", "index": 1 }, "justification": "why" })).is_ok());
        // Not by a number: a tool has none.
        assert!(serde_json::from_value::<Give>(json!({ "tool": { "template": "cd", "index": 0 }, "justification": "why" })).is_err());
        assert!(serde_json::from_value::<Give>(json!({ "agent": { "template": "ab", "index": 1 }, "justification": "why" })).is_err());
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
    fn what_still_has_a_tool_is_said_by_name() {
        let agent = |index| key::Agent { template: "ab".to_string(), index, name: None };
        assert_eq!(in_use(&[agent(2), agent(3)], &Naming::default()), "the agents ab/2, ab/3 had it when asked");
        let named: Naming = serde_json::from_value(json!({ "accounts": [{ "issuer": "i", "subject": "s" }], "agent_templates": ["cd"], "tool_templates": ["ef", "gh"] })).expect("names");
        assert_eq!(in_use(&[], &named), "the account s of i named it an authorizer; the agent template cd named it an authorizer; the tool templates ef, gh named it an authorizer");
    }

    #[test]
    fn a_tool_is_named_exactly_to_a_filter() {
        assert_eq!(serde_json::to_value(exactly(&("cd".to_string(), None))).expect("JSON"), json!({ "template": "cd", "owner": "template" }));
        assert_eq!(serde_json::to_value(exactly(&("cd".to_string(), Some(("ab".to_string(), 2))))).expect("JSON"), json!({ "template": "cd", "owner": { "agent": { "template": "ab", "index": 2 } } }));
    }
}
