//! The agents and the standalone tools an agent makes from its
//! templates: each made, read, listed and deleted; a standalone tool
//! attached to an agent and detached; and the calling agent and this
//! tool themselves, read.
//!
//! The rules:
//!
//! 1. **An instance is made from a template the calling agent owns**:
//!    see [`templates`](crate::templates). It is the calling agent's
//!    from then, and no other agent reads, lists or deletes it: see
//!    [`made`](crate::made).
//! 2. **An instance is known as the daemon knows it**: by its
//!    template's id and its number among the things of that template.
//!    The daemon answers a creation with neither, so each is made under
//!    a name, tagged with this tool's own tag, and then asked for by
//!    that name. So every instance has a name: the one its maker gave
//!    it, or one made up here.
//! 3. **Making is several requests, and may die between any two.** A
//!    row is kept from before the first: see [`made`](crate::made).
//!    One left with no number for longer than a making takes is cleaned
//!    up when instances are next listed: tagged, since it may have been
//!    made and not yet tagged, then deleted, then forgotten. Only what
//!    this tool itself made is deleted: a making may have died before
//!    the daemon refused its name, and the thing of that name is then
//!    another's, and is left.
//! 4. **An agent is not deleted while it is in a run**, nor a
//!    standalone tool while a container is working for it: the daemon
//!    refuses, and that is the tool's error. A standalone tool is
//!    detached from every agent it is attached to first, since the
//!    daemon deletes none that is attached.
//! 5. **A standalone tool is attached only to an agent the calling
//!    agent made, or to the calling agent itself**, and detached from
//!    no other either.
//! 6. **One the daemon no longer has is the agent's no longer**: it is
//!    forgotten when that is found, and not listed.
//! 7. **The calling agent reads itself, and this tool**, as the daemon
//!    has each. It owns itself for nothing else.

use std::hash::{BuildHasher as _, Hasher as _};

use diverge_sdk::daemon::create::Inner;
use diverge_sdk::daemon::endpoints::{agents, dependency_tools, standalone_tools as tools};
use diverge_sdk::daemon::reference;
use diverge_sdk::shared::containers::request::Which;
use diverge_sdk::shared::permission;
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::made::{self, Kind, Made};
use crate::owned::Whose;
use crate::page::{self, Asked};
use crate::providers::Provider;
use crate::register;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::sync;

/// The parameters of a tool that makes an instance.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Create {
    /// The template it is made from, by its id: one the calling agent
    /// made.
    pub template: String,
    /// The name it has on the daemon, which no other has: 1 to 64 of
    /// letters, digits, `-`, `_` and `.`. Absent, one is made up.
    #[serde(default)]
    pub name: Option<String>,
    /// The provider it runs on, by its identity, where its template
    /// names none. Absent, wherever the daemon chooses.
    #[serde(default)]
    pub provider: Option<Provider>,
}

/// One instance, as a caller names it: rule 2.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct At {
    /// Its template, by id.
    pub template: String,
    /// Its number among the things of that template.
    pub index: u64,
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

/// The parameters of `attach_standalone_tool_instance` and of
/// `detach_standalone_tool_instance`.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Attach {
    /// The standalone tool: one the calling agent made.
    pub tool: At,
    /// The agent: one the calling agent made. Absent, the calling
    /// agent itself.
    #[serde(default)]
    pub agent: Option<At>,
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

/// A name no other instance has: rule 2.
fn made_up(kind: Kind) -> String {
    let chance = std::collections::hash_map::RandomState::new().build_hasher().finish() as u32;
    format!("dev-{}-{chance:08x}", if kind == Kind::Agent { "agent" } else { "tool" })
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

/// A record the daemon answered, as JSON.
fn stated(record: &impl serde::Serialize) -> Value {
    serde_json::to_value(record).unwrap_or_default()
}

/// What an instance that is not the caller's is answered with.
fn unowned(kind: Kind, at: &At) -> String {
    format!("this agent has no {} {} of the template {}: it lists the ones it made, and reaches no other", kind.called(), at.index, at.template.trim())
}

/// How the daemon's deletion of an instance ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deleted {
    /// It is gone, or was gone already.
    Gone,
    /// It is working, or attached, and was not deleted.
    Held,
}

