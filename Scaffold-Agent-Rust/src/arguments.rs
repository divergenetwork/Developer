//! The arguments an agent of this image is made with: the `arguments`
//! of its template.

use diverge_sdk::shared::containers::dependencies::Template;
use serde::{Deserialize, Serialize};

/// What the agent's greeting begins with where the arguments do not
/// say.
fn hello() -> String {
    "Hello".to_string()
}

// Every member is stated here and nowhere else: `--schema` prints this
// type's JSON Schema, which is the `schema` of the image's
// `.diverge/DIVERGE.md`, and `/register` reads the arguments as this
// type. An unknown member is refused, so a misspelled setting is never
// silently ignored.
//
// A credential the agent needs, a model's API key for one, is a member
// here too. There is no other place for one.
//
// The doc comments here are the schema's descriptions: write them for
// whoever makes an agent of the image.

/// The arguments an agent of this image is made with.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arguments {
    /// What the agent's greeting begins with. Absent, `Hello`.
    #[serde(default = "hello")]
    pub greeting: String,
    /// The tools the agent depends on: each a tool image, with what a
    /// tool of it gets and is made with. The daemon deploys them for
    /// the agent when it starts, and serves them to it beside the
    /// tools attached to it. Absent, none.
    #[serde(default)]
    pub dependencies: Vec<Template>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_are_read() {
        let arguments: Arguments = serde_json::from_str("{}").expect("no member is required");
        assert_eq!(arguments.greeting, "Hello");
        assert!(arguments.dependencies.is_empty());
        assert_eq!(serde_json::from_str::<Arguments>(r#"{"greeting":"Howdy"}"#).expect("a greeting").greeting, "Howdy");
        assert!(serde_json::from_str::<Arguments>(r#"{"greting":"Howdy"}"#).is_err());
    }
}
