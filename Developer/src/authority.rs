//! The authorizer of a template an agent makes: what every request of an
//! agent or a tool of it is judged by.
//!
//! An authorizer's yes is final, so one that says yes to everything is
//! `"admin"` by another name. The rules:
//!
//! 1. **`"none"` is always allowed**: what is made of the template is
//!    allowed no request at all.
//! 2. **An authorizer tool that no agent made through a Developer tool is
//!    always allowed**, such as one a person set up.
//! 3. **`"admin"` is allowed only with `allow_admin`**, and so is an
//!    authorizer tool of a template an agent made through a Developer
//!    tool: the agent wrote what that tool answers.
//! 4. **Whether an agent made it** is known here for every Developer tool
//!    of this release, and is otherwise read from the civilization: a
//!    template made by a tool of a Developer image, or by a tool that is
//!    no longer there to be read, is taken to be an agent's.
//! 5. **It is refused before anything is asked to be made.**

use diverge_sdk::civilization::authorizer as sdk;
use diverge_sdk::civilization::creator::Creator;
use diverge_sdk::civilization::key::exact;
use diverge_sdk::shared::containers::request::Image;
use serde::Deserialize;

use crate::instances::At;
use crate::made::{self, Kind};
use crate::register::{self, Registered};
use crate::state::Shared;
use crate::store::failed;
use crate::templates;
use crate::why::For;

/// An authorizer, as a caller writes it.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(untagged)]
pub enum Authorizer {
    /// `"none"` allows nothing, `"admin"` everything.
    Word(Word),
    /// An authorizer tool, which is asked of each request.
    Tool(Tool),
}

/// An authorizer that is no tool.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Word {
    None,
    Admin,
}

/// An authorizer tool.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Tool {
    /// Its tool template's id.
    pub template: String,
    /// The agent whose own it is. Absent, the one agents share.
    #[serde(default)]
    pub agent: Option<At>,
}

/// The image of a Developer tool, whichever its release.
const REPOSITORY: &str = "diverge/developer";

/// Whether `image` is a Developer tool's.
fn developer(image: &Image, own: &Registered) -> bool {
    image.digest == own.image || image.references.iter().any(|reference| reference.registry == crate::sandbox::REGISTRY && reference.name == REPOSITORY)
}

impl Authorizer {
    /// What a template states.
    fn stated(&self) -> sdk::Authorizer {
        match self {
            Authorizer::Word(Word::None) => sdk::Authorizer::NONE,
            Authorizer::Word(Word::Admin) => sdk::Authorizer::ADMIN,
            Authorizer::Tool(Tool { template, agent: Some(agent) }) => sdk::Authorizer::Instance(sdk::Instance { template: template.trim().to_string(), agent: exact::Agent { template: agent.template.trim().to_string(), index: agent.index } }),
            Authorizer::Tool(Tool { template, agent: None }) => sdk::Authorizer::Template(sdk::Template { template: template.trim().to_string() }),
        }
    }

    /// The authorizer, where a template may name it: rules 1 to 5.
    pub async fn allowed(&self, state: &Shared, why: For<'_>) -> Result<sdk::Authorizer, String> {
        let own = register::registered()?;
        let tool = match self {
            Authorizer::Word(Word::None) => None,
            // Rule 3.
            Authorizer::Word(Word::Admin) if !own.arguments.allow_admin => return Err("this Developer tool does not let an agent give the authorizer \"admin\": it was made without `allow_admin`".to_string()),
            Authorizer::Word(Word::Admin) => None,
            Authorizer::Tool(tool) => Some(tool),
        };
        if let Some(tool) = tool.filter(|_| !own.arguments.allow_admin)
            && agents_own(state, why, own, tool.template.trim()).await?
        {
            return Err(format!("this Developer tool does not let an agent give an authorizer that an agent made, and one made the tool template {}: it was made without `allow_admin`", tool.template.trim()));
        }
        Ok(self.stated())
    }
}

/// Whether an agent made the tool template `template` through a Developer
/// tool: rule 4.
async fn agents_own(state: &Shared, why: For<'_>, own: &Registered, template: &str) -> Result<bool, String> {
    let mut connection = state.store.pool(&state.client).await?.acquire().await.map_err(failed)?;
    if made::created(&mut connection, Kind::ToolTemplate, template).await? {
        return Ok(true);
    }
    drop(connection);
    let listed = templates::tool::read(state, why, template, false).await?.ok_or_else(|| format!("the civilization has no tool template {template} to be the authorizer"))?;
    let Creator::Tool(maker) = listed.creator else {
        return Ok(false);
    };
    Ok(match templates::tool::read(state, why, &maker.template, false).await? {
        Some(maker) => developer(&maker.template.image, own),
        None => true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn read(value: serde_json::Value) -> Result<Authorizer, serde_json::Error> {
        serde_json::from_value(value)
    }

    #[test]
    fn an_authorizer_is_written_as_a_template_writes_one() {
        // What a caller writes is what the template says, word for word.
        for written in [json!("none"), json!("admin"), json!({ "template": "ab" }), json!({ "template": "ab", "agent": { "template": "cd", "index": 2 } })] {
            assert_eq!(serde_json::to_value(read(written.clone()).expect("an authorizer").stated()).expect("JSON"), written);
        }
        for wrong in [json!("all"), json!(null), json!({}), json!({ "template": "ab", "owner": "template" }), json!({ "template": "ab", "agent": { "name": "x" } })] {
            assert!(read(wrong.clone()).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_developer_tool_is_told_by_its_image_whatever_its_release() {
        let own = Registered { arguments: serde_json::from_value(json!({ "namespace": "a" })).expect("arguments"), template: "own".to_string(), image: "sha256:own".to_string(), agent: diverge_sdk::civilization::key::Agent { template: "9f2c".to_string(), index: 2, name: None } };
        let image = |digest: &str, name: &str| serde_json::from_value::<Image>(json!({ "digest": digest, "references": [{ "registry": "registry.diverge.network", "name": name }] })).expect("an image");
        assert!(developer(&image("sha256:own", "a/b"), &own));
        assert!(developer(&image("sha256:older", "diverge/developer"), &own));
        assert!(!developer(&image("sha256:other", "diverge/cli"), &own));
    }
}