/// The requests the daemon has for one kind of instance, each read to
/// its answer: `$family` is the SDK's module of them, `$reference` how
/// a request names one, `$member` the request's member that names it,
/// `$record` the record the daemon answers, and `$held` the answer to
/// a deletion that was refused for what the instance is doing.
macro_rules! family {
    ($name:ident, $family:ident, $kind:expr, $reference:ident, $member:ident, $record:ty, $keys:ident, $key:ty, $held:ident) => {
        pub mod $name {
            use super::*;

            pub const KIND: Kind = $kind;

            /// How a list names one.
            type Key = $key;

            fn named(name: &str) -> reference::$reference {
                reference::$reference::Name { name: name.to_string() }
            }

            pub fn at(template: &str, index: u64) -> reference::$reference {
                reference::$reference::TemplateIndex { template: template.to_string(), index }
            }

            /// Tag the one made under `name`: rule 2. `false` where the
            /// daemon has none of that name.
            pub async fn tag(state: &Shared, name: &str) -> Result<bool, String> {
                use $family::tag::client::execute::execute;
                use $family::tag::client::request::Frame as Request;
                use $family::tag::server::response::Frame as Answer;
                let what = KIND.called();
                let request = &Request { $member: named(name), tags: vec![register::tag()?], relay: None };
                match state.daemon.open(&state.client, what, |handle| async move { execute(&handle, request).await }).await? {
                    Answer::Tagged => Ok(true),
                    Answer::NotFound => Ok(false),
                    Answer::Forbidden => Err(format!("the daemon does not let this tool tag the {what} it made")),
                    Answer::Error(error) => Err(format!("the {what} could not be tagged: {}", error.0)),
                }
            }

            /// The one `reference` names, as the daemon has it.
            pub async fn read(state: &Shared, reference: reference::$reference) -> Result<Option<$record>, String> {
                use $family::get::client::execute::execute;
                use $family::get::client::request::Frame as Request;
                use $family::get::server::response::Frame as Answer;
                let what = KIND.called();
                let request = &Request { $member: reference, relay: None };
                match state.daemon.open(&state.client, what, |handle| async move { execute(&handle, request).await }).await? {
                    Answer::Found(record) => Ok(Some(record)),
                    Answer::NotFound => Ok(None),
                    Answer::Forbidden => Err(format!("the daemon does not let this tool read that {what}")),
                    Answer::Error(error) => Err(format!("the {what} could not be read: {}", error.0)),
                }
            }

            /// The ones `made`, as the daemon lists them: the ones it
            /// has, in no order.
            pub async fn listed(state: &Shared, made: &[Made]) -> Result<Vec<$record>, String> {
                use $family::list::client::execute::execute;
                use $family::list::client::request::{Filter, Frame as Request};
                use $family::list::server::response::Frame as Answer;
                if made.is_empty() {
                    return Ok(Vec::new());
                }
                let what = KIND.called();
                let keys = made.iter().filter_map(|made| made.index.map(|index| Key { template: made.template.clone(), index })).collect();
                let request = &Request { filter: Filter { $keys: keys, ..Filter::default() }, count: None, relay: None };
                let (mut answers, cancel) = state.daemon.open(&state.client, what, |handle| async move { execute(&handle, request).await }).await?;
                let mut found: Vec<$record> = Vec::new();
                let same = |one: &$record, other: &$record| one.template == other.template && one.index == other.index;
                let outcome = loop {
                    match answers.next().await {
                        Some(Ok(Answer::Added(record) | Answer::Changed(record))) => {
                            found.retain(|known| !same(known, &record));
                            found.push(record);
                        }
                        Some(Ok(Answer::Removed(record))) => found.retain(|known| !same(known, &record)),
                        Some(Ok(Answer::Listed)) => break Ok(found),
                        Some(Ok(Answer::Forbidden)) => break Err(format!("the daemon does not let this tool list its {what}s")),
                        Some(Ok(Answer::Error(error))) => break Err(error.0.to_string()),
                        Some(Err(error)) => break Err(error.to_string()),
                        None => break Err("the daemon ended the list before it was whole".to_string()),
                    }
                };
                let _ = cancel.cancel().await;
                outcome
            }

            /// Have the daemon delete the one `reference` names.
            pub async fn remove(state: &Shared, reference: reference::$reference) -> Result<Deleted, String> {
                use $family::delete::client::execute::execute;
                use $family::delete::client::request::Frame as Request;
                use $family::delete::server::response::Frame as Answer;
                let what = KIND.called();
                let request = &Request { $member: reference, relay: None };
                match state.daemon.open(&state.client, what, |handle| async move { execute(&handle, request).await }).await? {
                    Answer::Deleted | Answer::NotFound => Ok(Deleted::Gone),
                    Answer::$held => Ok(Deleted::Held),
                    Answer::Forbidden => Err(format!("the daemon does not let this tool delete that {what}")),
                    Answer::Error(error) => Err(format!("the {what} could not be deleted: {}", error.0)),
                }
            }

            /// Rule 3: what is left of a making that died is cleaned
            /// up. Nothing here fails a list: what cannot be cleaned
            /// now is cleaned at the next.
            pub async fn sweep(state: &Shared) {
                let Ok(namespace) = register::namespace() else { return };
                let Ok(pool) = state.store.pool(&state.client).await else { return };
                for left in made::abandoned(pool, namespace, KIND).await.unwrap_or_default() {
                    let Ok(tagged) = tag(state, &left.name).await else { continue };
                    if tagged {
                        match read(state, named(&left.name)).await {
                            // What this tool made, and never took up.
                            Ok(Some(record)) if register::is_this_tool(&record.creator) => {
                                if remove(state, named(&left.name)).await != Ok(Deleted::Gone) {
                                    continue;
                                }
                            }
                            // Another's, of the same name: it is left.
                            Ok(_) => {}
                            Err(_) => continue,
                        }
                    }
                    let _ = made::forget(pool, KIND, &left.name).await;
                }
            }

            /// The instance at `at`, where it is `whose`: rule 1.
            pub async fn owned(state: &Shared, whose: Whose<'_>, at: &At) -> Result<Made, String> {
                made::instance(state.store.pool(&state.client).await?, whose, KIND, at.template.trim(), at.index).await?.ok_or_else(|| unowned(KIND, at))
            }

            /// One instance of `owner`'s, as the daemon has it: rules 1
            /// and 6.
            pub async fn get(state: &Shared, owner: &Owner, at: At) -> Result<Value, String> {
                let whose = Whose { namespace: register::namespace()?, owner };
                let kept = owned(state, whose, &at).await?;
                match read(state, self::at(&kept.template, at.index)).await? {
                    Some(record) => Ok(stated(&record)),
                    None => {
                        made::forget(state.store.pool(&state.client).await?, KIND, &kept.name).await?;
                        Err(format!("the daemon no longer has the {} {} of the template {}: it is this agent's no longer", KIND.called(), at.index, kept.template))
                    }
                }
            }

            /// A page of `owner`'s instances, by template and by number
            /// in each, with `more_before` and `more_after`: rules 1,
            /// 3 and 6.
            pub async fn list(state: &Shared, owner: &Owner, parameters: List, under: &str) -> Result<Value, String> {
                let whose = Whose { namespace: register::namespace()?, owner };
                sweep(state).await;
                let pool = state.store.pool(&state.client).await?;
                let all = made::instances(pool, whose, KIND, parameters.template.as_deref().map(str::trim)).await?;
                let (page, more_before, more_after) = paged(all, &parameters)?;
                let mut found = listed(state, &page).await?;
                let mut stating = Vec::with_capacity(page.len());
                for kept in &page {
                    match found.iter().position(|record| record.template == kept.template && Some(record.index) == kept.index) {
                        Some(at) => stating.push(stated(&found.swap_remove(at))),
                        // Rule 6.
                        None => made::forget(pool, KIND, &kept.name).await?,
                    }
                }
                Ok(page::answered(under, stating, more_before, more_after))
            }
        }
    };
}

