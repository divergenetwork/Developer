//! The arguments a tool of this image is made with: the `arguments` of
//! its template.

use serde::{Deserialize, Serialize};

// Every member is stated here and nowhere else: `--schema` prints this
// type's JSON Schema, which is the `schema` of the image's
// `.diverge/DIVERGE.md`, and `/register` reads the arguments as this
// type. An unknown member is refused, so a misspelled setting is never
// silently ignored.
//
// The doc comments here are the schema's descriptions: write them for
// whoever makes a tool of the image.

/// How long a namespace is at most, in characters.
const LONGEST: usize = 64;

/// The arguments a tool of this image is made with.
///
/// One: the `namespace` whose GitHub accounts the tool keeps. The
/// accounts themselves are signed in through the tool, and are no
/// argument.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arguments {
    /// The namespace whose GitHub accounts this tool keeps: 1 to 64
    /// letters, digits, `-`, `_` and `.`. The tool lists, adds,
    /// removes and serves the accounts of this namespace and of no
    /// other. Two tools made with the same namespace keep the same
    /// accounts; two made with different ones share none. A sandbox is
    /// given this tool's template id, and so works as the accounts of
    /// this namespace.
    #[schemars(length(min = 1, max = 64), pattern(r"^[A-Za-z0-9._-]+$"))]
    pub namespace: String,
}

impl Arguments {
    /// What is wrong with the arguments as they are written, or `None`
    /// where nothing is.
    pub fn refused(&self) -> Option<String> {
        let written = !self.namespace.is_empty() && self.namespace.chars().count() <= LONGEST && self.namespace.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
        (!written).then(|| format!("`namespace` is 1 to {LONGEST} letters, digits, `-`, `_` and `.`, and {:?} is not", self.namespace))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_are_read() {
        let arguments: Arguments = serde_json::from_str(r#"{"namespace":"my-team"}"#).expect("the namespace alone");
        assert_eq!(arguments, Arguments { namespace: "my-team".to_string() });
        assert_eq!(arguments.refused(), None);
        // A namespace is required, and nothing else is taken.
        assert!(serde_json::from_str::<Arguments>("{}").is_err());
        assert!(serde_json::from_str::<Arguments>(r#"{"namespace":"a","greeting":"Howdy"}"#).is_err());
    }

    #[test]
    fn a_namespace_is_a_short_plain_name() {
        let refused = |namespace: &str| Arguments { namespace: namespace.to_string() }.refused().is_some();
        for namespace in ["a", "my-team", "Team_2.dev", &"n".repeat(64)] {
            assert!(!refused(namespace), "{namespace}");
        }
        for namespace in ["", "my team", "a/b", "é", &"n".repeat(65)] {
            assert!(refused(namespace), "{namespace}");
        }
    }
}
