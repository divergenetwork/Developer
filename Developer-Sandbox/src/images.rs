//! `list_images`: the images in the sandbox, and which of them were
//! built here.
//!
//! Two things are read, and neither alone is the list:
//!
//! 1. **`buildah`'s storage** says which images there are: the ones
//!    built here, and the ones a build's `FROM` pulled.
//! 2. **The record of builds**, a file the sandbox keeps, says which
//!    of them a `build_image` made, and from which context. `buildah`
//!    keeps none of that.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use tokio::sync::Mutex;

use crate::buildah;
use crate::page::{self, Asked};
use crate::paths::RECORD;


/// One writer of the record at a time.
static WRITING: Mutex<()> = Mutex::const_new(());

/// An image in `buildah`'s storage, as `buildah images` lists it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    /// Its id: 64 hexadecimal characters, with no `sha256:`.
    pub id: String,
    /// Its digest, where `buildah` states one.
    pub digest: Option<String>,
    /// The names it has. One built here has none.
    pub names: Vec<String>,
    /// When it was made, in seconds since 1970, where stated.
    pub created: Option<i64>,
    /// Its size, in `buildah`'s words, where stated.
    pub size: Option<String>,
}

/// What `buildah images --json` wrote, read. No image at all is
/// written as `null`.
fn parse(text: &str) -> Result<Vec<Stored>, String> {
    let listed: Option<Vec<Value>> = serde_json::from_str(text).map_err(|error| format!("`buildah images` did not answer JSON: {error}"))?;
    Ok(listed
        .unwrap_or_default()
        .iter()
        .filter_map(|image| {
            let text = |name: &str| image.get(name).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string);
            let id = text("id")?;
            Some(Stored {
                id: id.trim_start_matches("sha256:").to_string(),
                digest: text("digest"),
                names: image.get("names").and_then(Value::as_array).map(|names| names.iter().filter_map(Value::as_str).map(str::to_string).collect()).unwrap_or_default(),
                created: image.get("created").and_then(Value::as_i64),
                size: text("size"),
            })
        })
        .collect())
}

/// The images in `buildah`'s storage. With `all`, the layers a build
/// keeps for its cache as well, which are images of no use alone.
pub async fn stored(all: bool) -> Result<Vec<Stored>, String> {
    let mut arguments = vec!["images", "--no-trunc", "--json"];
    if all {
        arguments.push("--all");
    }
    parse(&buildah::run(&arguments).await?)
}

/// The id of the image `digest` names in `buildah`'s storage.
pub async fn id_of(digest: &str) -> Result<String, String> {
    stored(true)
        .await?
        .into_iter()
        .find(|image| image.digest.as_deref() == Some(digest))
        .map(|image| image.id)
        .ok_or_else(|| format!("no image in the sandbox has the digest {digest}: `list_images` lists the ones there are"))
}

/// One build, as the record keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Built {
    /// The image's id.
    pub id: String,
    /// The image's digest in the sandbox.
    pub digest: String,
    /// The context it was built from.
    pub context: String,
    /// The Containerfile it was built from.
    pub containerfile: String,
    /// When the build ended, in seconds since 1970.
    pub built: u64,
}

impl Built {
    /// The build that has just made the image `id`.
    pub fn now(id: &str, digest: &str, context: &str, containerfile: &str) -> Built {
        let built = SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_secs()).unwrap_or(0);
        Built { id: id.trim_start_matches("sha256:").to_string(), digest: digest.to_string(), context: context.to_string(), containerfile: containerfile.to_string(), built }
    }
}

/// The record at `path`. One that is not there, or cannot be read, is
/// no builds.
async fn remembered(path: &Path) -> Vec<Built> {
    match tokio::fs::read(path).await {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_default(),
        Err(_) => Vec::new(),
    }
}

/// `build` put into the record at `path`, in place of what the record
/// said of the same image: a build that changes nothing makes the
/// image it made before. Written whole, to a file beside it, and
/// moved into its place.
async fn remember_at(path: &Path, build: Built) -> std::io::Result<()> {
    let _writing = WRITING.lock().await;
    let mut builds = remembered(path).await;
    builds.retain(|known| known.id != build.id);
    builds.push(build);
    if let Some(directory) = path.parent() {
        tokio::fs::create_dir_all(directory).await?;
    }
    let beside = PathBuf::from(format!("{}.writing", path.display()));
    tokio::fs::write(&beside, serde_json::to_vec(&builds).unwrap_or_default()).await?;
    tokio::fs::rename(&beside, path).await
}