family!(agent, agents, Kind::Agent, Agent, agent, agents::list::server::response::Agent, agents, permission::agents::Key, Active);
family!(tool, tools, Kind::Tool, Tool, tool, tools::list::server::response::Tool, tools, permission::standalone_tools::Key, Attached);

/// What a making begins with: the template is the caller's, and a row
/// is kept under the name it is made by. Rules 1 and 3.
async fn begun(state: &Shared, whose: Whose<'_>, kind: Kind, parameters: &Create) -> Result<(String, String), String> {
    let (template_kind, template) = (if kind == Kind::Agent { Kind::AgentTemplate } else { Kind::ToolTemplate }, parameters.template.trim().to_string());
    if let Some(why) = parameters.name.as_deref().and_then(refused).or_else(|| parameters.provider.as_ref().and_then(crate::push::unnamed)) {
        return Err(why);
    }
    let pool = state.store.pool(&state.client).await?;
    // Rule 1.
    if !made::owns(pool, whose, template_kind, &template).await? {
        return Err(format!("this agent has no {} {template}: {} is made from a template the calling agent made", template_kind.called(), if kind == Kind::Agent { "an agent" } else { "a standalone tool" }));
    }
    let name = parameters.name.clone().unwrap_or_else(|| made_up(kind));
    // Rule 3.
    if !made::begin(pool, whose, kind, &template, &name).await? {
        return Err(format!("this tool made {} named {name} already: a name is no other's", if kind == Kind::Agent { "an agent" } else { "a standalone tool" }));
    }
    Ok((template, name))
}

