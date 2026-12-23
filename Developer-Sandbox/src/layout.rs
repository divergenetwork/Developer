//! An image out of `buildah`'s storage, as a civilization's push is answered
//! from it: an OCI image layout, the directory `buildah push … oci:`
//! writes.
//!
//! A layout is `index.json`, which names the image's manifest, and
//! `blobs/<algorithm>/<hex>`, one file for the manifest, one for the
//! config and one for each layer. [`Layout`] reads the first two whole
//! and serves the rest from their files.

use std::path::{Path, PathBuf};
use std::pin::Pin;

use bytes::Bytes;
use diverge_sdk::provider::client::{Manifest, OciStore};
use diverge_sdk::shared::containers::oci::prove::proof::Prover;
use diverge_sdk::shared::containers::oci::prove::request::Request;
use diverge_sdk::shared::containers::request::Image;
use futures_util::Stream;
use serde_json::Value;
use tokio::io::AsyncReadExt as _;

/// What a manifest that names no media type is served as.
const OCI_MANIFEST: &str = "application/vnd.oci.image.manifest.v1+json";

/// What a config that names no media type is served as.
const OCI_CONFIG: &str = "application/vnd.oci.image.config.v1+json";

/// How much of a blob is read, and sent, at a time.
const PIECE: usize = 1024 * 1024;

/// One image in a layout: its manifest and its config, read, and where
/// its layers are.
#[derive(Debug)]
pub struct Layout {
    /// The layout's directory.
    directory: PathBuf,
    /// The manifest's digest: the image's.
    digest: String,
    /// The manifest's media type.
    media_type: String,
    /// The manifest, verbatim.
    manifest: Bytes,
    /// The config's digest.
    config_digest: String,
    /// The config's media type.
    config_media_type: String,
    /// The config, verbatim.
    config: Bytes,
    /// Each layer's digest, in the manifest's order.
    layers: Vec<String>,
    /// The platform the config states: see [`Layout::platform`].
    platform: String,
}

/// The hexadecimal part of `digest`, where it is `sha256:` and 64
/// lowercase hexadecimal characters: the only digests a layout written
/// here has, and so the only file names read.
fn hex(digest: &str) -> Option<&str> {
    let hex = digest.strip_prefix("sha256:")?;
    (hex.len() == 64 && hex.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))).then_some(hex)
}

/// The file of the blob `digest` names in the layout at `directory`.
fn file(directory: &Path, digest: &str) -> Option<PathBuf> {
    Some(directory.join("blobs").join("sha256").join(hex(digest)?))
}

/// A descriptor's digest and, where it states one, its media type.
fn descriptor(value: &Value, what: &str) -> Result<(String, Option<String>), String> {
    let digest = value.get("digest").and_then(Value::as_str).filter(|digest| hex(digest).is_some()).ok_or_else(|| format!("{what} names no sha256 digest"))?;
    Ok((digest.to_string(), value.get("mediaType").and_then(Value::as_str).map(str::to_string)))
}

impl Layout {
    /// The image in the layout at `directory`. The rules:
    ///
    /// 1. `index.json` names exactly one manifest: the image.
    /// 2. That manifest is an image's, with a config and layers. An
    ///    index, which is an image of several platforms, is refused.
    /// 3. The config states an `os` and an `architecture`.
    pub async fn read(directory: &Path) -> Result<Layout, String> {
        let read = |path: PathBuf| async move { tokio::fs::read(&path).await.map_err(|error| format!("{} could not be read: {error}", path.display())) };
        let json = |bytes: &[u8], what: &str| serde_json::from_slice::<Value>(bytes).map_err(|error| format!("{what} is not JSON: {error}"));
        // Rule 1.
        let index = json(&read(directory.join("index.json")).await?, "the layout's index.json")?;
        let [named] = index.get("manifests").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default() else {
            return Err("the layout's index.json does not name exactly one manifest".to_string());
        };
        let (digest, stated) = descriptor(named, "the layout's index.json")?;
        let manifest = read(file(directory, &digest).ok_or("the manifest has no file")?).await?;
        let parsed = json(&manifest, "the manifest")?;
        // Rule 2.
        if parsed.get("manifests").is_some() {
            return Err("the image is an index, of several platforms, and one image of one platform is what is pushed".to_string());
        }
        let media_type = stated.or_else(|| parsed.get("mediaType").and_then(Value::as_str).map(str::to_string)).unwrap_or_else(|| OCI_MANIFEST.to_string());
        let (config_digest, config_media_type) = descriptor(parsed.get("config").ok_or("the manifest names no config")?, "the manifest's config")?;
        let layers = parsed
            .get("layers")
            .and_then(Value::as_array)
            .ok_or("the manifest names no layers")?
            .iter()
            .map(|layer| descriptor(layer, "a layer of the manifest").map(|(digest, _)| digest))
            .collect::<Result<Vec<_>, _>>()?;
        let config = read(file(directory, &config_digest).ok_or("the config has no file")?).await?;
        // Rule 3.
        let stated = json(&config, "the config")?;
        let member = |name: &str| stated.get(name).and_then(Value::as_str);
        let (Some(os), Some(architecture)) = (member("os"), member("architecture")) else {
            return Err("the image's config states no os or no architecture".to_string());
        };
        let platform = diverge_sdk::shared::platform::of(os, architecture, member("variant"));
        Ok(Layout {
            directory: directory.to_path_buf(),
            digest,
            media_type,
            manifest: Bytes::from(manifest),
            config_digest,
            config_media_type: config_media_type.unwrap_or_else(|| OCI_CONFIG.to_string()),
            config: Bytes::from(config),
            layers,
            platform,
        })
    }