/// `build`, put into the record. A record that cannot be written is
/// not the build's failure: the image is built, and `list_images` then
/// lists it with no context.
pub async fn remember(build: Built) {
    let _ = remember_at(Path::new(RECORD), build).await;
}

/// The build that made the image `digest` names, where the record has
/// one.
pub async fn built(digest: &str) -> Option<Built> {
    remembered(Path::new(RECORD)).await.into_iter().find(|build| build.digest == digest)
}

/// The record, thrown away: the cache was cleared, and every image
/// with it.
pub async fn forget() {
    let _writing = WRITING.lock().await;
    let _ = tokio::fs::remove_file(RECORD).await;
}

/// `list_images`' parameters.
#[derive(Debug, Default, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct List {
    /// List only the images after this one, by its `id`. The last
    /// `id` of one answer, to have the next page.
    #[serde(default)]
    pub after: Option<String>,
    /// List only the images before this one, by its `id`. Alone, it
    /// asks for the page that ends just before it.
    #[serde(default)]
    pub before: Option<String>,
    /// How many to answer at most. Absent, 50.
    #[serde(default)]
    pub count: Option<u64>,
}

/// The list, of the images `stored` and the builds `remembered`, the
/// newest first, and two made at one moment by `id`. The rules:
///
/// 1. Every image in storage is listed, and no build whose image is
///    gone from it.
/// 2. Each has its `digest`, which a push names it by; its `id`; and,
///    where `buildah` states them, `created` and `size`.
/// 3. An image built here has `context`, `containerfile` and `built`.
/// 4. Any other was pulled by a build's `FROM`, and has its `names`.
fn listed(stored: Vec<Stored>, remembered: &[Built]) -> Vec<Value> {
    let mut images: Vec<(i64, String, Value)> = stored
        .into_iter()
        .map(|image| {
            let build = remembered.iter().find(|build| build.id == image.id);
            let when = image.created.or(build.map(|build| build.built as i64)).unwrap_or(0);
            let mut entry = Map::new();
            entry.insert("digest".to_string(), json!(image.digest.or(build.map(|build| build.digest.clone()))));
            entry.insert("id".to_string(), json!(image.id));
            if let Some(created) = image.created {
                entry.insert("created".to_string(), json!(created));
            }
            if let Some(size) = image.size {
                entry.insert("size".to_string(), json!(size));
            }
            match build {
                // Rule 3.
                Some(build) => {
                    entry.insert("context".to_string(), json!(build.context));
                    entry.insert("containerfile".to_string(), json!(build.containerfile));
                    entry.insert("built".to_string(), json!(build.built));
                }
                // Rule 4.
                None => {
                    entry.insert("names".to_string(), json!(image.names));
                }
            }
            (when, image.id, Value::Object(entry))
        })
        .collect();
    images.sort_by(|one, other| other.0.cmp(&one.0).then_with(|| one.1.cmp(&other.1)));
    images.into_iter().map(|(_, _, image)| image).collect()
}

/// The page of `images` that is asked for, as `images`, with
/// `more_before` and `more_after`. `after` and `before` are the `id`
/// of an image in the list, with or without `sha256:`: one that names
/// none is refused, since the list is not in the order of its ids and
/// such a one stands nowhere in it.
fn paged(images: Vec<Value>, parameters: &List) -> Result<Value, String> {
    let asked = Asked { after: parameters.after.as_deref(), before: parameters.before.as_deref(), count: parameters.count };
    let (page, more_before, more_after) = page::cut(images, asked, |sorted, cursor| {
        let id = cursor.trim().trim_start_matches("sha256:");
        let at = sorted.iter().position(|image| image["id"] == id).ok_or_else(|| format!("no image in the sandbox has the id {id}: `after` and `before` are the `id` of an image `list_images` listed"))?;
        Ok((at, at + 1))
    })?;
    Ok(page::answered("images", page, more_before, more_after))
}

