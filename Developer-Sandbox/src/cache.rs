//! `image_cache_size` and `clear_image_cache`: what `buildah`
//! keeps between builds, measured and thrown away.
//!
//! The cache is two things, and both are `buildah`'s own:
//!
//! 1. **Its storage**: every image built or pulled, and every layer of
//!    them, which is the layer cache a build reuses.
//! 2. **Its cache mounts**: what the `RUN --mount=type=cache` steps of
//!    a Containerfile keep.
//!
//! The directories a build is handed as `mounts` are not the cache:
//! they are the agent's, and neither tool touches them.

use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{buildah, images};

/// Where `buildah` keeps its storage when it does not say.
const STORAGE: &str = "/var/lib/containers/storage";

/// Where `buildah` keeps its storage: the `GraphRoot` of the store it
/// states in `buildah info`.
async fn storage() -> PathBuf {
    let stated = match buildah::run(&["info"]).await {
        Ok(info) => serde_json::from_str::<Value>(&info).ok().and_then(|info| info.pointer("/store/GraphRoot").and_then(Value::as_str).map(str::to_string)),
        Err(_) => None,
    };
    PathBuf::from(stated.unwrap_or_else(|| STORAGE.to_string()))
}

/// Where `buildah` keeps its cache mounts: `buildah-cache-<uid>`, in
/// `TMPDIR` or else `/var/tmp`, the uid the one it runs as.
fn cache_mounts() -> PathBuf {
    #[cfg(unix)]
    let uid = {
        use std::os::unix::fs::MetadataExt as _;
        std::fs::metadata("/proc/self").map(|metadata| metadata.uid()).unwrap_or(0)
    };
    #[cfg(not(unix))]
    let uid = 0;
    let temporary = std::env::var_os("TMPDIR").filter(|directory| !directory.is_empty()).map_or_else(|| PathBuf::from("/var/tmp"), PathBuf::from);
    temporary.join(format!("buildah-cache-{uid}"))
}

/// The bytes one file takes on the disk.
fn taken(metadata: &std::fs::Metadata) -> u64 {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        metadata.blocks() * 512
    }
    #[cfg(not(unix))]
    {
        metadata.len()
    }
}

/// The bytes everything beneath `root` takes on the disk, `root`
/// included. No link is followed. What cannot be read, or is gone by
/// the time it is read, counts for nothing: a directory that does not
/// exist is `0`.
fn bytes(root: &Path) -> u64 {
    let mut total = 0;
    let mut pending = vec![root.to_path_buf()];
    while let Some(path) = pending.pop() {
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        total += taken(&metadata);
        if metadata.is_dir()
            && let Ok(entries) = std::fs::read_dir(&path)
        {
            pending.extend(entries.flatten().map(|entry| entry.path()));
        }
    }
    total
}

/// The cache's size: `storage_bytes`, `cache_mounts_bytes`, and
/// `total_bytes`, their sum.
async fn sizes() -> Result<Value, String> {
    let (storage, cache_mounts) = (storage().await, cache_mounts());
    let (storage_bytes, cache_mounts_bytes) = tokio::task::spawn_blocking(move || (bytes(&storage), bytes(&cache_mounts))).await.map_err(|error| format!("the cache could not be measured: {error}"))?;
    Ok(json!({ "storage_bytes": storage_bytes, "cache_mounts_bytes": cache_mounts_bytes, "total_bytes": storage_bytes + cache_mounts_bytes }))
}

/// `image_cache_size`: how many bytes the cache takes on the disk.
pub async fn size() -> Result<Value, String> {
    sizes().await
}

/// `clear_image_cache`: the cache, emptied. The rules:
///
/// 1. Every working container of `buildah`'s is removed, then every
///    image and every layer: the images built here go with them, and
///    the record of builds with those.
/// 2. Everything in the cache mounts is removed.
/// 3. The answer is the cache's size afterwards, and `freed_bytes`,
///    how much smaller that is than before.
pub async fn clear() -> Result<Value, String> {
    let before = sizes().await?;
    // Whatever removing the working containers leaves, removing the
    // images by force takes, and says what it could not.
    let _ = buildah::run(&["rm", "--all"]).await;
    buildah::run(&["rmi", "--all", "--force"]).await?;
    images::forget().await;
    let cache_mounts = cache_mounts();
    match tokio::fs::remove_dir_all(&cache_mounts).await {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(format!("the cache mounts in {} could not be removed: {error}", cache_mounts.display())),
    }
    let mut after = sizes().await?;
    let total = |sizes: &Value| sizes.get("total_bytes").and_then(Value::as_u64).unwrap_or(0);
    let freed = total(&before).saturating_sub(total(&after));
    if let Some(after) = after.as_object_mut() {
        after.insert("freed_bytes".to_string(), json!(freed));
    }
    Ok(after)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_directory_that_does_not_exist_takes_nothing() {
        assert_eq!(bytes(Path::new("/developer-sandbox/no/such/directory")), 0);
    }

    #[test]
    fn a_directory_takes_what_is_in_it() {
        let root = std::env::temp_dir().join(format!("developer-sandbox-cache-test-{}", std::process::id()));
        std::fs::create_dir_all(root.join("inner")).expect("the directory is made");
        std::fs::write(root.join("inner").join("file"), vec![1u8; 100_000]).expect("the file is written");
        let measured = bytes(&root);
        std::fs::remove_dir_all(&root).expect("the directory is removed");
        assert!(measured >= 100_000, "{measured}");
    }
}
