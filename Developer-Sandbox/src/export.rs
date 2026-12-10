//! An export: an image written out of `buildah`'s storage, for the
//! Developer tool to push.
//!
//! The Developer tool pushes an image built here, and the sandbox is
//! where its bytes are. So the sandbox writes the image out, as an OCI
//! image layout, and serves it from there over its API: see
//! [`api`](crate::api). The rules:
//!
//! 1. **An export is one image, written out once.** It is the image in
//!    `buildah`'s storage that has the digest named, in a directory of
//!    the export's own.
//! 2. **An export is held by its guard, and by nothing else.** While
//!    the [`Export`] lives the image can be asked for by the export's
//!    number. When it is dropped the directory is removed and the
//!    number names nothing, at once and whatever else is going on.
//! 3. **The guard is there before anything is written.** An export
//!    that is given up while `buildah` is still writing leaves no
//!    directory either: `buildah` is ended with the call that ran it,
//!    and the guard removes what it wrote.
//! 4. **Nothing of an export outlasts the container.** Its directory is
//!    among the sandbox's temporary files, which a container that
//!    stops takes with it.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::build::end;
use crate::layout::Layout;
use crate::{buildah, images};

/// Every export held now, each by its number.
#[derive(Debug, Default)]
pub struct Exports {
    held: Mutex<HashMap<u64, Arc<Layout>>>,
    /// The next export's number.
    next: AtomicU64,
}

/// One export, held: rule 2.
#[derive(Debug)]
pub struct Export {
    /// Its number, which the API names it by.
    id: u64,
    /// Where its image is written out.
    directory: PathBuf,
    exports: Arc<Exports>,
}

impl Exports {
    /// The exports. A lock a panic left is taken all the same: nothing
    /// here is left half done.
    fn held(&self) -> std::sync::MutexGuard<'_, HashMap<u64, Arc<Layout>>> {
        self.held.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The image of the export numbered `id`, while it is held.
    pub fn of(&self, id: u64) -> Option<Arc<Layout>> {
        self.held().get(&id).cloned()
    }

    /// A new export's guard, with a directory beneath `beneath` that no
    /// other export writes to: rule 3. Nothing is written yet.
    fn claim(self: &Arc<Self>, beneath: &Path) -> Export {
        let id = self.next.fetch_add(1, Ordering::Relaxed);
        Export { id, directory: beneath.join(format!("{}-{id}.oci", std::process::id())), exports: self.clone() }
    }
}

impl Export {
    /// The export's number.
    pub fn id(&self) -> u64 {
        self.id
    }

    /// The image is written out: it is asked for by the export's
    /// number from now.
    fn holds(&self, layout: Arc<Layout>) {
        self.exports.held().insert(self.id, layout);
    }
}

/// Rule 2.
impl Drop for Export {
    fn drop(&mut self) {
        self.exports.held().remove(&self.id);
        // A handful of files. One that was never written is not there
        // to remove.
        let _ = std::fs::remove_dir_all(&self.directory);
    }
}

/// What is wrong with `digest` as it is written, if anything: it is a
/// digest a build answered.
pub fn refused(digest: &str) -> Option<String> {
    let hex = digest.strip_prefix("sha256:").unwrap_or("");
    (hex.len() != 64 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit())).then(|| format!("`digest` is a digest a build answered, `sha256:` and 64 hexadecimal characters, and {digest:?} is not"))
}

/// The arguments `buildah` is run with to write the image `id` out as
/// an OCI image layout in `directory`.
///
/// `--disable-compression`: the layers are written as they are. In
/// `buildah`'s storage a layer is its files, and no archive of it is
/// kept, so compressing would be done again, for every layer, at
/// every export, and the image would be held under another digest than
/// the one a build answered.
pub(crate) fn arguments(id: &str, directory: &str) -> [String; 4] {
    ["push".to_string(), "--disable-compression".to_string(), id.to_string(), format!("oci:{directory}")]
}

/// Export the image that has `digest` in `buildah`'s storage: rule 1.
/// The answer is the guard that holds it, and the image as it was
/// written out, whose digest is read from what was written and is the
/// one named unless writing it out changed its manifest.
pub async fn open(exports: &Arc<Exports>, digest: &str) -> Result<(Export, Arc<Layout>), String> {
    if let Some(why) = refused(digest) {
        return Err(why);
    }
    tokio::fs::create_dir_all(crate::paths::TMP).await.map_err(|error| format!("the sandbox's temporary directory could not be made: {error}"))?;
    // Rule 3.
    let export = exports.claim(Path::new(crate::paths::TMP));
    let id = images::id_of(digest).await?;
    let said = buildah::say(&arguments(&id, &export.directory.to_string_lossy())).await?;
    if !said.success {
        return Err(format!("the image could not be written out of buildah's storage, {}:\n{}", said.status, end(&said.output())));
    }
    let layout = Arc::new(Layout::read(&export.directory).await.map_err(|why| format!("the image was written out, and could not be read back: {why}"))?);
    export.holds(layout.clone());
    Ok((export, layout))
}

#[cfg(test)]
pub(crate) mod tests {
    use serde_json::json;

    use super::*;

    /// An export held, of an image for `linux/amd64` written beneath
    /// `beneath`, as a test of another module has one.
    pub(crate) async fn held(exports: &Arc<Exports>, beneath: &Path, name: &str) -> Export {
        let export = exports.claim(beneath);
        let (written, _) = crate::layout::tests::written(&json!({ "os": "linux", "architecture": "amd64" }), name);
        std::fs::rename(&written, &export.directory).expect("the layout is moved");
        export.holds(Arc::new(Layout::read(&export.directory).await.expect("the layout is read")));
        export
    }

    #[test]
    fn the_arguments_of_an_export() {
        assert_eq!(arguments("5d1e", "/tmp/x.oci"), ["push", "--disable-compression", "5d1e", "oci:/tmp/x.oci"]);
        assert_eq!(refused(&format!("sha256:{}", "ab".repeat(32))), None);
        for digest in ["", "sha256:abc", "5d1e", &format!("sha512:{}", "0".repeat(64))] {
            assert!(refused(digest).is_some(), "{digest}");
        }
    }

    #[tokio::test]
    async fn an_export_is_held_by_its_guard_and_gone_with_it() {
        let beneath = std::env::temp_dir().join(format!("developer-sandbox-export-test-{}", std::process::id()));
        let exports = Arc::new(Exports::default());
        // Two exports have two numbers and two directories.
        let (first, second) = (exports.claim(&beneath), exports.claim(&beneath));
        assert_ne!(first.id(), second.id());
        assert_ne!(first.directory, second.directory);
        // Nothing is held until its image is written out.
        assert!(exports.of(first.id()).is_none());
        let (written, digest) = crate::layout::tests::written(&json!({ "os": "linux", "architecture": "amd64" }), "export");
        std::fs::create_dir_all(&beneath).expect("the directory is made");
        std::fs::rename(&written, &first.directory).expect("the layout is moved");
        first.holds(Arc::new(Layout::read(&first.directory).await.expect("the layout is read")));
        assert_eq!(exports.of(first.id()).expect("the export").digest(), digest);
        assert!(exports.of(second.id()).is_none());
        // Dropped: the number names nothing, and the directory is gone.
        let (id, directory) = (first.id(), first.directory.clone());
        drop(first);
        assert!(exports.of(id).is_none());
        assert!(!directory.exists());
        // One that was given up before anything was written leaves nothing, and is no error.
        drop(second);
        std::fs::remove_dir_all(&beneath).expect("the directory is removed");
    }
}