/// `list_images`: a page of the images in the sandbox.
pub async fn list(parameters: List) -> Result<Value, String> {
    let stored = stored(false).await?;
    paged(listed(stored, &remembered(Path::new(RECORD)).await), &parameters)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_buildah_lists_is_read() {
        assert_eq!(parse("null").expect("no images"), Vec::new());
        assert_eq!(parse("[]").expect("no images"), Vec::new());
        let text = r#"[
            {"id":"sha256:aa","names":["docker.io/library/alpine:latest"],"digest":"sha256:d1","createdat":"2 hours ago","size":"8.5 MB","created":100},
            {"id":"bb","names":null,"digest":"sha256:d2","created":200}
        ]"#;
        let images = parse(text).expect("two images");
        assert_eq!(images[0], Stored { id: "aa".to_string(), digest: Some("sha256:d1".to_string()), names: vec!["docker.io/library/alpine:latest".to_string()], created: Some(100), size: Some("8.5 MB".to_string()) });
        assert_eq!(images[1], Stored { id: "bb".to_string(), digest: Some("sha256:d2".to_string()), names: Vec::new(), created: Some(200), size: None });
        assert!(parse("not json").is_err());
    }

    #[test]
    fn the_list_is_storage_with_what_was_built() {
        let stored = vec![
            Stored { id: "aa".to_string(), digest: Some("sha256:d1".to_string()), names: vec!["alpine".to_string()], created: Some(100), size: None },
            Stored { id: "bb".to_string(), digest: Some("sha256:d2".to_string()), names: Vec::new(), created: Some(200), size: Some("9 MB".to_string()) },
        ];
        let remembered = vec![
            Built { id: "bb".to_string(), digest: "sha256:d2".to_string(), context: "/work/tool".to_string(), containerfile: "/work/tool/Containerfile".to_string(), built: 201 },
            Built { id: "gone".to_string(), digest: "sha256:d3".to_string(), context: "/work/old".to_string(), containerfile: "/work/old/Containerfile".to_string(), built: 50 },
        ];
        let images = listed(stored, &remembered);
        assert_eq!(
            images,
            vec![
                json!({ "digest": "sha256:d2", "id": "bb", "created": 200, "size": "9 MB", "context": "/work/tool", "containerfile": "/work/tool/Containerfile", "built": 201 }),
                json!({ "digest": "sha256:d1", "id": "aa", "created": 100, "names": ["alpine"] }),
            ]
        );
        // The whole list is one page of it.
        let whole = paged(images.clone(), &List::default()).expect("a page");
        assert_eq!((whole["images"].as_array().map(Vec::len), whole["more_before"].clone(), whole["more_after"].clone()), (Some(2), json!(false), json!(false)));
        // One at a time: the newest, then what is after it, by its id, with or without `sha256:`.
        let first = paged(images.clone(), &List { count: Some(1), ..List::default() }).expect("a page");
        assert_eq!((first["images"][0]["id"].clone(), first["more_after"].clone()), (json!("bb"), json!(true)));
        let next = paged(images.clone(), &List { after: Some("sha256:bb".to_string()), ..List::default() }).expect("a page");
        assert_eq!((next["images"][0]["id"].clone(), next["more_before"].clone(), next["more_after"].clone()), (json!("aa"), json!(true), json!(false)));
        let back = paged(images.clone(), &List { before: Some("aa".to_string()), ..List::default() }).expect("a page");
        assert_eq!(back["images"][0]["id"], "bb");
        // An id no image has stands nowhere in the list.
        assert!(paged(images.clone(), &List { after: Some("cc".to_string()), ..List::default() }).is_err_and(|why| why.contains("no image in the sandbox has the id cc")));
        assert!(paged(images, &List { count: Some(0), ..List::default() }).is_err());
    }

    #[test]
    fn two_images_of_one_moment_are_in_one_order() {
        let stored = |ids: [&str; 2]| ids.map(|id| Stored { id: id.to_string(), digest: None, names: Vec::new(), created: Some(7), size: None }).to_vec();
        let ids = |images: Vec<Value>| images.iter().map(|image| image["id"].clone()).collect::<Vec<_>>();
        assert_eq!(ids(listed(stored(["bb", "aa"]), &[])), ids(listed(stored(["aa", "bb"]), &[])));
    }

    #[tokio::test]
    async fn a_build_is_remembered_once() {
        let path = std::env::temp_dir().join(format!("developer-sandbox-record-test-{}", std::process::id())).join("builds.json");
        assert_eq!(remembered(&path).await, Vec::new());
        let first = Built { id: "aa".to_string(), digest: "sha256:d1".to_string(), context: "/a".to_string(), containerfile: "/a/Containerfile".to_string(), built: 1 };
        remember_at(&path, first.clone()).await.expect("the record is written");
        remember_at(&path, Built { built: 2, ..first.clone() }).await.expect("the record is written");
        remember_at(&path, Built { id: "sha256:bb".trim_start_matches("sha256:").to_string(), ..first.clone() }).await.expect("the record is written");
        let builds = remembered(&path).await;
        assert_eq!(builds.len(), 2);
        assert_eq!(builds[0], Built { built: 2, ..first });
        std::fs::remove_dir_all(path.parent().expect("a directory")).expect("the directory is removed");
    }
}
