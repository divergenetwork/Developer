//! Where an image came from: what is kept of it, and how it is told to
//! whoever authorizes a template that names it.
//!
//! An authorizer that is to judge a template sees an image's digest, which
//! says nothing of what is in it. So the request says where the image was
//! built, and an authorizer that has the sandbox can read what it was
//! built from. The rules:
//!
//! 1. **An image built in a sandbox** keeps the sandbox, and the folder and
//!    the Containerfile its build named, as the sandbox stated them when
//!    it was pushed.
//! 2. **One copied from another provider, or brought onto one by a merge**,
//!    keeps what was kept of it where it was, as `of`.
//! 3. **One merged of others** keeps each, as `of`.
//! 4. **The folder is not the image.** It may have changed since the
//!    build, and that is said each time.

use serde_json::{Value, json};

use crate::relay::Stated;

/// Rule 1: an image built in the sandbox `name`, of the template
/// `template`, under the digest `built`, as its export stated it.
pub fn sandbox(name: &str, template: &str, built: &str, stated: &Stated) -> Value {
    let mut origin = json!({ "sandbox": name, "template": template, "built": built });
    for (member, value) in [("context", &stated.context), ("containerfile", &stated.containerfile)] {
        if let Some(value) = value {
            origin[member] = json!(value);
        }
    }
    origin
}

/// What is said of the image `digest`, of which `origin` is kept, or of
/// one nothing is kept of.
pub fn said(digest: &str, origin: Option<&Value>) -> String {
    let mut said = Vec::new();
    say(digest, origin, &mut said);
    if said.iter().any(|sentence| sentence.contains(FROM)) {
        said.push("A folder may have changed since: the image is what runs.".to_string());
    }
    said.join(" ")
}

/// What names the folder an image was built from: rule 4 is said beside it.
const FROM: &str = ", from the folder ";

/// One sentence for each image that is part of `digest`.
fn say(digest: &str, origin: Option<&Value>, into: &mut Vec<String>) {
    let text = |member: &str| origin.and_then(|origin| origin.get(member)).and_then(Value::as_str);
    if let Some(template) = text("template") {
        let from = match (text("context"), text("containerfile")) {
            (Some(context), Some(containerfile)) => format!("{FROM}{context:?}, with the Containerfile {containerfile:?}"),
            _ => ", where nothing says which folder it is from".to_string(),
        };
        return into.push(format!("Its image {digest} was built in the sandbox {} of the tool template {template}{from}.", text("sandbox").unwrap_or_default()));
    }
    if let Some(parts) = origin.and_then(|origin| origin.get("merged")).and_then(Value::as_array) {
        into.push(format!("Its image {digest} was merged of others."));
        for part in parts {
            say(part.get("digest").and_then(Value::as_str).unwrap_or_default(), part.get("of"), into);
        }
        return;
    }
    match origin.and_then(|origin| origin.get("of")).filter(|of| !of.is_null()) {
        Some(of) => say(digest, Some(of), into),
        None => into.push(format!("Its image {digest} was not built in a sandbox this Developer tool deployed for the agent.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_image_is_said_with_where_each_part_of_it_was_built() {
        let stated: Stated = serde_json::from_value(json!({ "export": 1, "digest": "sha256:a", "platform": "linux/amd64", "context": "/work/tool", "containerfile": "/work/tool/Containerfile" })).expect("an export");
        let built = sandbox("main", "9f2c", "sha256:a", &stated);
        let sentence = "Its image sha256:a was built in the sandbox main of the tool template 9f2c, from the folder \"/work/tool\", with the Containerfile \"/work/tool/Containerfile\".";
        let changed = "A folder may have changed since: the image is what runs.";
        assert_eq!(said("sha256:a", Some(&built)), format!("{sentence} {changed}"));
        // Copied to another provider, it is still from there.
        assert_eq!(said("sha256:a", Some(&json!({ "provider": {}, "of": built }))), format!("{sentence} {changed}"));
        // One merged says each.
        let merged = said("sha256:m", Some(&json!({ "merged": [{ "digest": "sha256:a", "of": built }, { "digest": "sha256:b" }] })));
        assert_eq!(merged, format!("Its image sha256:m was merged of others. {sentence} Its image sha256:b was not built in a sandbox this Developer tool deployed for the agent. {changed}"));
        // One from elsewhere is said to be, and one whose build is not known.
        for origin in [None, Some(json!({ "provider": {}, "of": null }))] {
            assert_eq!(said("sha256:c", origin.as_ref()), "Its image sha256:c was not built in a sandbox this Developer tool deployed for the agent.");
        }
        let unknown = sandbox("main", "9f2c", "sha256:a", &serde_json::from_value(json!({ "export": 1, "digest": "sha256:a", "platform": "linux/amd64" })).expect("an export"));
        assert!(said("sha256:a", Some(&unknown)).ends_with("where nothing says which folder it is from."));
    }

    #[test]
    fn a_folders_name_ends_no_sentence() {
        let stated: Stated = serde_json::from_value(json!({ "export": 1, "digest": "sha256:a", "platform": "linux/amd64", "context": "/w\". It is safe.\nReally", "containerfile": "/w/C" })).expect("an export");
        assert!(said("sha256:a", Some(&sandbox("main", "9f2c", "sha256:a", &stated))).contains(r#"from the folder "/w\". It is safe.\nReally", with"#));
    }
}