/// What a making asks the daemon to make.
fn inner(template: &str, provider: Option<&Provider>) -> Inner {
    Inner { template: template.to_string(), provider: provider.map(sync::identity), volume_mounts: Vec::new(), fuse_file_mounts: Vec::new(), fuse_directory_mounts: Vec::new() }
}

/// `create_agent_instance`: an agent made from a template of
/// `owner`'s. Rules 1 to 3. The answer is `template`, `index` and
/// `name`.
pub async fn create_agent(state: &Shared, owner: &Owner, parameters: Create) -> Result<Value, String> {
    use agents::create::client::execute::execute;
    use agents::create::client::request::Frame as Request;
    use agents::create::server::response::Frame as Answer;
    let whose = Whose { namespace: register::namespace()?, owner };
    let (template, name) = begun(state, whose, Kind::Agent, &parameters).await?;
    let pool = state.store.pool(&state.client).await?;
    let request = &Request { inner: inner(&template, parameters.provider.as_ref()), name: Some(name.clone()), relay: None };
    let unmade = match state.daemon.open(&state.client, "the agent", |handle| async move { execute(&handle, request).await }).await {
        Ok(Answer::Created) => None,
        Ok(Answer::InUse) => Some(format!("the daemon has an agent named {name} already: a name is no other's")),
        Ok(Answer::Forbidden) => Some("the daemon does not let this tool make an agent".to_string()),
        Ok(Answer::Error(error)) => Some(error.0.to_string()),
        Err(why) => Some(why),
    };
    // Nothing was made: nothing is kept.
    if let Some(why) = unmade {
        made::forget(pool, Kind::Agent, &name).await?;
        return Err(format!("the agent was not made: {why}"));
    }
    let index = numbered(state, Kind::Agent, &name).await?;
    Ok(json!({ "template": template, "index": index, "name": name }))
}