    /// The image's digest: its manifest's, as the layout holds it.
    pub fn digest(&self) -> &str {
        &self.digest
    }

    /// The one platform the image is for, as a provider reads it from
    /// the same config: `os/architecture`, with `/variant` where the
    /// config states one.
    pub fn platform(&self) -> &str {
        &self.platform
    }

    /// How many bytes the config or a layer is, by its digest. `None`
    /// for any other digest, and for one whose file cannot be asked.
    pub async fn size_of(&self, digest: &str) -> Option<u64> {
        tokio::fs::metadata(self.blob_file(digest)?).await.ok().map(|file| file.len())
    }

    /// The file of the config or of a layer, by its digest. `None` for
    /// any other digest: nothing but the image's own blobs is served.
    fn blob_file(&self, digest: &str) -> Option<PathBuf> {
        (digest == self.config_digest || self.layers.iter().any(|layer| layer == digest)).then(|| file(&self.directory, digest)).flatten()
    }
}

/// A file's bytes, piece by piece, to its end. A file that cannot be
/// read further ends short, which a provider finds by the blob's size
/// and digest.
fn pieces(file: tokio::fs::File) -> impl Stream<Item = Bytes> + Send {
    futures_util::stream::unfold(file, |mut file| async move {
        let mut piece = vec![0u8; PIECE];
        match file.read(&mut piece).await {
            Ok(0) | Err(_) => None,
            Ok(read) => {
                piece.truncate(read);
                Some((Bytes::from(piece), file))
            }
        }
    })
}

/// The image, as the provider a push goes to asks for it. Every ask
/// is about the push's image: one of another digest is not held.
impl OciStore for Layout {
    type Blob = Pin<Box<dyn Stream<Item = Bytes> + Send>>;

    async fn holds(&self, image: &Image) -> Option<String> {
        (image.digest == self.digest).then(|| crate::NAME.to_string())
    }

    /// The manifest, or the config: a provider asks for the config of
    /// an image of one platform as it asks for a manifest, to read the
    /// platform from it.
    async fn manifest(&self, image: &Image, digest: &str) -> Option<Manifest> {
        if image.digest != self.digest {
            return None;
        }
        if digest == self.digest {
            Some(Manifest { media_type: self.media_type.clone(), body: self.manifest.clone() })
        } else if digest == self.config_digest {
            Some(Manifest { media_type: self.config_media_type.clone(), body: self.config.clone() })
        } else {
            None
        }
    }

    async fn blob(&self, image: &Image, digest: &str) -> Option<Self::Blob> {
        if image.digest != self.digest {
            return None;
        }
        let file = tokio::fs::File::open(self.blob_file(digest)?).await.ok()?;
        Some(Box::pin(pieces(file)))
    }

