//! The agents an agent makes from its templates: each made, read,
//! listed and deleted; and the calling agent and this tool themselves,
//! read.
//!
//! The rules:
//!
//! 1. **An agent is made from a template the calling agent owns**:
//!    see [`templates`](crate::templates). It is the calling agent's
//!    from then, and no other agent reads, lists or deletes it: see
//!    [`made`](crate::made).
//! 2. **An agent is known as the civilization knows it**: by its template's
//!    id and its number among the agents of that template, which its
//!    creation answers. Every one has a name too: the one its maker gave
//!    it, or one made up here.
//! 3. **Making may die between the civilization's answer and this tool's
//!    record of it.** A row is kept from before it is asked for: see
//!    [`made`](crate::made). Where the answer was lost, the agent is
//!    looked for by its name, if that was made up here and so is no
//!    other's. A row left with no number for longer than a making takes is
//!    cleaned up when agents are next listed: the agent is deleted, then
//!    forgotten. Only what this tool itself made is deleted: the
//!    civilization may have refused the name, and the agent of that name
//!    is then another's, and is left.
//! 4. **An agent is not deleted while it is in a run**, nor while
//!    something that stays names a tool of its own as its authorizer:
//!    that is the tool's error. The tools that were its own go with it.
//! 5. **One the civilization no longer has is the agent's no longer**: it is
//!    forgotten when that is found, and not listed.
//! 6. **The calling agent reads itself, and this tool**, as the civilization
//!    has each. It owns itself for nothing else.
//!
//! What an agent has for tools is [`tools`](crate::tools)'.

use std::hash::{BuildHasher as _, Hasher as _};

use diverge_sdk::civilization::create::Inner;
use diverge_sdk::civilization::endpoints::agents;
use diverge_sdk::civilization::endpoints::agents::list::server::response::Agent as Record;
use diverge_sdk::civilization::key::exact;
use diverge_sdk::civilization::reference;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::civilization::{asked, gathered};
use crate::fault::Fault;
use crate::made::{self, Kind, Made};
use crate::owned::Whose;
use crate::page::{self, Asked};
use crate::register;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::why::For;
use crate::{target, tools};

/// `create_agent_instance`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Create {
    /// The template it is made from, by its id: one the calling agent
    /// made.
    pub template: String,
    /// The name it has on the civilization, which no other has: 1 to 64 of
    /// letters, digits, `-`, `_` and `.`. Absent, one is made up.
    #[serde(default)]
    pub name: Option<String>,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// One instance, as a caller names it: rule 2.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct At {
    /// Its template, by id.
    pub template: String,
    /// Its number among the agents of that template.
    pub index: u64,
}

/// `delete_agent_instance`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Delete {
    /// Its template, by id.
    pub template: String,
    /// Its number among the agents of that template.
    pub index: u64,
    /// Why, for whoever authorizes it.
    pub justification: String,
}

/// The parameters of a tool that lists instances.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only the ones of this template.
    #[serde(default)]
    pub template: Option<String>,
    /// List only the ones after this one: its `template` and its
    /// `index`. The last of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<At>,
    /// List only the ones before this one. Alone, it asks for the page
    /// that ends just before it.
    #[serde(default)]
    pub before: Option<At>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// The parameters of a tool that takes none.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Nothing {}

/// What is wrong with `name` as it is written, if anything: rule 2.
fn refused(name: &str) -> Option<String> {
    let fit = !name.is_empty() && name.len() <= 64 && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
    (!fit).then(|| format!("`name` is 1 to 64 of letters, digits, `-`, `_` and `.`, and {name:?} is not"))
}

/// A name no other agent has: rule 2.
fn made_up() -> String {
    let chance = std::collections::hash_map::RandomState::new().build_hasher().finish() as u32;
    format!("dev-agent-{chance:08x}")
}

/// Where an instance stands in the order instances are listed in: by
/// template, and by number in each.
fn place(template: &str, index: u64) -> String {
    format!("{template}\n{index:020}")
}

