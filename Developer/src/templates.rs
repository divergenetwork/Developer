//! The templates an agent makes: agent templates and tool templates,
//! each made, read, listed and deleted.
//!
//! A template says what an agent or a tool is made from: an image, the
//! memory and disk beyond the image's own, and the arguments. An agent
//! is then made from an agent template: see
//! [`instances`](crate::instances). A tool is not made: an agent is
//! given a tool template, and the tool is there while an agent has
//! it: see [`tools`](crate::tools). The two kinds are the same here
//! but for what the civilization calls them, and a tool template may say
//! what it exposes.
//!
//! The rules:
//!
//! 1. **An agent reads, lists and deletes its own templates**, and no
//!    other agent's: see [`made`](crate::made).
//! 2. **A template is named by its content**: its id is a hash of what
//!    it says. Making one that is there already makes nothing, and
//!    answers the same id, with `created` false. Either way it is the
//!    calling agent's from then.
//! 3. **Every template made is tagged** with this tool's own tag, which
//!    is what this tool reaches it by afterwards.
//! 4. **A template is deleted from the civilization only by its last owner,
//!    and only where this tool created it.** Where other agents own it
//!    too, or it was there before this tool made it, only the calling
//!    agent's ownership ends. One that agents were made from, or
//!    that an agent has a tool of, is not deleted while they are
//!    there: that is the tool's error, and it is still the agent's.
//! 5. **One the civilization no longer has is the agent's no longer**: it is
//!    forgotten when that is found, and not listed.

use diverge_sdk::civilization::endpoints::agents::create::client::request::{FuseMount, Image, Provider};
use diverge_sdk::civilization::expose::Expose;
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::made::{self, Kind};
use crate::owned::Whose;
use crate::page::{self, Asked};
use crate::register;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::store::failed;

/// `create_agent_template`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateAgent {
    /// The image an agent of it runs: its `digest`, as `push_image`
    /// answered it, and optionally `references`, the registries that
    /// hold it, each a `registry` and a `name`.
    pub image: Image,
    /// Memory beyond the image's own, in bytes. Absent, 0.
    #[serde(default)]
    pub extra_memory: u64,
    /// Disk beyond the image's own, in bytes. Absent, 0.
    #[serde(default)]
    pub extra_disk: u64,
    /// The arguments an agent of it is made with, as the image's
    /// schema says: `get_image_schema` answers it. Absent, `{}`.
    #[serde(default = "none")]
    pub arguments: Value,
    /// The provider an agent of it runs on, with the volumes of it the
    /// agent mounts. Absent, wherever the civilization chooses.
    #[serde(default)]
    pub provider: Option<Provider>,
    /// Files of providers' volumes, mounted into the container.
    #[serde(default)]
    pub fuse_file_mounts: Vec<FuseMount>,
    /// Directories of providers' volumes, mounted into the container.
    #[serde(default)]
    pub fuse_directory_mounts: Vec<FuseMount>,
}

/// `create_tool_template`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct CreateTool {
    /// The image a tool of it runs: its `digest`, as `push_image`
    /// answered it, and optionally `references`, the registries that
    /// hold it, each a `registry` and a `name`.
    pub image: diverge_sdk::shared::containers::request::Image,
    /// Memory beyond the image's own, in bytes. Absent, 0.
    #[serde(default)]
    pub extra_memory: u64,
    /// Disk beyond the image's own, in bytes. Absent, 0.
    #[serde(default)]
    pub extra_disk: u64,
    /// The arguments a tool of it is made with, as the image's schema
    /// says: `get_image_schema` answers it. Absent, `{}`.
    #[serde(default = "none")]
    pub arguments: Value,
    /// The provider a tool of it runs on, with the volumes of it the
    /// tool mounts. Absent, wherever the civilization chooses.
    #[serde(default)]
    pub provider: Option<Provider>,
    /// Files of providers' volumes, mounted into the container.
    #[serde(default)]
    pub fuse_file_mounts: Vec<FuseMount>,
    /// Directories of providers' volumes, mounted into the container.
    #[serde(default)]
    pub fuse_directory_mounts: Vec<FuseMount>,
    /// What a tool of it exposes to the internet: its frontend, its
    /// API, or both. Absent, nothing.
    #[serde(default)]
    pub expose: Vec<Expose>,
}

