//! Where the sandbox keeps what is its own: one folder,
//! `/.diverge/sandbox`.
//!
//! `/.diverge` is the folder at the root of every Diverge image that
//! is the harness's: the image's `DIVERGE.md` is there, and the
//! provider mounts the container proxy into it. Everything the
//! sandbox ships with and everything it makes for itself is kept
//! beneath it, in a folder of the sandbox's own, so that nothing of
//! the sandbox's is scattered about the filesystem an agent works in,
//! and nothing here can take a name Diverge uses in `/.diverge`.
//!
//! ```text
//! /.diverge/sandbox/
//!   scaffolds/<language>/<type>   the scaffolds, shipped in the image
//!   buildah/storage.conf          where buildah is told to keep the three below
//!   buildah/storage               its images, and the layers a build reuses
//!   buildah/run                   its working state
//!   buildah/cache                 its temporary files, and what
//!                                 `RUN --mount=type=cache` steps keep
//!   steps/                        the `RUN` steps that are running
//!   tmp/                          an image's id as it is built, and
//!                                 the copy of an image a push sends
//!   builds.json                   the record of what was built here
//!   bash/                         the files of a command that is running, and the
//!                                 whole output of one whose answer was cut
//!   gh/                           gh's own files: the GitHub accounts it is signed in as
//!   git/config                    git's global configuration
//! ```
//!
//! A project an agent works on has a `.diverge` folder too, inside the
//! project: its own image's document. That is another folder, and
//! nothing here touches it.

/// The sandbox's own folder.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const SANDBOX: &str = "/.diverge/sandbox";

/// The `RUN` steps running, each a folder: see [`runtime`](crate::runtime).
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub const STEPS: &str = "/.diverge/sandbox/steps";

/// The scaffolds: `<language>/<type>` beneath it.
pub const SCAFFOLDS: &str = "/.diverge/sandbox/scaffolds";

/// `buildah`'s storage: what the image's `storage.conf` names as its
/// `graphroot`. Where it keeps its images and layers when it does not
/// say.
pub const STORAGE: &str = "/.diverge/sandbox/buildah/storage";

/// `buildah`'s temporary directory, which it is run with as `TMPDIR`.
/// What `RUN --mount=type=cache` steps keep is in `buildah-cache-<uid>`
/// beneath it.
pub const BUILDAH_TMP: &str = "/.diverge/sandbox/buildah/cache";

/// The sandbox's own temporary files.
pub const TMP: &str = "/.diverge/sandbox/tmp";

/// The record of builds.
pub const RECORD: &str = "/.diverge/sandbox/builds.json";

/// The `bash` tool's files: what a running command records as it
/// ends, and the whole output of a command whose answer was cut.
pub const BASH: &str = "/.diverge/sandbox/bash";

/// The directory a command runs in where none is kept: the image's
/// working directory, which is the agent's to work in, and no part of
/// the sandbox's own folder.
pub const WORK: &str = "/work";

/// `gh`'s own folder: what the image names as `GH_CONFIG_DIR`, so
/// that a command an agent runs finds the same accounts. The accounts
/// are in `hosts.yml` in it.
pub const GH: &str = "/.diverge/sandbox/gh";

/// `git`'s global configuration: what the image names as
/// `GIT_CONFIG_GLOBAL`, and ships.
pub const GIT_CONFIG: &str = "/.diverge/sandbox/git/config";

#[cfg(test)]
mod tests {
    use super::*;

    /// The image's `storage.conf` and this module say the same.
    #[test]
    fn buildah_is_told_the_storage_this_program_measures() {
        let conf = include_str!("../.diverge/sandbox/buildah/storage.conf");
        assert!(conf.contains(&format!("graphroot = \"{STORAGE}\"")), "{conf}");
        assert!(conf.contains("runroot = \"/.diverge/sandbox/buildah/run\""), "{conf}");
        assert!(conf.contains("driver = \"vfs\""), "{conf}");
    }

    /// The image tells `buildah` to run a step by this program, under the
    /// name it knows itself by as that.
    #[test]
    fn buildah_is_told_what_runs_a_step() {
        let containerfile = include_str!("../Containerfile").replace('\r', "");
        let called = crate::runtime::CALLED;
        for line in [format!("RUN ln -s developer-sandbox /usr/local/bin/{called}\n"), format!("ENV BUILDAH_RUNTIME=/usr/local/bin/{called}\n"), "ENV BUILDAH_ISOLATION=oci\n".to_string()] {
            assert!(containerfile.contains(&line), "{line}");
        }
    }

    /// The image tells `gh` and `git` the files this program writes,
    /// and ships git's with `gh` as what signs it in to GitHub.
    #[test]
    fn gh_and_git_are_told_the_files_this_program_writes() {
        let containerfile = include_str!("../Containerfile").replace('\r', "");
        assert!(containerfile.contains(&format!("ENV GH_CONFIG_DIR={GH}\n")), "{containerfile}");
        assert!(containerfile.contains(&format!("ENV GIT_CONFIG_GLOBAL={GIT_CONFIG}\n")), "{containerfile}");
        // And the directory a command runs in is the image's own.
        assert!(containerfile.contains(&format!("WORKDIR {WORK}\n")), "{containerfile}");
        assert!(!WORK.starts_with("/.diverge"));
        let config = include_str!("../.diverge/sandbox/git/config");
        for host in ["https://github.com", "https://gist.github.com"] {
            assert!(config.contains(&format!("[credential \"{host}\"]")), "{config}");
        }
        assert_eq!(config.matches("helper = !gh auth git-credential").count(), 2, "{config}");
    }

    #[test]
    fn everything_is_beneath_the_one_folder() {
        for path in [SCAFFOLDS, STORAGE, BUILDAH_TMP, STEPS, TMP, RECORD, BASH, GH, GIT_CONFIG] {
            assert!(path.starts_with(&format!("{SANDBOX}/")), "{path}");
        }
    }
}
