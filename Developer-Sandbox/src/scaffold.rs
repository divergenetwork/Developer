//! `deploy_scaffold`: a project that works as it is, unpacked where
//! the agent says.
//!
//! The sandbox's image carries one scaffold for each language and
//! type, each a whole project: its source, its `Containerfile`, its
//! `.diverge/DIVERGE.md`, its lockfile. A deployment is the contents
//! of one, put into a directory: no folder is made for them.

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
    /// The directory the project's files go into, as an absolute path
    /// in the sandbox: the project's `Cargo.toml` is then at
    /// `<path>/Cargo.toml`. A directory that is not there is made. One
    /// that is there may hold other files, and none of the project's:
    /// nothing is ever written over.
    pub path: String,
}

impl Deploy {
    /// What is wrong with the parameters as they are written.
    fn refused(&self) -> Option<String> {
        if !self.path.starts_with('/') || self.path.contains('\0') {
            return Some(format!("`path` is an absolute path, and {:?} is not", self.path));
        }
        None
    }
}

/// Where the scaffolds are: [`SCAFFOLDS`], or what
/// [`SCAFFOLDS_VARIABLE`] names.
fn scaffolds() -> PathBuf {
    std::env::var_os(SCAFFOLDS_VARIABLE).filter(|named| !named.is_empty()).map_or_else(|| PathBuf::from(SCAFFOLDS), PathBuf::from)
}

/// Unpack the scaffold at `from` into `to`, and answer the files put
/// there, each by its path beneath `to`, in order. The rules:
///
/// 1. Every file and every directory of the scaffold is unpacked, but
///    a `target` at its top, which is what a build leaves and no part
///    of a project. A link is not followed, and is not unpacked.
/// 2. They go into `to` itself: no folder is made for them. `to` is
///    made where it is not there.
/// 3. Nothing is written over. Where anything is already at the path
///    of one of the scaffold's files, the whole is refused, naming
///    them, and nothing is written. What else `to` holds is left as
///    it is.
fn unpack(from: &Path, to: &Path) -> Result<Vec<String>, String> {
    let failed = |what: &str, path: &Path, error: std::io::Error| format!("{what} {} failed: {error}", path.display());
    // Rule 1: the scaffold's files, each by its path beneath it.
    let mut files: Vec<PathBuf> = Vec::new();
    let mut pending = vec![PathBuf::new()];
    while let Some(beneath) = pending.pop() {
        for entry in std::fs::read_dir(from.join(&beneath)).map_err(|error| failed("reading", &from.join(&beneath), error))?.flatten() {
            let relative = beneath.join(entry.file_name());
            let kind = entry.file_type().map_err(|error| failed("reading", &entry.path(), error))?;
            if kind.is_dir() {
                if !(beneath.as_os_str().is_empty() && entry.file_name() == "target") {
                    pending.push(relative);
                }
            } else if kind.is_file() {
                files.push(relative);
            }
        }
    }
    files.sort();
    let named = |file: &Path| file.to_string_lossy().replace('\\', "/");
    // Rule 3, before anything is written.
    let there: Vec<String> = files.iter().filter(|file| std::fs::symlink_metadata(to.join(file)).is_ok()).map(|file| named(file)).collect();
    if !there.is_empty() {
        return Err(format!("{} already holds {}, and nothing is written over", to.display(), there.join(", ")));
    }
    // Rule 2.
    for file in &files {
        let destination = to.join(file);
        if let Some(directory) = destination.parent() {
            std::fs::create_dir_all(directory).map_err(|error| failed("making", directory, error))?;
        }
        std::fs::copy(from.join(file), &destination).map_err(|error| failed("copying", &from.join(file), error))?;
    }
    Ok(files.iter().map(|file| named(file)).collect())
}