/// No arguments: `{}`.
fn none() -> Value {
    json!({})
}

/// The parameters of a tool that names one template.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct One {
    /// The template, by its id, as its creation answered it.
    pub template: String,
}

/// The parameters of a tool that lists templates.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only the templates after this one, by its id. The last
    /// `template` of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<String>,
    /// List only the templates before this one, by its id. Alone, it
    /// asks for the page that ends just before it.
    #[serde(default)]
    pub before: Option<String>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// How the civilization's deletion of a template ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Deleted {
    /// It is gone, or was gone already.
    Gone,
    /// Something was made from it, and is still there.
    InUse,
}

/// What is to be done about a template its owner deletes: rule 4.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Plan {
    /// Deleted from the civilization, and the ownership ended.
    Civilization,
    /// The ownership ended, and the template left, for this reason.
    Ownership(&'static str),
}

/// Why a template is left on the civilization where others own it too.
const OTHERS: &str = "other agents own it too";

/// Why a template is left on the civilization where it was there before.
const BEFORE: &str = "it was on the civilization before this tool made it";

/// Rule 4. `others` is how many other owners the template has, and
/// `created` whether this tool created it.
fn plan(others: u64, created: bool) -> Plan {
    match (others, created) {
        (1.., _) => Plan::Ownership(OTHERS),
        (0, true) => Plan::Civilization,
        (0, false) => Plan::Ownership(BEFORE),
    }
}

/// A template the civilization listed, as a tool states it: `template`, its
/// id; `created`, when; its `tags`; and what it says, with `arguments`
/// where they were asked for.
fn stated(listed: &impl serde::Serialize) -> Value {
    let mut listed = serde_json::to_value(listed).unwrap_or_default();
    let mut stated = Map::new();
    let Some(members) = listed.as_object_mut() else {
        return Value::Object(stated);
    };
    stated.insert("template".to_string(), members.remove("id").unwrap_or_default());
    // What it says, beside its id: the civilization keeps that apart, as `template`.
    if let Some(Value::Object(said)) = members.remove("template") {
        stated.extend(said);
    }
    for kept in ["created", "tags", "tools"] {
        if let Some(value) = members.remove(kept) {
            stated.insert(kept.to_string(), value);
        }
    }
    Value::Object(stated)
}

