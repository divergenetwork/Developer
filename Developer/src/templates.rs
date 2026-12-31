//! The templates an agent makes: agent templates and tool templates,
//! each made, read, listed and deleted.
//!
//! A template says what an agent or a tool is made from: an image, the
//! memory and disk beyond the image's own, the arguments, and the
//! authorizer its requests are judged by. An agent is then made from an
//! agent template: see [`instances`](crate::instances). A tool is made by
//! giving an agent a tool template: see [`tools`](crate::tools). The two
//! kinds are the same here but for what the civilization calls them, for
//! the tools an agent template may list, and for what a tool template may
//! expose.
//!
//! The rules:
//!
//! 1. **An agent reads, lists and deletes its own templates**, and no
//!    other agent's: see [`made`](crate::made).
//! 2. **A template is named by its content**: its id is a hash of what
//!    it says. Making one that is there already makes nothing, and
//!    answers the same id, with `created` false. Either way it is the
//!    calling agent's from then.
//! 3. **An authorizer is held to `allow_admin`**: see
//!    [`authority`](crate::authority). And whoever authorizes the
//!    template is told where its image was built: see
//!    [`origin`](crate::origin).
//! 4. **A template is deleted from the civilization only by its last owner,
//!    and only where this tool created it.** Where other agents own it
//!    too, or it was there before this tool made it, only the calling
//!    agent's ownership ends. One that agents were made from, or
//!    that an agent has a tool of, is not deleted while they are
//!    there: that is the tool's error, and it is still the agent's.
//! 5. **One the civilization no longer has is the agent's no longer**: it is
//!    forgotten when that is found, and not listed.

use diverge_sdk::civilization::authorizer::Authorizer as Judge;
use diverge_sdk::civilization::endpoints::agents::create::client::request::Image;
use diverge_sdk::civilization::expose::Expose;
use serde::Deserialize;
use serde_json::{Map, Value, json};

use crate::authority::Authorizer;
use crate::civilization::{asked, gathered};
use crate::fault::Fault;
use crate::made::{self, Kind};
use crate::owned::{self, Whose};
use crate::page::{self, Asked};
use crate::register;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::store::failed;
use crate::why::For;
use crate::{origin, tools};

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
    /// What its requests are judged by: `"none"`, `"admin"`, or an
    /// authorizer tool.
    pub authorizer: Authorizer,
    /// Tool templates the calling agent made, by id: every agent of the
    /// template has a tool of each, for as long as it exists.
    #[serde(default)]
    pub tools: Vec<String>,
    /// Why, for whoever authorizes it.
    pub justification: String,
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
    /// What its requests are judged by: `"none"`, `"admin"`, or an
    /// authorizer tool.
    pub authorizer: Authorizer,
    /// What a tool of it exposes to the internet: its frontend, its
    /// API, or both. Absent, nothing.
    #[serde(default)]
    pub expose: Vec<Expose>,
    /// Why, for whoever authorizes it.
    pub justification: String,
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

/// The parameters of a tool that deletes one template.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Delete {
    /// The template, by its id, as its creation answered it.
    pub template: String,
    /// Why, for whoever authorizes it.
    pub justification: String,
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