/// `deploy_scaffold`: the project's files, in `path`.
///
/// It answers `path`, `language`, `type` and `files`: every file of
/// the project, by its path beneath `path`.
pub async fn deploy(parameters: Deploy) -> Result<Value, String> {
    if let Some(why) = parameters.refused() {
        return Err(why);
    }
    let (language, r#type) = (parameters.language.name(), parameters.r#type.name());
    let from = scaffolds().join(language).join(r#type);
    if !from.is_dir() {
        return Err(format!("the sandbox has no scaffold of {type} in {language}", r#type = r#type));
    }
    let to = PathBuf::from(&parameters.path);
    let files = tokio::task::spawn_blocking(move || unpack(&from, &to)).await.map_err(|error| format!("the scaffold could not be deployed: {error}"))??;
    Ok(json!({ "path": parameters.path, "language": language, "type": r#type, "files": files }))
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
    fn the_parameters_are_read() {
        let deploy: Deploy = serde_json::from_value(json!({ "language": "rust", "type": "tool", "path": "/work/my-tool" })).expect("the parameters decode");
        assert_eq!((deploy.language, deploy.r#type), (Language::Rust, Type::Tool));
        assert_eq!(deploy.refused(), None);
        assert!(serde_json::from_value::<Deploy>(json!({ "language": "go", "type": "tool", "path": "/work" })).is_err());
        assert!(serde_json::from_value::<Deploy>(json!({ "language": "rust", "type": "standalone_tool", "path": "/work" })).is_err());
        assert!(serde_json::from_value::<Deploy>(json!({ "language": "rust", "type": "tool", "path": "/work", "name": "my-tool" })).is_err());
        let relative: Deploy = serde_json::from_value(json!({ "language": "rust", "type": "agent", "path": "work" })).expect("the parameters decode");
        assert!(relative.refused().is_some());
    }

    #[test]
    fn each_scaffold_is_unpacked_whole_into_the_path() {
        for folder in ["Scaffold-Tool-Rust", "Scaffold-Agent-Rust"] {
            let to = fresh(folder);
            let files = unpack(&scaffold(folder), &to).expect("the scaffold is unpacked");
            // The whole project, in the path itself, and nothing a build left.
            for file in [".diverge/DIVERGE.md", ".gitattributes", ".github/workflows/release.yml", ".github/actions/sign-in/action.yml", ".github/scripts/diverge_version.py", ".gitignore", "Cargo.lock", "Cargo.toml", "Containerfile", "README.md", "src/main.rs"] {
                assert!(files.iter().any(|unpacked| unpacked == file), "{folder}: {file} is missing from {files:?}");
                assert_eq!(std::fs::read(to.join(file)).expect("the file is there"), std::fs::read(scaffold(folder).join(file)).expect("the scaffold's file"), "{folder}: {file}");
            }
            assert!(!files.iter().any(|file| file.starts_with("target/")), "{folder}");
            std::fs::remove_dir_all(&to).expect("the directory is removed");
        }
    }

    #[test]
    fn a_directory_with_other_files_is_unpacked_into() {
        let to = fresh("other-files");
        std::fs::create_dir_all(to.join(".git")).expect("the directory is made");
        std::fs::write(to.join(".git").join("HEAD"), "ref: refs/heads/main\n").expect("a file is written");
        std::fs::write(to.join("NOTES.md"), "mine").expect("a file is written");
        assert!(unpack(&scaffold("Scaffold-Tool-Rust"), &to).is_ok());
        assert_eq!(std::fs::read_to_string(to.join("NOTES.md")).expect("the file is kept"), "mine");
        assert!(to.join("Cargo.toml").is_file());
        std::fs::remove_dir_all(&to).expect("the directory is removed");
    }

    #[test]
    fn nothing_is_written_over() {
        let to = fresh("written-over");
        std::fs::create_dir_all(&to).expect("the directory is made");
        std::fs::write(to.join("README.md"), "mine").expect("a file is written");
        let refused = unpack(&scaffold("Scaffold-Tool-Rust"), &to).expect_err("a file of the scaffold's is there");
        assert!(refused.contains("README.md"), "{refused}");
        // Nothing was written: not the file that was there, and no other.
        assert_eq!(std::fs::read_to_string(to.join("README.md")).expect("the file is kept"), "mine");
        assert!(!to.join("Cargo.toml").exists());
        std::fs::remove_dir_all(&to).expect("the directory is removed");
    }
}