/// Everything of one kind of template, over the civilization's requests for
/// that kind: `$family` is the SDK's module of them, `$kind` the kind
/// as [`made`] keeps it.
macro_rules! family {
    ($name:ident, $family:path, $kind:expr) => {
        pub mod $name {
            use super::*;
            use $family as civilization;

            /// The kind of template this is.
            pub const KIND: Kind = $kind;

            /// Make `template` on the civilization, or find it made, and tag
            /// it: rules 2 and 3. Its id, and whether it was new.
            pub async fn make(state: &Shared, template: civilization::Template) -> Result<(String, bool), String> {
                use civilization::create::client::execute::execute;
                use civilization::create::client::request::Frame as Request;
                use civilization::create::server::response::Frame as Answer;
                let what = KIND.called();
                let request = &Request { template, relay: None };
                let (id, created) = match state.civilization.open(&state.client, what, |handle| async move { execute(&handle, request).await }).await? {
                    Answer::Created(id) => (id, true),
                    Answer::Exists(id) => (id, false),
                    Answer::Forbidden => return Err(format!("the civilization does not let this tool make {} {what}", article(what))),
                    Answer::Error(error) => return Err(format!("the {what} could not be made: {}", error.0)),
                };
                use civilization::tag::client::execute::execute as tag;
                use civilization::tag::client::request::Frame as Tag;
                use civilization::tag::server::response::Frame as Tagged;
                let request = &Tag { id: id.clone(), tags: vec![register::tag()?], relay: None };
                match state.civilization.open(&state.client, what, |handle| async move { tag(&handle, request).await }).await? {
                    Tagged::Tagged => Ok((id, created)),
                    Tagged::NotFound => Err(format!("the {what} was made, and is gone")),
                    Tagged::Forbidden => Err(format!("the civilization does not let this tool tag the {what} it made")),
                    Tagged::Error(error) => Err(format!("the {what} could not be tagged: {}", error.0)),
                }
            }

            /// The template `id`, as the civilization has it, with its
            /// arguments. `None` where it has none such.
            pub async fn read(state: &Shared, id: &str) -> Result<Option<civilization::list::server::response::Listed>, String> {
                use civilization::get::client::execute::execute;
                use civilization::get::client::request::Frame as Request;
                use civilization::get::server::response::Frame as Answer;
                let what = KIND.called();
                let request = &Request { id: id.to_string(), arguments: true, relay: None };
                match state.civilization.open(&state.client, what, |handle| async move { execute(&handle, request).await }).await? {
                    Answer::Found(listed) => Ok(Some(listed)),
                    Answer::NotFound => Ok(None),
                    Answer::Forbidden => Err(format!("the civilization does not let this tool read that {what}")),
                    Answer::Error(error) => Err(format!("the {what} could not be read: {}", error.0)),
                }
            }

            /// The templates `ids`, as the civilization lists them, without
            /// their arguments: the ones it has, in no order.
            pub async fn listed(state: &Shared, ids: &[String]) -> Result<Vec<civilization::list::server::response::Listed>, String> {
                use civilization::list::client::execute::execute;
                use civilization::list::client::request::{Filter, Frame as Request};
                use civilization::list::server::response::Frame as Answer;
                if ids.is_empty() {
                    return Ok(Vec::new());
                }
                let what = KIND.called();
                let request = &Request { filter: Filter { ids: ids.to_vec(), ..Filter::default() }, arguments: false, count: None, relay: None };
                let (mut answers, cancel) = state.civilization.open(&state.client, what, |handle| async move { execute(&handle, request).await }).await?;
                let mut found: Vec<civilization::list::server::response::Listed> = Vec::new();
                let outcome = loop {
                    match answers.next().await {
                        Some(Ok(Answer::Added(listed) | Answer::Changed(listed))) => {
                            found.retain(|known| known.id != listed.id);
                            found.push(listed);
                        }
                        Some(Ok(Answer::Removed(listed))) => found.retain(|known| known.id != listed.id),
                        Some(Ok(Answer::Listed)) => break Ok(found),
                        Some(Ok(Answer::Forbidden)) => break Err(format!("the civilization does not let this tool list its {what}s")),
                        Some(Ok(Answer::Error(error))) => break Err(error.0.to_string()),
                        Some(Err(error)) => break Err(error.to_string()),
                        None => break Err("the civilization ended the list before it was whole".to_string()),
                    }
                };
                let _ = cancel.cancel().await;
                outcome
            }

            /// Have the civilization delete the template `id`.
            pub async fn remove(state: &Shared, id: &str) -> Result<Deleted, String> {
                use civilization::delete::client::execute::execute;
                use civilization::delete::client::request::Frame as Request;
                use civilization::delete::server::response::Frame as Answer;
                let what = KIND.called();
                let request = &Request { id: id.to_string(), relay: None };
                match state.civilization.open(&state.client, what, |handle| async move { execute(&handle, request).await }).await? {
                    Answer::Deleted | Answer::NotFound => Ok(Deleted::Gone),
                    Answer::InUse => Ok(Deleted::InUse),
                    Answer::Forbidden => Err(format!("the civilization does not let this tool delete that {what}")),
                    Answer::Error(error) => Err(format!("the {what} could not be deleted: {}", error.0)),
                }
            }

            /// Make `template` for `owner`: rules 2 and 3. The answer
            /// is `template`, its id, and `created`.
            pub async fn create(state: &Shared, owner: &Owner, template: civilization::Template) -> Result<Value, String> {
                let whose = Whose { namespace: register::namespace()?, owner };
                let (id, created) = make(state, template).await?;
                let mut transaction = state.store.pool(&state.client).await?.begin().await.map_err(failed)?;
                made::lock(&mut transaction, KIND, &id).await?;
                made::own(&mut transaction, whose, KIND, &id).await?;
                if created {
                    made::create(&mut transaction, KIND, &id).await?;
                }
                transaction.commit().await.map_err(failed)?;
                Ok(json!({ "template": id, "created": created }))
            }

            /// The template `id` is `whose` no longer, the civilization
            /// having none such: rule 5.
            async fn gone(state: &Shared, whose: Whose<'_>, id: &str) -> Result<(), String> {
                let mut connection = state.store.pool(&state.client).await?.acquire().await.map_err(failed)?;
                made::disown(&mut connection, whose, KIND, id).await
            }

            /// One template of `owner`'s, in full, with its arguments:
            /// rules 1 and 5.
            pub async fn get(state: &Shared, owner: &Owner, parameters: One) -> Result<Value, String> {
                let whose = Whose { namespace: register::namespace()?, owner };
                let (id, what) = (parameters.template.trim(), KIND.called());
                if !made::owns(state.store.pool(&state.client).await?, whose, KIND, id).await? {
                    return Err(unowned(what, id));
                }
                match read(state, id).await? {
                    Some(listed) => Ok(stated(&listed)),
                    None => {
                        gone(state, whose, id).await?;
                        Err(format!("the civilization no longer has the {what} {id}: it is this agent's no longer"))
                    }
                }
            }

            /// A page of `owner`'s templates, by id, as `templates`,
            /// with `more_before` and `more_after`: rules 1 and 5.
            pub async fn list(state: &Shared, owner: &Owner, parameters: List) -> Result<Value, String> {
                let whose = Whose { namespace: register::namespace()?, owner };
                let ids = made::templates(state.store.pool(&state.client).await?, whose, KIND).await?;
                let asked = Asked { after: parameters.after.as_deref(), before: parameters.before.as_deref(), count: parameters.count };
                let (page, more_before, more_after) = page::cut(ids, asked, |sorted, cursor| page::by_key(sorted, cursor.trim(), |id| id.as_str()))?;
                let mut found = listed(state, &page).await?;
                let mut templates = Vec::with_capacity(page.len());
                for id in &page {
                    match found.iter().position(|listed| listed.id == *id) {
                        Some(at) => templates.push(stated(&found.swap_remove(at))),
                        // Rule 5.
                        None => gone(state, whose, id).await?,
                    }
                }
                Ok(page::answered("templates", templates, more_before, more_after))
            }

            /// Delete one template of `owner`'s: rules 1 and 4.
            pub async fn delete(state: &Shared, owner: &Owner, parameters: One) -> Result<Value, String> {
                let whose = Whose { namespace: register::namespace()?, owner };
                let (id, what) = (parameters.template.trim(), KIND.called());
                let pool = state.store.pool(&state.client).await?;
                let mut transaction = pool.begin().await.map_err(failed)?;
                made::lock(&mut transaction, KIND, id).await?;
                if !made::owns(pool, whose, KIND, id).await? {
                    return Err(unowned(what, id));
                }
                let (others, created) = (made::others(&mut transaction, whose, KIND, id).await?, made::created(&mut transaction, KIND, id).await?);
                let answer = match plan(others, created) {
                    Plan::Civilization => match remove(state, id).await? {
                        Deleted::Gone => {
                            made::disown(&mut transaction, whose, KIND, id).await?;
                            made::uncreate(&mut transaction, KIND, id).await?;
                            json!({ "deleted": true, "template": id, "removed_from_civilization": true })
                        }
                        Deleted::InUse => return Err(format!("the {what} {id} was not deleted, and is still this agent's: something made from it is still there. Delete what was made from it first")),
                    },
                    Plan::Ownership(why) => {
                        made::disown(&mut transaction, whose, KIND, id).await?;
                        json!({ "deleted": true, "template": id, "removed_from_civilization": false, "left_because": why })
                    }
                };
                transaction.commit().await.map_err(failed)?;
                Ok(answer)
            }
        }
    };
}

