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
//!   tmp/                          an image's id as it is built, and
//!                                 the copy of an image a push sends
//!   builds.json                   the record of what was built here
//! ```
//!
//! A project an agent works on has a `.diverge` folder too, inside the
//! project: its own image's document. That is another folder, and
//! nothing here touches it.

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

    #[test]
    fn everything_is_beneath_the_one_folder() {
        for path in [SCAFFOLDS, STORAGE, BUILDAH_TMP, TMP, RECORD] {
            assert!(path.starts_with("/.diverge/sandbox/"), "{path}");
        }
    }
}