/// Why a template in use is not deleted, and what to do.
const IN_USE: &str = "something was made from it, or lists it, and is still there. Delete that first";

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
    ($name:ident, $family:path, $kind:expr, { $($more:tt)* }) => {
        pub mod $name {
            use super::*;
            use $family as civilization;

            /// The kind of template this is.
            pub const KIND: Kind = $kind;

            /// Make `template` on the civilization, or find it made: rule
            /// 2. Its id, and whether it was new.
            async fn make(state: &Shared, why: For<'_>, template: &civilization::Template) -> Result<(String, bool), Fault> {
                let what = KIND.called();
                asked!(state, civilization::create, why, format!("make {} {what}", article(what)), { template: template.clone() }, {
                    Answer::Created(id) => Ok((id, true)),
                    Answer::Exists(id) => Ok((id, false)),
                    Answer::AuthorizerNotFound => Err(Fault::Settled("the civilization has no such tool as the `authorizer` names, or it is no authorizer".to_string())),
                    $($more)*
                })
            }

            /// The template `id`, as the civilization has it, with its
            /// arguments where `arguments` asks for them. `None` where it
            /// has none such.
            pub async fn read(state: &Shared, why: For<'_>, id: &str, arguments: bool) -> Result<Option<civilization::list::server::response::Listed>, Fault> {
                asked!(state, civilization::get, why, format!("read the {} {id}", KIND.called()), { id: id.to_string(), arguments }, {
                    Answer::Found(listed) => Ok(Some(listed)),
                    Answer::NotFound => Ok(None),
                })
            }

            /// The templates `ids`, as the civilization lists them, with
            /// their arguments where `arguments` asks for them: the ones it
            /// has, in no order.
            pub async fn listed(state: &Shared, why: For<'_>, ids: &[String], arguments: bool) -> Result<Vec<civilization::list::server::response::Listed>, Fault> {
                use civilization::list::client::request::Filter;
                use civilization::list::server::response::Listed;
                if ids.is_empty() {
                    return Ok(Vec::new());
                }
                gathered!(state, civilization::list, why, format!("list {} {}s", ids.len(), KIND.called()), { filter: Filter { ids: ids.to_vec(), ..Filter::default() }, arguments }, |one: &Listed, other: &Listed| one.id == other.id)
            }

            /// Have the civilization delete the template `id`.
            async fn remove(state: &Shared, why: For<'_>, id: &str) -> Result<Deleted, Fault> {
                asked!(state, civilization::delete, why, format!("delete the {} {id}", KIND.called()), { id: id.to_string() }, {
                    Answer::Deleted | Answer::NotFound => Ok(Deleted::Gone),
                    Answer::InUse => Ok(Deleted::InUse),
                })
            }

            /// Make `template` for the agent `why` is for: rules 2 and 3.
            /// The answer is `template`, its id, and `created`.
            pub async fn create(state: &Shared, why: For<'_>, template: civilization::Template) -> Result<Value, String> {
                let whose = Whose { namespace: register::namespace()?, owner: why.owner() };
                // Rule 3.
                let digest = &template.image.digest;
                let image = owned::anywhere(state.store.pool(&state.client).await?, whose, digest).await?.into_iter().next();
                let built = origin::said(digest, image.as_ref().map(|image| &image.origin));
                let (id, created) = make(state, why.noting(&built), &template).await?;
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
                match read(state, For::agent(owner), id, true).await? {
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
                let mut found = listed(state, For::agent(owner), &page, false).await?;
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
            pub async fn delete(state: &Shared, owner: &Owner, parameters: Delete) -> Result<Value, String> {
                let whose = Whose { namespace: register::namespace()?, owner };
                let why = For::asked(owner, &parameters.justification)?;
                let (id, what) = (parameters.template.trim(), KIND.called());
                let pool = state.store.pool(&state.client).await?;
                let mut transaction = pool.begin().await.map_err(failed)?;
                made::lock(&mut transaction, KIND, id).await?;
                if !made::owns(pool, whose, KIND, id).await? {
                    return Err(unowned(what, id));
                }
                let (others, created) = (made::others(&mut transaction, whose, KIND, id).await?, made::created(&mut transaction, KIND, id).await?);
                let answer = match plan(others, created) {
                    Plan::Civilization => match remove(state, why, id).await? {
                        Deleted::Gone => {
                            made::disown(&mut transaction, whose, KIND, id).await?;
                            made::uncreate(&mut transaction, KIND, id).await?;
                            json!({ "deleted": true, "template": id, "removed_from_civilization": true })
                        }
                        Deleted::InUse => return Err(format!("the {what} {id} was not deleted, and is still this agent's: {IN_USE}")),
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

family!(agent, diverge_sdk::civilization::endpoints::agents::templates, Kind::AgentTemplate, {
    Answer::ToolTemplateNotFound { templates } => Err(Fault::Settled(format!("the civilization has no tool template {}, which `tools` lists", templates.join(", ")))),
});
family!(tool, diverge_sdk::civilization::endpoints::tools::templates, Kind::ToolTemplate, {});

/// `a` or `an`, before `what`.
fn article(what: &str) -> &'static str {
    if what.starts_with(['a', 'e', 'i', 'o', 'u']) { "an" } else { "a" }
}

/// What a template that is not the caller's is answered with.
fn unowned(what: &str, id: &str) -> String {
    format!("this agent has no {what} {id}: it lists the ones it made, and reaches no other")
}

impl CreateAgent {
    /// The template these parameters say, judged by `authorizer`.
    fn template(self, authorizer: Judge) -> diverge_sdk::civilization::endpoints::agents::templates::Template {
        diverge_sdk::civilization::template::Template { r#type: Default::default(), image: self.image, extra_memory: self.extra_memory, extra_disk: self.extra_disk, arguments: self.arguments, authorizer, tools: self.tools }
    }
}

impl CreateTool {
    /// The template these parameters say, judged by `authorizer`.
    fn template(self, authorizer: Judge) -> diverge_sdk::civilization::endpoints::tools::templates::Template {
        diverge_sdk::civilization::endpoints::tools::templates::Template { image: self.image, extra_memory: self.extra_memory, extra_disk: self.extra_disk, arguments: self.arguments, authorizer, expose: self.expose }
    }
}

/// `create_agent_template`: rules 1 to 3. The tools it lists are of
/// templates `owner` made, as every tool it gives an agent is.
pub async fn create_agent(state: &Shared, owner: &Owner, mut parameters: CreateAgent) -> Result<Value, String> {
    let justification = std::mem::take(&mut parameters.justification);
    let why = For::asked(owner, &justification)?;
    let pool = state.store.pool(&state.client).await?;
    for id in &mut parameters.tools {
        *id = id.trim().to_string();
        if !made::owns(pool, Whose { namespace: register::namespace()?, owner }, Kind::ToolTemplate, id).await? {
            return Err(tools::unmade(id));
        }
    }
    let authorizer = parameters.authorizer.allowed(state, why).await?;
    agent::create(state, why, parameters.template(authorizer)).await
}

/// `create_tool_template`: rules 1 to 3.
pub async fn create_tool(state: &Shared, owner: &Owner, mut parameters: CreateTool) -> Result<Value, String> {
    let justification = std::mem::take(&mut parameters.justification);
    let why = For::asked(owner, &justification)?;
    let authorizer = parameters.authorizer.allowed(state, why).await?;
    tool::create(state, why, parameters.template(authorizer)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parameters_are_a_template() {
        let digest = format!("sha256:{}", "ab".repeat(32));
        // An image alone is a template: no extras, and no arguments.
        let least: CreateAgent = serde_json::from_value(json!({ "image": { "digest": digest }, "authorizer": "none", "justification": "why" })).expect("a template");
        let template = serde_json::to_value(least.template(Judge::NONE)).expect("JSON");
        assert_eq!(template, json!({ "type": "agent", "image": { "digest": digest }, "extra_memory": 0, "extra_disk": 0, "arguments": {}, "authorizer": "none" }));
        // Everything it may say.
        let whole: CreateTool = serde_json::from_value(json!({ "image": { "digest": digest, "references": [{ "registry": "registry.diverge.network", "name": "diverge/x" }] }, "extra_memory": 1024, "extra_disk": 2048, "arguments": { "greeting": "hi" }, "authorizer": { "template": "ab" }, "justification": "why" })).expect("a template");
        let template = serde_json::to_value(whole.template(Judge::ADMIN)).expect("JSON");
        // A tool template says no type: there is one kind of tool.
        assert_eq!((template.get("type"), template["extra_memory"].clone(), template["arguments"]["greeting"].clone(), template["image"]["references"][0]["name"].clone()), (None, json!(1024), json!("hi"), json!("diverge/x")));
        // No image, and a member no template has, are refused.
        let with = |more: Value| {
            let mut said = json!({ "image": { "digest": digest }, "authorizer": "none", "justification": "why" });
            said.as_object_mut().expect("an object").extend(more.as_object().expect("an object").clone());
            serde_json::from_value::<CreateAgent>(said)
        };
        assert!(with(json!({ "tools": ["ab"] })).is_ok());
        // What judges it is never left unsaid, nor why it is made.
        assert!(serde_json::from_value::<CreateAgent>(json!({ "image": { "digest": digest }, "justification": "why" })).is_err());
        assert!(serde_json::from_value::<CreateAgent>(json!({ "image": { "digest": digest }, "authorizer": "none" })).is_err());
        assert!(with(json!({ "name": "x" })).is_err());
        assert!(with(json!({ "expose": [] })).is_err() && with(json!({ "provider": null })).is_err());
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