    /// The proof over the manifest, the config, and every layer in
    /// order. The image is no index, so an ask that names a platform
    /// names no image here.
    async fn prove(&self, image: &Image, request: &Request) -> Option<[u8; 32]> {
        if image.digest != self.digest || request.platform.is_some() {
            return None;
        }
        let mut prover = Prover::new(&request.nonce);
        prover.update(&self.manifest);
        prover.update(&self.config);
        let mut piece = vec![0u8; PIECE];
        for layer in &self.layers {
            let mut file = tokio::fs::File::open(file(&self.directory, layer)?).await.ok()?;
            loop {
                match file.read(&mut piece).await {
                    Ok(0) => break,
                    Ok(read) => prover.update(&piece[..read]),
                    Err(_) => return None,
                }
            }
        }
        Some(prover.finish())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use futures_util::StreamExt as _;
    use serde_json::json;

    use super::*;

    /// A digest for a test: `number`, written 32 times. Nothing here
    /// checks a blob against its digest, as a provider does, so a
    /// test's digests only have to agree with its file names.
    pub(crate) fn named(number: u8) -> String {
        format!("sha256:{}", format!("{number:02x}").repeat(32))
    }

    /// A layout of one image with two layers, in a directory of its
    /// own, and the image's digest.
    pub(crate) fn written(config: &Value, name: &str) -> (PathBuf, String) {
        let directory = std::env::temp_dir().join(format!("developer-sandbox-layout-test-{}-{name}", std::process::id()));
        let blobs = directory.join("blobs").join("sha256");
        std::fs::create_dir_all(&blobs).expect("the directory is made");
        let write = |digest: &str, bytes: &[u8]| std::fs::write(blobs.join(hex(digest).expect("a digest")), bytes).expect("the blob is written");
        let (manifest, config_digest, first, second) = (named(1), named(2), named(3), named(4));
        write(&config_digest, &serde_json::to_vec(config).expect("JSON"));
        write(&first, b"first layer");
        write(&second, &vec![7u8; PIECE + 5]);
        let body = json!({
            "schemaVersion": 2,
            "config": { "mediaType": OCI_CONFIG, "digest": config_digest, "size": 1 },
            "layers": [{ "digest": first, "size": 11 }, { "digest": second, "size": PIECE + 5 }],
        });
        write(&manifest, &serde_json::to_vec(&body).expect("JSON"));
        let index = json!({ "schemaVersion": 2, "manifests": [{ "mediaType": OCI_MANIFEST, "digest": manifest, "size": 1 }] });
        std::fs::write(directory.join("index.json"), serde_json::to_vec(&index).expect("JSON")).expect("the index is written");
        (directory, manifest)
    }

    #[tokio::test]
    async fn an_image_is_read_and_served() {
        let (directory, digest) = written(&json!({ "os": "linux", "architecture": "arm64", "variant": "v8" }), "served");
        let layout = Layout::read(&directory).await.expect("the layout is read");
        assert_eq!(layout.digest(), digest);
        assert_eq!(layout.platform(), "linux/arm64/v8");
        let image = Image { digest: digest.clone(), references: Vec::new() };
        // The manifest and the config are answered as manifests.
        assert_eq!(layout.manifest(&image, &digest).await.expect("the manifest").media_type, OCI_MANIFEST);
        assert_eq!(layout.manifest(&image, &named(2)).await.expect("the config").media_type, OCI_CONFIG);
        assert!(layout.manifest(&image, &named(3)).await.is_none());
        // A layer is answered whole, in pieces.
        let pieces: Vec<Bytes> = layout.blob(&image, &named(4)).await.expect("the layer").collect().await;
        assert_eq!(pieces.iter().map(Bytes::len).sum::<usize>(), PIECE + 5);
        assert!(pieces.len() >= 2);
        // Nothing but the image's own blobs, and nothing of another image.
        assert_eq!((layout.size_of(&named(3)).await, layout.size_of(&named(4)).await, layout.size_of(&named(9)).await), (Some(11), Some(PIECE as u64 + 5), None));
        assert!(layout.blob(&image, &named(9)).await.is_none());
        assert!(layout.blob(&image, "sha256:../../index.json").await.is_none());
        let other = Image { digest: named(9), references: Vec::new() };
        assert!(layout.manifest(&other, &digest).await.is_none());
        assert!(layout.holds(&other).await.is_none());
        // The proof is over the manifest, the config and the layers in order.
        let nonce = [5u8; 32];
        let mut prover = Prover::new(&nonce);
        prover.update(&layout.manifest);
        prover.update(&layout.config);
        prover.update(b"first layer");
        prover.update(&vec![7u8; PIECE + 5]);
        assert_eq!(layout.prove(&image, &Request { platform: None, nonce }).await, Some(prover.finish()));
        assert!(layout.prove(&image, &Request { platform: Some(named(1)), nonce }).await.is_none());
        std::fs::remove_dir_all(&directory).expect("the directory is removed");
    }

    #[tokio::test]
    async fn a_config_with_no_platform_is_refused() {
        let (directory, _) = written(&json!({ "os": "linux" }), "no-platform");
        assert!(Layout::read(&directory).await.is_err());
        std::fs::remove_dir_all(&directory).expect("the directory is removed");
    }

    #[test]
    fn only_a_sha256_digest_names_a_file() {
        assert!(hex(&named(1)).is_some());
        assert!(hex("sha256:abc").is_none());
        assert!(hex(&format!("sha512:{}", "0".repeat(64))).is_none());
        assert!(hex(&format!("sha256:{}", "G".repeat(64))).is_none());
        assert!(hex("sha256:../../../../../../../../../../../../../../../../../../../../../x").is_none());
    }
}
