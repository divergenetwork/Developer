//! `deploy_scaffold`: a project that works as it is, put where the
//! agent says, under the name the agent gives it.
//!
//! The sandbox's image carries one scaffold for each language and
//! type, each a whole project: its source, its `Containerfile`, its
//! `.diverge/DIVERGE.md`, its lockfile. A deployment is a copy of one,
//! renamed.

use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

/// Where the image keeps its scaffolds: `<language>/<type>` beneath
/// it.
const SCAFFOLDS: &str = "/usr/share/developer-sandbox/scaffolds";

/// The environment variable that names another place, for a sandbox
/// run outside its image.
const SCAFFOLDS_VARIABLE: &str = "DEVELOPER_SANDBOX_SCAFFOLDS";

/// The language a scaffold is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    /// Rust, with the Diverge SDK from crates.io.
    Rust,
}

/// What a scaffold is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Type {
    /// An agent: it is handed messages and decisions, and answers.
    Agent,
    /// A tool: an MCP server, with a frontend and an API.
    Tool,
}

impl Language {
    /// The language's name, as a parameter and a folder state it.
    fn name(self) -> &'static str {
        match self {
            Language::Rust => "rust",
        }
    }
}

impl Type {
    /// The type's name, as a parameter and a folder state it.
    fn name(self) -> &'static str {
        match self {
            Type::Agent => "agent",
            Type::Tool => "tool",
        }
    }

    /// The name a scaffold of the type has before it is deployed: its
    /// package's, its binary's and its image's.
    fn scaffold(self) -> &'static str {
        match self {
            Type::Agent => "scaffold-agent",
            Type::Tool => "scaffold-tool",
        }
    }
}

/// `deploy_scaffold`'s parameters.
#[derive(Debug, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Deploy {
    /// The language the project is written in.
    pub language: Language,
    /// What the project is: an agent or a tool.
    #[serde(rename = "type")]
    pub r#type: Type,
    /// Where the project goes: an absolute path in the sandbox. A
    /// directory that is not there is made. One that is there must be
    /// empty: nothing is ever written over.
    pub path: String,
    /// The project's name: its package's, its binary's and its
    /// image's. Lowercase letters and digits in runs joined by one
    /// `-`, beginning with a letter, at most 64 characters:
    /// `my-tool`.
    pub name: String,
}

/// Whether `name` may be a project's. The rules are the strictest of
/// the three things it names: a Cargo package, a Diverge image, and a
/// registry repository.
fn named(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name.starts_with(|first: char| first.is_ascii_lowercase())
        && name.split('-').all(|run| !run.is_empty() && run.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()))
}

impl Deploy {
    /// What is wrong with the parameters as they are written.
    fn refused(&self) -> Option<String> {
        if !self.path.starts_with('/') || self.path.contains('\0') {
            return Some(format!("`path` is an absolute path, and {:?} is not", self.path));
        }
        if !named(&self.name) {
            return Some(format!("`name` is lowercase letters and digits in runs joined by one `-`, beginning with a letter, at most 64 characters, and {:?} is not", self.name));
        }
        None
    }
}

/// Where the scaffolds are: [`SCAFFOLDS`], or what
/// [`SCAFFOLDS_VARIABLE`] names.
fn scaffolds() -> PathBuf {
    std::env::var_os(SCAFFOLDS_VARIABLE).filter(|named| !named.is_empty()).map_or_else(|| PathBuf::from(SCAFFOLDS), PathBuf::from)
}