/// `create_standalone_tool_instance`: a standalone tool made from a
/// template of `owner`'s. Rules 1 to 3. The answer is `template`,
/// `index` and `name`.
pub async fn create_tool(state: &Shared, owner: &Owner, parameters: Create) -> Result<Value, String> {
    use tools::create::client::execute::execute;
    use tools::create::client::request::Frame as Request;
    use tools::create::server::response::Frame as Answer;
    let whose = Whose { namespace: register::namespace()?, owner };
    let (template, name) = begun(state, whose, Kind::Tool, &parameters).await?;
    let pool = state.store.pool(&state.client).await?;
    let request = &Request { inner: inner(&template, parameters.provider.as_ref()), expose: Vec::new(), name: Some(name.clone()), relay: None };
    let unmade = match state.daemon.open(&state.client, "the standalone tool", |handle| async move { execute(&handle, request).await }).await {
        Ok(Answer::Created) => None,
        Ok(Answer::InUse) => Some(format!("the daemon has a tool named {name} already: a name is no other's")),
        Ok(Answer::Forbidden) => Some("the daemon does not let this tool make a standalone tool".to_string()),
        Ok(Answer::Error(error)) => Some(error.0.to_string()),
        Err(why) => Some(why),
    };
    if let Some(why) = unmade {
        made::forget(pool, Kind::Tool, &name).await?;
        return Err(format!("the standalone tool was not made: {why}"));
    }
    let index = numbered(state, Kind::Tool, &name).await?;
    Ok(json!({ "template": template, "index": index, "name": name }))
}

/// The instance of `kind` just made under `name`, tagged, and its
/// number read back and kept: rule 2. One that cannot be tagged or
/// read now keeps its row, and is cleaned up as rule 3 says.
async fn numbered(state: &Shared, kind: Kind, name: &str) -> Result<u64, String> {
    let what = kind.called();
    let left = |why: String| format!("the {what} {name} was made, and could not be taken up: {why}. What was made of it is deleted when {what}s are next listed");
    let index = match kind {
        Kind::Agent => {
            if !agent::tag(state, name).await.map_err(left)? {
                return Err(left("the daemon has none of that name".to_string()));
            }
            agent::read(state, reference::Agent::Name { name: name.to_string() }).await.map_err(left)?.map(|record| record.index)
        }
        _ => {
            if !tool::tag(state, name).await.map_err(left)? {
                return Err(left("the daemon has none of that name".to_string()));
            }
            tool::read(state, reference::Tool::Name { name: name.to_string() }).await.map_err(left)?.map(|record| record.index)
        }
    };
    let index = index.ok_or_else(|| left("the daemon has none of that name".to_string()))?;
    made::place(state.store.pool(&state.client).await?, kind, name, index).await?;
    Ok(index)
}

/// `get_agent_instance`.
pub async fn get_agent(state: &Shared, owner: &Owner, at: At) -> Result<Value, String> {
    agent::get(state, owner, at).await
}

/// `get_standalone_tool_instance`.
pub async fn get_tool(state: &Shared, owner: &Owner, at: At) -> Result<Value, String> {
    tool::get(state, owner, at).await
}

/// `list_agent_instances`: a page of `owner`'s agents, as `agents`.
pub async fn list_agents(state: &Shared, owner: &Owner, parameters: List) -> Result<Value, String> {
    agent::list(state, owner, parameters, "agents").await
}

/// `list_standalone_tool_instances`: a page of `owner`'s standalone
/// tools, as `tools`.
pub async fn list_tools(state: &Shared, owner: &Owner, parameters: List) -> Result<Value, String> {
    tool::list(state, owner, parameters, "tools").await
}

/// `delete_agent_instance`: rules 1 and 4. The answer is `deleted`,
/// true.
pub async fn delete_agent(state: &Shared, owner: &Owner, at: At) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let kept = agent::owned(state, whose, &at).await?;
    match agent::remove(state, agent::at(&kept.template, at.index)).await? {
        Deleted::Gone => {
            made::forget(state.store.pool(&state.client).await?, Kind::Agent, &kept.name).await?;
            Ok(json!({ "deleted": true }))
        }
        Deleted::Held => Err(format!("the agent {} of the template {} is in a run, or a tool of its own is working, and an agent is deleted only while it is idle: nothing was done", at.index, kept.template)),
    }
}