/// The page of `made` that is asked for, in the list's order, and
/// whether there is more before it and after it.
fn paged(made: Vec<Made>, parameters: &List) -> Result<(Vec<Made>, bool, bool), String> {
    let placed: Vec<(String, Made)> = made.into_iter().filter_map(|made| made.index.map(|index| (place(&made.template, index), made))).collect();
    let cursor = |at: &Option<At>| at.as_ref().map(|at| place(at.template.trim(), at.index));
    let (after, before) = (cursor(&parameters.after), cursor(&parameters.before));
    let asked = Asked { after: after.as_deref(), before: before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(placed, asked, |sorted, cursor| page::by_key(sorted, cursor, |(place, _)| place.as_str()))?;
    Ok((page.into_iter().map(|(_, made)| made).collect(), more_before, more_after))
}

/// A record the civilization answered, as JSON.
fn stated(record: &impl serde::Serialize) -> Value {
    serde_json::to_value(record).unwrap_or_default()
}

/// What an instance that is not the caller's is answered with.
fn unowned(kind: Kind, at: &At) -> String {
    format!("this agent has no {} {} of the template {}: it lists the ones it made, and reaches no other", kind.called(), at.index, at.template.trim())
}

/// The requests about agents, and what is kept of them.
pub mod agent {
    use super::*;

    /// The one `reference` names, as the civilization has it.
    pub async fn read(state: &Shared, why: For<'_>, reference: reference::Agent) -> Result<Option<Record>, Fault> {
        let named = match &reference {
            reference::Agent::TemplateIndex { template, index } => format!("{template}/{index}"),
            reference::Agent::Name { name } => format!("named {name}"),
        };
        asked!(state, agents::get, why, format!("read the agent {named}"), { agent: reference.clone() }, {
            Answer::Found(agent) => Ok(Some(agent)),
            Answer::NotFound => Ok(None),
        })
    }

    /// The ones `made`, as the civilization lists them: the ones it has,
    /// in no order.
    pub async fn listed(state: &Shared, why: For<'_>, made: &[Made]) -> Result<Vec<Record>, Fault> {
        use agents::list::client::request::Filter;
        let named: Vec<exact::Agent> = made.iter().filter_map(|made| made.index.map(|index| exact::Agent { template: made.template.clone(), index })).collect();
        if named.is_empty() {
            return Ok(Vec::new());
        }
        gathered!(state, agents::list, why, "list the agents it made", { filter: Filter { agents: named.clone(), ..Filter::default() } }, |one: &Record, other: &Record| one.template == other.template && one.index == other.index)
    }

    /// Have the civilization delete the one `reference` names, called
    /// `called`: rule 4. `None` where it is gone, or why it is not.
    async fn remove(state: &Shared, why: For<'_>, called: &str, reference: reference::Agent) -> Result<Option<String>, Fault> {
        asked!(state, agents::delete, why, format!("delete {called}"), { agent: reference.clone() }, {
            Answer::Deleted | Answer::NotFound => Ok(None),
            Answer::Active => Ok(Some("it is in a run, or a tool of its own is working, and an agent is deleted only while it is idle".to_string())),
            Answer::InUse(named) => Ok(Some(format!("a tool of its own is an authorizer still: {}", tools::in_use(&[], &named)))),
        })
    }

    /// Rule 3: what is left of a making that died is cleaned up. Nothing
    /// here fails a list: what cannot be cleaned now is cleaned at the
    /// next.
    async fn sweep(state: &Shared) {
        let (Ok(namespace), Ok(owner)) = (register::namespace(), register::agent()) else { return };
        let Ok(pool) = state.store.pool(&state.client).await else { return };
        let why = For::agent(&owner);
        for left in made::abandoned(pool, Whose { namespace, owner: &owner }, Kind::Agent).await.unwrap_or_default() {
            let named = || reference::Agent::Name { name: left.name.clone() };
            match read(state, why, named()).await {
                // What this tool made, and never took up.
                Ok(Some(record)) if record.template == left.template && register::is_this_tool(&record.creator) => {
                    let called = format!("the agent named {}, whose making was not finished", left.name);
                    if !matches!(remove(state, why, &called, named()).await, Ok(None)) {
                        continue;
                    }
                }
                // Another's, of the same name: it is left.
                Ok(_) => {}
                Err(_) => continue,
            }
            let _ = made::forget(pool, Kind::Agent, &left.name).await;
        }
    }

    /// The agent at `at`, where it is `whose`: rule 1.
    pub async fn owned(state: &Shared, whose: Whose<'_>, at: &At) -> Result<Made, String> {
        made::instance(state.store.pool(&state.client).await?, whose, Kind::Agent, at.template.trim(), at.index).await?.ok_or_else(|| unowned(Kind::Agent, at))
    }

    /// `get_agent_instance`: one agent of `owner`'s, as the civilization
    /// has it. Rules 1 and 5.
    pub async fn get(state: &Shared, owner: &Owner, at: At) -> Result<Value, String> {
        let whose = Whose { namespace: register::namespace()?, owner };
        let kept = owned(state, whose, &at).await?;
        match read(state, For::agent(owner), target::agent(&kept.template, at.index)).await? {
            Some(record) => Ok(stated(&record)),
            None => {
                made::forget(state.store.pool(&state.client).await?, Kind::Agent, &kept.name).await?;
                Err(format!("the civilization no longer has the agent {} of the template {}: it is this agent's no longer", at.index, kept.template))
            }
        }
    }

    /// `list_agent_instances`: a page of `owner`'s agents, by template and
    /// by number in each, as `agents`, with `more_before` and
    /// `more_after`. Rules 1, 3 and 5.
    pub async fn list(state: &Shared, owner: &Owner, parameters: List) -> Result<Value, String> {
        let whose = Whose { namespace: register::namespace()?, owner };
        sweep(state).await;
        let pool = state.store.pool(&state.client).await?;
        let all = made::instances(pool, whose, Kind::Agent, parameters.template.as_deref().map(str::trim)).await?;
        let (page, more_before, more_after) = paged(all, &parameters)?;
        let mut found = listed(state, For::agent(owner), &page).await?;
        let mut stating = Vec::with_capacity(page.len());
        for kept in &page {
            match found.iter().position(|record| record.template == kept.template && Some(record.index) == kept.index) {
                Some(at) => stating.push(stated(&found.swap_remove(at))),
                // Rule 5.
                None => made::forget(pool, Kind::Agent, &kept.name).await?,
            }
        }
        Ok(page::answered("agents", stating, more_before, more_after))
    }

    /// `delete_agent_instance`: rules 1 and 4. The answer is `deleted`,
    /// true.
    pub async fn delete(state: &Shared, owner: &Owner, parameters: Delete) -> Result<Value, String> {
        let whose = Whose { namespace: register::namespace()?, owner };
        let why = For::asked(owner, &parameters.justification)?;
        let kept = owned(state, whose, &At { template: parameters.template, index: parameters.index }).await?;
        let called = format!("the agent {}/{}", kept.template, parameters.index);
        match remove(state, why, &called, target::agent(&kept.template, parameters.index)).await? {
            None => {
                made::forget(state.store.pool(&state.client).await?, Kind::Agent, &kept.name).await?;
                Ok(json!({ "deleted": true }))
            }
            Some(why) => Err(format!("{called} was not deleted, and nothing was done: {why}")),
        }
    }
}

/// `create_agent_instance`: an agent made from a template of
/// `owner`'s. Rules 1 to 3. The answer is `template`, `index` and
/// `name`.
pub async fn create(state: &Shared, owner: &Owner, parameters: Create) -> Result<Value, String> {
    let why = For::asked(owner, &parameters.justification)?;
    let whose = Whose { namespace: register::namespace()?, owner };
    let template = parameters.template.trim().to_string();
    if let Some(why) = parameters.name.as_deref().and_then(refused) {
        return Err(why);
    }
    let pool = state.store.pool(&state.client).await?;
    // Rule 1.
    if !made::owns(pool, whose, Kind::AgentTemplate, &template).await? {
        return Err(format!("this agent has no agent template {template}: an agent is made from a template the calling agent made"));
    }
    let name = parameters.name.clone().unwrap_or_else(made_up);
    // Rule 3.
    if !made::begin(pool, whose, Kind::Agent, &template, &name).await? {
        return Err(format!("this tool made an agent named {name} already: a name is no other's"));
    }
    let made: Result<Option<u64>, Fault> = asked!(state, agents::create, why, format!("make an agent named {name} of the agent template {template}"), { inner: Inner { template: template.clone() }, name: Some(name.clone()) }, {
        Answer::Created(created) => Ok(Some(created.index)),
        Answer::InUse => Ok(None),
    });
    let index = match made {
        Ok(Some(index)) => index,
        // Rule 3: the answer was lost, and only a name made up here says which agent it is.
        Err(Fault::Lost(lost)) => match parameters.name {
            None => match agent::read(state, why, reference::Agent::Name { name: name.clone() }).await? {
                Some(record) if register::is_this_tool(&record.creator) => record.index,
                _ => return Err(format!("the agent was not made: {lost}")),
            },
            Some(_) => return Err(format!("whether the agent {name} was made is not known: {lost}. If it was, it is deleted when agents are next listed, ten minutes from now or later")),
        },
        // Nothing was made: nothing is kept.
        unmade => {
            made::forget(pool, Kind::Agent, &name).await?;
            return Err(match unmade {
                Err(fault) => format!("the agent was not made: {fault}"),
                _ => format!("the agent was not made: the civilization has an agent named {name} already, and a name is no other's"),
            });
        }
    };
    made::place(pool, Kind::Agent, &name, index).await?;
    // The shared tools it has by its template are the caller's from here.
    tools::shared(state, whose, why, &name).await;
    Ok(json!({ "template": template, "index": index, "name": name }))
}

/// `get_agent_instance_self`: the calling agent, as the civilization has it.
/// Rule 6.
pub async fn itself(state: &Shared, owner: &Owner) -> Result<Value, String> {
    match agent::read(state, For::agent(owner), target::agent(&owner.template, owner.index)).await? {
        Some(record) => Ok(stated(&record)),
        None => Err("the civilization has no record of the calling agent".to_string()),
    }
}

/// `get_tool_developer`: this tool, as the civilization has it. Rule 6.
pub async fn developer(state: &Shared, owner: &Owner) -> Result<Value, String> {
    let named = (register::registered()?.template.clone(), Some((owner.template.clone(), owner.index)));
    match tools::read(state, For::agent(owner), &named, false).await? {
        Some(record) => Ok(stated(&record)),
        None => Err("the civilization has no record of this tool".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameters_are_read() {
        let create: Create = serde_json::from_value(json!({ "template": "ab", "justification": "why" })).expect("a creation");
        assert!(create.name.is_none());
        assert!(serde_json::from_value::<Create>(json!({ "template": "ab", "name": "main", "justification": "why" })).is_ok());
        assert!(serde_json::from_value::<Create>(json!({ "name": "main", "justification": "why" })).is_err());
        assert!(serde_json::from_value::<Create>(json!({ "template": "ab", "arguments": {}, "justification": "why" })).is_err());
        // No provider is chosen, and why it is made is always said.
        assert!(serde_json::from_value::<Create>(json!({ "template": "ab", "provider": null, "justification": "why" })).is_err());
        assert!(serde_json::from_value::<Create>(json!({ "template": "ab" })).is_err());
        assert!(serde_json::from_value::<At>(json!({ "template": "ab", "index": 0 })).is_ok());
        assert!(serde_json::from_value::<At>(json!({ "template": "ab" })).is_err());
        assert!(serde_json::from_value::<Nothing>(json!({})).is_ok());
        assert!(serde_json::from_value::<Nothing>(json!({ "x": 1 })).is_err());
    }

    #[test]
    fn a_name_is_no_others() {
        assert_eq!(refused("my-agent_1.0"), None);
        for name in ["", "has space", "a/b", &"x".repeat(65)] {
            assert!(refused(name).is_some(), "{name:?}");
        }
        // One made up is one a caller could have given, and no two are the same.
        let one = made_up();
        assert!(refused(&one).is_none() && one.starts_with("dev-agent-"));
        assert_ne!(made_up(), made_up());
    }

    fn made(template: &str, index: u64) -> Made {
        Made { seq: 0, template: template.to_string(), index: Some(index), name: format!("{template}-{index}"), created: 0 }
    }

    #[test]
    fn instances_are_listed_by_template_and_by_number_in_each() {
        // Numbers are in the order of numbers, and not of their digits.
        assert!(place("a", 9) < place("a", 10) && place("a", 10) < place("b", 0));
        let all = || vec![made("a", 2), made("a", 10), made("b", 0), made("b", 1)];
        let at = |template: &str, index: u64| Some(At { template: template.to_string(), index });
        let named = |page: (Vec<Made>, bool, bool)| (page.0.iter().map(|made| made.name.clone()).collect::<Vec<_>>(), page.1, page.2);
        assert_eq!(named(paged(all(), &List::default()).expect("a page")), (vec!["a-2".to_string(), "a-10".to_string(), "b-0".to_string(), "b-1".to_string()], false, false));
        assert_eq!(named(paged(all(), &List { count: Some(2), ..List::default() }).expect("a page")), (vec!["a-2".to_string(), "a-10".to_string()], false, true));
        assert_eq!(named(paged(all(), &List { after: at("a", 10), ..List::default() }).expect("a page")), (vec!["b-0".to_string(), "b-1".to_string()], true, false));
        assert_eq!(named(paged(all(), &List { before: at("b", 0), count: Some(1), ..List::default() }).expect("a page")), (vec!["a-10".to_string()], true, true));
        assert!(paged(all(), &List { count: Some(0), ..List::default() }).is_err());
        // One not made yet has no place in the list.
        let unmade = Made { index: None, ..made("a", 0) };
        assert!(paged(vec![unmade], &List::default()).expect("a page").0.is_empty());
    }
}
