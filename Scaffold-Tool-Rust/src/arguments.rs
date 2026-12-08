//! The arguments a tool of this image is made with: the `arguments` of
//! its template.

use serde::{Deserialize, Serialize};

/// What a greeting begins with where the arguments do not say.
fn hello() -> String {
    "Hello".to_string()
}

// Every member is stated here and nowhere else: `--schema` prints this
// type's JSON Schema, which is the `schema` of the image's
// `.diverge/DIVERGE.md`, and `/register` reads the arguments as this
// type. An unknown member is refused, so a misspelled setting is never
// silently ignored.
//
// A credential the tool needs is a member here too. There is no other
// place for one.
//
// The doc comments here are the schema's descriptions: write them for
// whoever makes a tool of the image.

/// The arguments a tool of this image is made with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arguments {
    /// What a greeting begins with. Absent, `Hello`.
    #[serde(default = "hello")]
    pub greeting: String,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_are_read() {
        assert_eq!(serde_json::from_str::<Arguments>("{}").expect("no member is required").greeting, "Hello");
        assert_eq!(serde_json::from_str::<Arguments>(r#"{"greeting":"Howdy"}"#).expect("a greeting").greeting, "Howdy");
        assert!(serde_json::from_str::<Arguments>(r#"{"greting":"Howdy"}"#).is_err());
    }
}