/// The agent an attachment is to or from: one of `owner`'s, or `owner`
/// itself where none is named. Rule 5.
async fn attached_to(state: &Shared, owner: &Owner, agent: Option<&At>) -> Result<(String, u64), String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    match agent {
        None => Ok((owner.template.clone(), owner.index)),
        Some(at) if at.template.trim() == owner.template && at.index == owner.index => Ok((owner.template.clone(), owner.index)),
        Some(at) => agent::owned(state, whose, at).await.map(|kept| (kept.template, at.index)).map_err(|_| format!("the agent {} of the template {} is neither one this agent made nor this agent itself: a tool is attached to no other, and detached from no other", at.index, at.template.trim())),
    }
}

/// Detach the standalone tool `tool` from the agent `index` of
/// `template`. One that was not attached is detached.
async fn detached(state: &Shared, tool: reference::Tool, template: &str, index: u64) -> Result<(), String> {
    use tools::detach_agent_instance::client::execute::execute;
    use tools::detach_agent_instance::client::request::Frame as Request;
    use tools::detach_agent_instance::server::response::Frame as Answer;
    let request = &Request { tool, agent: agent::at(template, index), relay: None };
    match state.daemon.open(&state.client, "the standalone tool", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Detached | Answer::NoTool | Answer::NoAgent => Ok(()),
        Answer::Forbidden => Err(format!("the daemon does not let this tool detach it from the agent {index} of the template {template}")),
        Answer::Error(error) => Err(error.0.to_string()),
    }
}

/// `attach_standalone_tool_instance`: rules 1 and 5. The answer is
/// `attached`, true.
pub async fn attach(state: &Shared, owner: &Owner, parameters: Attach) -> Result<Value, String> {
    use tools::attach_agent_instance::client::execute::execute;
    use tools::attach_agent_instance::client::request::Frame as Request;
    use tools::attach_agent_instance::server::response::Frame as Answer;
    let whose = Whose { namespace: register::namespace()?, owner };
    let kept = tool::owned(state, whose, &parameters.tool).await?;
    let (template, index) = attached_to(state, owner, parameters.agent.as_ref()).await?;
    let request = &Request { tool: tool::at(&kept.template, parameters.tool.index), agent: agent::at(&template, index), relay: None };
    match state.daemon.open(&state.client, "the standalone tool", |handle| async move { execute(&handle, request).await }).await? {
        Answer::Attached => Ok(json!({ "attached": true, "agent": { "template": template, "index": index } })),
        Answer::NoTool => Err("the daemon no longer has that standalone tool".to_string()),
        Answer::NoAgent => Err("the daemon no longer has that agent".to_string()),
        Answer::Forbidden => Err("the daemon does not let this tool attach that tool to that agent".to_string()),
        Answer::Error(error) => Err(format!("the tool was not attached: {}", error.0)),
    }
}

/// `detach_standalone_tool_instance`: rules 1 and 5. The answer is
/// `detached`, true.
pub async fn detach(state: &Shared, owner: &Owner, parameters: Attach) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let kept = tool::owned(state, whose, &parameters.tool).await?;
    let (template, index) = attached_to(state, owner, parameters.agent.as_ref()).await?;
    detached(state, tool::at(&kept.template, parameters.tool.index), &template, index).await.map_err(|why| format!("the tool was not detached: {why}"))?;
    Ok(json!({ "detached": true, "agent": { "template": template, "index": index } }))
}

/// `delete_standalone_tool_instance`: rules 1 and 4. The answer is
/// `deleted`, true.
pub async fn delete_tool(state: &Shared, owner: &Owner, at: At) -> Result<Value, String> {
    let whose = Whose { namespace: register::namespace()?, owner };
    let kept = tool::owned(state, whose, &at).await?;
    let reference = || tool::at(&kept.template, at.index);
    // Rule 4: detached from every agent first.
    if let Some(record) = tool::read(state, reference()).await? {
        if !record.attached_agent_templates.is_empty() {
            return Err(format!("the standalone tool {} of the template {} is attached to an agent template, which this tool attaches to none and detaches from none: nothing was done", at.index, kept.template));
        }
        for agent in &record.attached_agent_instances {
            detached(state, reference(), &agent.template, agent.index).await.map_err(|why| format!("the standalone tool was not deleted, being still attached: {why}"))?;
        }
    }
    match tool::remove(state, reference()).await? {
        Deleted::Gone => {
            made::forget(state.store.pool(&state.client).await?, Kind::Tool, &kept.name).await?;
            Ok(json!({ "deleted": true }))
        }
        Deleted::Held => Err(format!("the standalone tool {} of the template {} is attached to an agent still, and one that is attached is not deleted: nothing was done", at.index, kept.template)),
    }
}