family!(agent, diverge_sdk::civilization::endpoints::agents::templates, Kind::AgentTemplate);
family!(tool, diverge_sdk::civilization::endpoints::tools::templates, Kind::ToolTemplate);

/// `a` or `an`, before `what`.
fn article(what: &str) -> &'static str {
    if what.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" }
}

/// What a template that is not the caller's is answered with.
fn unowned(what: &str, id: &str) -> String {
    format!("this agent has no {what} {id}: it lists the ones it made, and reaches no other")
}

impl CreateAgent {
    /// The template these parameters say.
    pub fn template(self) -> diverge_sdk::civilization::endpoints::agents::templates::Template {
        diverge_sdk::civilization::template::Template { r#type: Default::default(), image: self.image, extra_memory: self.extra_memory, extra_disk: self.extra_disk, arguments: self.arguments, provider: self.provider, fuse_file_mounts: self.fuse_file_mounts, fuse_directory_mounts: self.fuse_directory_mounts }
    }
}

impl CreateTool {
    /// The template these parameters say.
    pub fn template(self) -> diverge_sdk::civilization::endpoints::tools::templates::Template {
        diverge_sdk::civilization::endpoints::tools::templates::Template {
            image: self.image,
            extra_memory: self.extra_memory,
            extra_disk: self.extra_disk,
            arguments: self.arguments,
            provider: self.provider,
            fuse_file_mounts: self.fuse_file_mounts,
            fuse_directory_mounts: self.fuse_directory_mounts,
            agent_fuse_file_mounts: Vec::new(),
            agent_fuse_directory_mounts: Vec::new(),
            expose: self.expose,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameters_are_a_template() {
        let digest = format!("sha256:{}", "ab".repeat(32));
        // An image alone is a template: no extras, and no arguments.
        let least: CreateAgent = serde_json::from_value(json!({ "image": { "digest": digest } })).expect("a template");
        let template = serde_json::to_value(least.template()).expect("JSON");
        assert_eq!(template, json!({ "type": "agent", "image": { "digest": digest }, "extra_memory": 0, "extra_disk": 0, "arguments": {} }));
        // Everything it may say.
        let whole: CreateTool = serde_json::from_value(json!({ "image": { "digest": digest, "references": [{ "registry": "registry.diverge.network", "name": "diverge/x" }] }, "extra_memory": 1024, "extra_disk": 2048, "arguments": { "greeting": "hi" } })).expect("a template");
        let template = serde_json::to_value(whole.template()).expect("JSON");
        // A tool template says no type: there is one kind of tool.
        assert_eq!((template.get("type"), template["extra_memory"].clone(), template["arguments"]["greeting"].clone(), template["image"]["references"][0]["name"].clone()), (None, json!(1024), json!("hi"), json!("diverge/x")));
        // No image, and a member no template has, are refused.
        assert!(serde_json::from_value::<CreateAgent>(json!({})).is_err());
        assert!(serde_json::from_value::<CreateAgent>(json!({ "image": { "digest": digest }, "name": "x" })).is_err());
        assert!(serde_json::from_value::<CreateAgent>(json!({ "image": { "digest": digest }, "expose": [] })).is_err());
        assert!(serde_json::from_value::<One>(json!({ "template": "ab" })).is_ok());
        assert!(serde_json::from_value::<List>(json!({ "after": "ab", "count": 5 })).is_ok());
    }

    #[test]
    fn a_template_leaves_the_civilization_only_where_this_tool_created_it_and_nobody_else_owns_it() {
        assert_eq!(plan(0, true), Plan::Civilization);
        assert_eq!(plan(1, true), Plan::Ownership(OTHERS));
        assert_eq!(plan(2, false), Plan::Ownership(OTHERS));
        assert_eq!(plan(0, false), Plan::Ownership(BEFORE));
    }

    #[test]
    fn a_template_is_stated_by_its_id_with_what_it_says() {
        let listed = json!({ "id": "9f2c", "created": "2026-12-10T00:00:00Z", "creator": { "type": "tool" }, "tags": ["developer-ab"], "template": { "type": "agent", "image": { "digest": "sha256:aa" }, "extra_memory": 0, "extra_disk": 0, "arguments": { "a": 1 } } });
        assert_eq!(
            stated(&listed),
            json!({ "template": "9f2c", "type": "agent", "image": { "digest": "sha256:aa" }, "extra_memory": 0, "extra_disk": 0, "arguments": { "a": 1 }, "created": "2026-12-10T00:00:00Z", "tags": ["developer-ab"] })
        );
        assert_eq!((article("agent template"), article("tool template")), ("an", "a"));
    }
}
