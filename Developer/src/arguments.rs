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

/// Whose GitHub accounts the tool keeps, where it finds registry
/// accounts, and whether what its agent makes may have full power.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Arguments {
    /// The namespace whose GitHub accounts this tool keeps: 1 to 64
    /// letters, digits, `-`, `_` and `.`. Two tools of one namespace
    /// share its accounts; two of different ones share none.
    #[schemars(length(min = 1, max = 64), pattern(r"^[A-Za-z0-9._-]+$"))]
    pub namespace: String,
    /// The template id of the Identity-Diverge-Network tool whose
    /// accounts this tool publishes as at `registry.diverge.network`.
    /// Absent, it reaches no registry account.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(pattern(r"^[0-9a-f]{64}$"))]
    pub identity_diverge_network: Option<String>,
    /// Whether the agent may give what it makes the authorizer
    /// `"admin"`, or an authorizer tool that an agent made. Either lets
    /// an agent's own code do anything on the civilization. Absent,
    /// `false`.
    #[serde(default)]
    pub allow_admin: bool,
}

impl Arguments {
    /// What is wrong with the arguments as they are written, or `None`
    /// where nothing is.
    pub fn refused(&self) -> Option<String> {
        let written = !self.namespace.is_empty() && self.namespace.chars().count() <= LONGEST && self.namespace.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'));
        if !written {
            return Some(format!("`namespace` is 1 to {LONGEST} letters, digits, `-`, `_` and `.`, and {:?} is not", self.namespace));
        }
        let id = self.identity_diverge_network.as_deref()?;
        let written = id.len() == 64 && id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
        (!written).then(|| format!("`identity_diverge_network` is a tool template's id, 64 lowercase hexadecimal characters, and {id:?} is not"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_arguments_are_read() {
        let arguments: Arguments = serde_json::from_str(r#"{"namespace":"my-team"}"#).expect("the namespace alone");
        // What gives an agent's code full power is off unless it is said.
        assert_eq!(arguments, Arguments { namespace: "my-team".to_string(), identity_diverge_network: None, allow_admin: false });
        assert_eq!(arguments.refused(), None);
        let id = "a1".repeat(32);
        let arguments: Arguments = serde_json::from_value(serde_json::json!({ "namespace": "a", "identity_diverge_network": id, "allow_admin": true })).expect("all of them");
        assert_eq!((arguments.refused(), arguments.identity_diverge_network.as_deref(), arguments.allow_admin), (None, Some(id.as_str()), true));
        // A namespace is required, and nothing else is taken.
        assert!(serde_json::from_str::<Arguments>("{}").is_err());
        assert!(serde_json::from_str::<Arguments>(r#"{"namespace":"a","greeting":"Howdy"}"#).is_err());
        assert!(serde_json::from_str::<Arguments>(r#"{"namespace":"a","allow_admin":"yes"}"#).is_err());
    }

    #[test]
    fn a_namespace_is_a_short_plain_name_and_a_template_id_64_hexadecimal_characters() {
        let refused = |namespace: &str, id: Option<&str>| Arguments { namespace: namespace.to_string(), identity_diverge_network: id.map(str::to_string), allow_admin: false }.refused().is_some();
        for namespace in ["a", "my-team", "Team_2.dev", &"n".repeat(64)] {
            assert!(!refused(namespace, None), "{namespace}");
        }
        for namespace in ["", "my team", "a/b", "é", &"n".repeat(65)] {
            assert!(refused(namespace, None), "{namespace}");
        }
        for id in ["", "my-team", &"a".repeat(63), &"a".repeat(65), &"A1".repeat(32), &"g".repeat(64)] {
            assert!(refused("a", Some(id)), "{id}");
        }
    }
}