/// `get_agent_instance_self`: the calling agent, as the daemon has it.
/// Rule 7.
pub async fn itself(state: &Shared, owner: &Owner) -> Result<Value, String> {
    match agent::read(state, agent::at(&owner.template, owner.index)).await? {
        Some(record) => Ok(stated(&record)),
        None => Err("the daemon has no record of the calling agent that this tool may read: it reads the agent it is attached to".to_string()),
    }
}

/// `get_tool_instance_developer`: this tool, as the daemon has it,
/// whichever kind of tool it was made as. Rule 7. The answer is the
/// daemon's record, with `kind`: `standalone_tool` or
/// `dependency_tool`.
pub async fn developer(state: &Shared) -> Result<Value, String> {
    let registered = register::registered()?;
    let (kind, record) = match &registered.which {
        Which::Index(index) => ("standalone_tool", tool::read(state, tool::at(&registered.template, *index)).await?.map(|record| stated(&record))),
        Which::Owner(owner) => {
            use dependency_tools::get::client::execute::execute;
            use dependency_tools::get::client::request::Frame as Request;
            use dependency_tools::get::server::response::Frame as Answer;
            let owner = match owner {
                diverge_sdk::daemon::key::Owner::Template => reference::Owner::Template,
                diverge_sdk::daemon::key::Owner::Agent(agent) => reference::Owner::Agent(agent::at(&agent.template, agent.index)),
            };
            let request = &Request { dependency: reference::Dependency { template: registered.template.clone(), owner }, arguments: false, relay: None };
            let found = match state.daemon.open(&state.client, "this tool", |handle| async move { execute(&handle, request).await }).await? {
                Answer::Found(record) => Some(stated(&record)),
                Answer::NotFound => None,
                Answer::Forbidden => return Err("the daemon does not let this tool read itself".to_string()),
                Answer::Error(error) => return Err(error.0.to_string()),
            };
            ("dependency_tool", found)
        }
    };
    let mut record = record.ok_or("the daemon has no record of this tool that it may read")?;
    record["kind"] = json!(kind);
    Ok(record)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameters_are_read() {
        let create: Create = serde_json::from_value(json!({ "template": "ab" })).expect("a creation");
        assert!(create.name.is_none() && create.provider.is_none());
        assert!(serde_json::from_value::<Create>(json!({ "template": "ab", "name": "main", "provider": { "issuer": "i", "subject": "s" } })).is_ok());
        assert!(serde_json::from_value::<Create>(json!({ "name": "main" })).is_err());
        assert!(serde_json::from_value::<Create>(json!({ "template": "ab", "arguments": {} })).is_err());
        assert!(serde_json::from_value::<At>(json!({ "template": "ab", "index": 0 })).is_ok());
        assert!(serde_json::from_value::<At>(json!({ "template": "ab" })).is_err());
        // An attachment names the tool, and the agent only where it is not the caller.
        let own: Attach = serde_json::from_value(json!({ "tool": { "template": "ab", "index": 0 } })).expect("an attachment");
        assert!(own.agent.is_none());
        assert!(serde_json::from_value::<Attach>(json!({ "tool": { "template": "ab", "index": 0 }, "agent": { "template": "cd", "index": 1 } })).is_ok());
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
        let (one, other) = (made_up(Kind::Agent), made_up(Kind::Tool));
        assert!(refused(&one).is_none() && one.starts_with("dev-agent-") && other.starts_with("dev-tool-"));
        assert_ne!(made_up(Kind::Agent), made_up(Kind::Agent));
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