/// Copy the scaffold at `from` to `to`, every `old` in its text
/// written as `new`, and answer the files copied, each by its path
/// beneath `to`, in order. The rules:
///
/// 1. `to` is not there, or is an empty directory. Anything else is
///    refused, and nothing is written.
/// 2. Every file and every directory of the scaffold is copied, but a
///    `target` at its top, which is what a build leaves and no part of
///    a project. A link is not followed, and is not copied.
/// 3. A file that is text has every `old` in it replaced with `new`.
///    A file that is not is copied as it is.
fn copy(from: &Path, to: &Path, old: &str, new: &str) -> Result<Vec<String>, String> {
    let failed = |what: &str, path: &Path, error: std::io::Error| format!("{what} {} failed: {error}", path.display());
    // Rule 1.
    match std::fs::read_dir(to) {
        Ok(mut entries) => {
            if entries.next().is_some() {
                return Err(format!("{} is a directory that is not empty, and nothing is written over", to.display()));
            }
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("{} is there, and is no directory that can be read: {error}", to.display())),
    }
    std::fs::create_dir_all(to).map_err(|error| failed("making", to, error))?;
    let mut files = Vec::new();
    // Directories still to copy, each by its path beneath the scaffold.
    let mut pending = vec![PathBuf::new()];
    while let Some(beneath) = pending.pop() {
        let mut entries: Vec<_> = std::fs::read_dir(from.join(&beneath)).map_err(|error| failed("reading", &from.join(&beneath), error))?.flatten().collect();
        entries.sort_by_key(std::fs::DirEntry::file_name);
        for entry in entries {
            let (source, relative) = (entry.path(), beneath.join(entry.file_name()));
            let destination = to.join(&relative);
            let kind = entry.file_type().map_err(|error| failed("reading", &source, error))?;
            if kind.is_dir() {
                // Rule 2.
                if beneath.as_os_str().is_empty() && entry.file_name() == "target" {
                    continue;
                }
                std::fs::create_dir_all(&destination).map_err(|error| failed("making", &destination, error))?;
                pending.push(relative);
            } else if kind.is_file() {
                std::fs::copy(&source, &destination).map_err(|error| failed("copying", &source, error))?;
                // Rule 3.
                if let Ok(text) = std::fs::read_to_string(&source)
                    && text.contains(old)
                {
                    std::fs::write(&destination, text.replace(old, new)).map_err(|error| failed("writing", &destination, error))?;
                }
                files.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    files.sort();
    Ok(files)
}

/// `deploy_scaffold`: the project, at `path`, as `name`.
///
/// It answers `path`, `name`, `language`, `type` and `files`: every
/// file of the project, by its path beneath `path`.
pub async fn deploy(parameters: Deploy) -> Result<Value, String> {
    if let Some(why) = parameters.refused() {
        return Err(why);
    }
    let (language, r#type) = (parameters.language.name(), parameters.r#type.name());
    let from = scaffolds().join(language).join(r#type);
    if !from.is_dir() {
        return Err(format!("the sandbox has no scaffold of {type} in {language}", r#type = r#type));
    }
    let (to, old, new) = (PathBuf::from(&parameters.path), parameters.r#type.scaffold(), parameters.name.clone());
    let files = tokio::task::spawn_blocking(move || copy(&from, &to, old, &new)).await.map_err(|error| format!("the scaffold could not be deployed: {error}"))??;
    Ok(json!({ "path": parameters.path, "name": parameters.name, "language": language, "type": r#type, "files": files }))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A scaffold of this repository's, by its folder.
    fn scaffold(folder: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join(folder)
    }

    /// A directory of a test's own, not there yet.
    fn fresh(name: &str) -> PathBuf {
        let directory = std::env::temp_dir().join(format!("developer-sandbox-scaffold-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&directory);
        directory
    }

    #[test]
    fn what_a_name_may_be() {
        for name in ["my-tool", "a", "tool2", "a-b-c9"] {
            assert!(named(name), "{name}");
        }
        for name in ["", "My-Tool", "my_tool", "-tool", "tool-", "my--tool", "2tool", "my tool", &"a".repeat(65)] {
            assert!(!named(name), "{name}");
        }
    }

    #[test]
    fn the_parameters_are_read() {
        let deploy: Deploy = serde_json::from_value(json!({ "language": "rust", "type": "tool", "path": "/work/my-tool", "name": "my-tool" })).expect("the parameters decode");
        assert_eq!((deploy.language, deploy.r#type), (Language::Rust, Type::Tool));
        assert_eq!(deploy.refused(), None);
        assert!(serde_json::from_value::<Deploy>(json!({ "language": "go", "type": "tool", "path": "/work", "name": "x" })).is_err());
        assert!(serde_json::from_value::<Deploy>(json!({ "language": "rust", "type": "standalone_tool", "path": "/work", "name": "x" })).is_err());
        let relative: Deploy = serde_json::from_value(json!({ "language": "rust", "type": "agent", "path": "work", "name": "x" })).expect("the parameters decode");
        assert!(relative.refused().is_some());
    }

    #[test]
    fn each_scaffold_is_copied_whole_and_renamed() {
        for (folder, r#type) in [("Scaffold-Tool-Rust", Type::Tool), ("Scaffold-Agent-Rust", Type::Agent)] {
            let to = fresh(folder);
            let files = copy(&scaffold(folder), &to, r#type.scaffold(), "my-project").expect("the scaffold is copied");
            // The whole project, and nothing a build left.
            for file in [".diverge/DIVERGE.md", ".gitattributes", ".gitignore", "Cargo.lock", "Cargo.toml", "Containerfile", "README.md", "src/main.rs"] {
                assert!(files.iter().any(|copied| copied == file), "{folder}: {file} is missing from {files:?}");
            }
            assert!(!files.iter().any(|file| file.starts_with("target/")), "{folder}");
            // The name, everywhere the scaffold's was.
            for file in &files {
                if let Ok(text) = std::fs::read_to_string(to.join(file)) {
                    assert!(!text.contains(r#type.scaffold()), "{folder}: {file} still says {}", r#type.scaffold());
                }
            }
            let read = |file: &str| std::fs::read_to_string(to.join(file)).expect("the file is text");
            assert!(read("Cargo.toml").contains("name = \"my-project\""));
            assert!(read("Cargo.lock").contains("name = \"my-project\""));
            assert!(read("src/main.rs").contains("const NAME: &str = \"my-project\";"));
            assert!(read(".diverge/DIVERGE.md").contains("\"name\": \"my-project\""));
            assert!(read("Containerfile").contains("ENTRYPOINT [\"/usr/local/bin/my-project\"]"));
            // Nothing is written over.
            assert!(copy(&scaffold(folder), &to, r#type.scaffold(), "another").is_err());
            assert!(read("Cargo.toml").contains("name = \"my-project\""));
            std::fs::remove_dir_all(&to).expect("the directory is removed");
        }
    }

    #[test]
    fn an_empty_directory_is_deployed_into() {
        let to = fresh("empty");
        std::fs::create_dir_all(&to).expect("the directory is made");
        assert!(copy(&scaffold("Scaffold-Tool-Rust"), &to, "scaffold-tool", "my-tool").is_ok());
        std::fs::remove_dir_all(&to).expect("the directory is removed");
    }
}
