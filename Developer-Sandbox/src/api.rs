//! The sandbox's API: an image built here, served to the Developer
//! tool that pushes it.
//!
//! The Developer tool the sandbox was made with pushes the sandbox's
//! images, and is only a relay in that: a provider asks for an image's
//! manifest, the layers it lacks and a proof, the Developer tool asks
//! the sandbox for each over this API, and the sandbox answers from the
//! image as `buildah` wrote it out. See [`export`](crate::export).
//!
//! | route | what it answers |
//! |---|---|
//! | `POST /api/exports` | an export of the image whose `digest` the body names, held for as long as the request is |
//! | `GET /api/exports/{export}/manifests/{digest}` | the image's manifest, or its config, whole |
//! | `GET /api/exports/{export}/blobs/{digest}` | its config or one of its layers, streamed, with its length |
//! | `POST /api/exports/{export}/proof` | the proof a provider asked for, over the whole image |
//!
//! The rules:
//!
//! 1. **Only the Developer tool the sandbox was made with is served.**
//!    The civilization states who is calling, in a header no caller writes:
//!    it must be that tool, by its template and the agent that owns
//!    it.
//!    Anyone else is `403`, and so is everyone where the sandbox was
//!    made with no Developer tool.
//! 2. **An export lives exactly as long as the request that made it.**
//!    `POST /api/exports` answers `200` and one line, the export's
//!    `export`, `digest` and `platform` as JSON, with the `context` and
//!    the `containerfile` a `build_image` made it from, where one did,
//!    and then says nothing more and does not end. When the caller ends the request, or is
//!    gone, the export is removed: see [`Export`]. There is nothing to
//!    delete and nothing left behind.
//! 3. **A refusal is `{"error": …}`**, with the status that says whose
//!    it is: `400` for a body that does not read, `403` for rule 1,
//!    `404` for an export that is not held or a part of the image it
//!    has not, `502` for an image that could not be written out.
//! 4. **The other three are the asks a provider makes of whoever
//!    pushes**, answered as [`Layout`] answers them: a manifest whole,
//!    with its media type; a blob as its file's bytes, in order, with
//!    its length stated first; and the proof, 32 bytes, as `proof` in
//!    hexadecimal. The body of a proof is the provider's own request,
//!    as JSON. Nothing of an image but its own parts is answered.

use std::convert::Infallible;
use std::sync::Arc;

use axum::Json;
use axum::body::Body;
use axum::extract::{Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse as _, Response};
use bytes::Bytes;
use diverge_sdk::provider::client::OciStore as _;
use diverge_sdk::shared::containers::oci::prove::request::Request as Proving;
use diverge_sdk::shared::containers::request::Image;
use diverge_sdk::civilization::key;
use diverge_sdk::shared::mcp::attestation::{Caller, Tool};
use futures_util::StreamExt as _;
use serde::Deserialize;
use serde_json::json;

use crate::export::{self, Export, Exports};
use crate::images::{self, Built};
use crate::layout::Layout;

/// The path an export is made at.
pub const EXPORTS: &str = "/api/exports";

/// The path a manifest of an export's image is asked at.
pub const MANIFEST: &str = "/api/exports/{export}/manifests/{digest}";

/// The path a blob of an export's image is asked at.
pub const BLOB: &str = "/api/exports/{export}/blobs/{digest}";

/// The path the proof of an export's image is asked at.
pub const PROOF: &str = "/api/exports/{export}/proof";

/// The body of `POST /api/exports`.
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Asked {
    /// The image to export, by its digest in the sandbox.
    digest: String,
}

/// The API's routes.
pub fn routes(exports: Arc<Exports>) -> axum::Router {
    axum::Router::new()
        .route(EXPORTS, axum::routing::post(open))
        .route(MANIFEST, axum::routing::get(manifest))
        .route(BLOB, axum::routing::get(blob))
        .route(PROOF, axum::routing::post(proof))
        .with_state(exports)
}

/// Rule 3: a refusal, its status and why.
fn refused(status: StatusCode, why: impl Into<String>) -> Response {
    (status, [(header::CACHE_CONTROL, "no-store")], Json(json!({ "error": why.into() }))).into_response()
}

/// Rule 1: whether the request's caller is the Developer tool
/// `developer`, by its template and the agent that owns it, or why
/// not.
fn admitted(headers: &HeaderMap, developer: Option<&crate::Developer>) -> Result<(), String> {
    let Some(crate::Developer { template, agent }) = developer else {
        return Err("this sandbox was made with no Developer tool, and its API serves nobody".to_string());
    };
    let stamp = headers.get(diverge_sdk::shared::mcp::KEY).ok_or("the request carries no caller")?;
    let text = stamp.to_str().map_err(|error| error.to_string())?;
    match serde_json::from_str::<Caller>(text) {
        Ok(Caller::Tool { tool: Tool { template: calling, owner: key::Owner::Agent(of), .. }, .. }) if calling == *template && of.template == agent.template && of.index == agent.index => Ok(()),
        Ok(_) => Err("only the Developer tool this sandbox was made with is served".to_string()),
        Err(error) => Err(format!("the request's caller does not read: {error}")),
    }
}

/// The line an export is answered with: rule 2.
fn line(export: &Export, digest: &str, platform: &str, built: Option<&Built>) -> Bytes {
    let mut line = json!({ "export": export.id(), "digest": digest, "platform": platform });
    if let Some(built) = built {
        line["context"] = json!(built.context);
        line["containerfile"] = json!(built.containerfile);
    }
    let mut line = line.to_string().into_bytes();
    line.push(b'\n');
    Bytes::from(line)
}

/// A body that says `line` and then nothing, without ending, and holds
/// `export` until it is dropped: rule 2.
fn held(export: Export, line: Bytes) -> Body {
    Body::from_stream(futures_util::stream::unfold((Some(line), export), |(line, export)| async move {
        match line {
            Some(line) => Some((Ok::<_, Infallible>(line), (None, export))),
            // Never ended: dropped, and the export with it.
            None => {
                std::future::pending::<()>().await;
                drop(export);
                None
            }
        }
    }))
}

/// `POST /api/exports`: rules 1 to 3.
async fn open(State(exports): State<Arc<Exports>>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(why) = admitted(&headers, crate::developer()) {
        return refused(StatusCode::FORBIDDEN, why);
    }
    let asked = match serde_json::from_slice::<Asked>(&body) {
        Ok(asked) => asked,
        Err(error) => return refused(StatusCode::BAD_REQUEST, format!("the body is `{{\"digest\": …}}`, the image to export: {error}")),
    };
    if let Some(why) = export::refused(&asked.digest) {
        return refused(StatusCode::BAD_REQUEST, why);
    }
    match export::open(&exports, &asked.digest).await {
        Ok((export, layout)) => {
            let line = line(&export, layout.digest(), layout.platform(), images::built(&asked.digest).await.as_ref());
            (StatusCode::OK, [(header::CONTENT_TYPE, "application/x-ndjson"), (header::CACHE_CONTROL, "no-store")], held(export, line)).into_response()
        }
        Err(why) => refused(StatusCode::BAD_GATEWAY, why),
    }
}

/// The image of the export numbered `export`, for a caller that is
/// served: rules 1 and 3.
fn asked_of(exports: &Exports, headers: &HeaderMap, export: u64) -> Result<Arc<Layout>, Response> {
    admitted(headers, crate::developer()).map_err(|why| refused(StatusCode::FORBIDDEN, why))?;
    exports.of(export).ok_or_else(|| refused(StatusCode::NOT_FOUND, format!("no export numbered {export} is held: an export is held for as long as the request that made it is open")))
}

/// The image `layout` is of, as its own asks name it.
fn image(layout: &Layout) -> Image {
    Image { digest: layout.digest().to_string(), references: Vec::new() }
}

/// Rule 4: the manifest, or the config, under `digest`.
async fn manifest_of(layout: &Layout, digest: &str) -> Response {
    match layout.manifest(&image(layout), digest).await {
        Some(manifest) => (StatusCode::OK, [(header::CONTENT_TYPE, manifest.media_type), (header::CACHE_CONTROL, "no-store".to_string())], manifest.body).into_response(),
        None => refused(StatusCode::NOT_FOUND, format!("the image has no manifest and no config {digest}")),
    }
}

/// Rule 4: the config or the layer under `digest`, as its bytes.
async fn blob_of(layout: &Layout, digest: &str) -> Response {
    let (Some(size), Some(pieces)) = (layout.size_of(digest).await, layout.blob(&image(layout), digest).await) else {
        return refused(StatusCode::NOT_FOUND, format!("the image has no config and no layer {digest}"));
    };
    let body = Body::from_stream(pieces.map(Ok::<_, Infallible>));
    (StatusCode::OK, [(header::CONTENT_TYPE, "application/octet-stream".to_string()), (header::CONTENT_LENGTH, size.to_string()), (header::CACHE_CONTROL, "no-store".to_string())], body).into_response()
}

/// Rule 4: the proof `body` asks for.
async fn proof_of(layout: &Layout, body: &[u8]) -> Response {
    let request = match serde_json::from_slice::<Proving>(body) {
        Ok(request) => request,
        Err(error) => return refused(StatusCode::BAD_REQUEST, format!("the body is a provider's request for a proof: {error}")),
    };
    match layout.prove(&image(layout), &request).await {
        Some(proof) => (StatusCode::OK, [(header::CACHE_CONTROL, "no-store")], Json(json!({ "proof": proof.iter().map(|byte| format!("{byte:02x}")).collect::<String>() }))).into_response(),
        None => refused(StatusCode::NOT_FOUND, "the image is not held whole, or the request names a platform, and the image is of one"),
    }
}

/// `GET /api/exports/{export}/manifests/{digest}`.
async fn manifest(State(exports): State<Arc<Exports>>, Path((export, digest)): Path<(u64, String)>, headers: HeaderMap) -> Response {
    match asked_of(&exports, &headers, export) {
        Ok(layout) => manifest_of(&layout, &digest).await,
        Err(refusal) => refusal,
    }
}

/// `GET /api/exports/{export}/blobs/{digest}`.
async fn blob(State(exports): State<Arc<Exports>>, Path((export, digest)): Path<(u64, String)>, headers: HeaderMap) -> Response {
    match asked_of(&exports, &headers, export) {
        Ok(layout) => blob_of(&layout, &digest).await,
        Err(refusal) => refusal,
    }
}

/// `POST /api/exports/{export}/proof`.
async fn proof(State(exports): State<Arc<Exports>>, Path(export): Path<u64>, headers: HeaderMap, body: Bytes) -> Response {
    match asked_of(&exports, &headers, export) {
        Ok(layout) => proof_of(&layout, &body).await,
        Err(refusal) => refusal,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use axum::http::HeaderValue;
    use diverge_sdk::shared::containers::oci::prove::proof::Prover;

    use super::*;

    /// The header the civilization states a caller in.
    pub(crate) fn stamped(caller: serde_json::Value) -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(diverge_sdk::shared::mcp::KEY, HeaderValue::from_str(&caller.to_string()).expect("a header"));
        headers
    }

    /// A tool of the agent numbered `index` of the template `9f2c`, as
    /// the civilization states it.
    pub(crate) fn tool(template: &str, index: u64) -> serde_json::Value {
        json!({ "kind": "tool", "tool": { "kind": "tool", "image": { "digest": "sha256:aa" }, "template": template, "owner": { "agent": { "template": "9f2c", "index": index } } }, "scope": "s" })
    }

    #[test]
    fn only_the_developer_tool_the_sandbox_was_made_with_is_served() {
        let made_with = crate::Developer { template: "ab".repeat(32), agent: crate::Agent { template: "9f2c".to_string(), index: 3 } };
        // That tool, by its template and the agent that owns it.
        assert_eq!(admitted(&stamped(tool(&made_with.template, 3)), Some(&made_with)), Ok(()));
        // Another agent's, another template, one that is nobody's in particular, an agent, a person, the public: nobody else.
        let others = [
            tool(&made_with.template, 4),
            tool(&"cd".repeat(32), 3),
            json!({ "kind": "tool", "tool": { "kind": "tool", "image": { "digest": "sha256:aa" }, "template": made_with.template, "owner": "template" }, "scope": "s" }),
            json!({ "kind": "agent", "image": { "digest": "sha256:aa" }, "template": made_with.template, "index": 3 }),
            json!({ "kind": "public", "scope": "s" }),
        ];
        for other in others {
            assert!(admitted(&stamped(other.clone()), Some(&made_with)).is_err(), "{other}");
        }
        // No caller stated, or one that does not read.
        assert!(admitted(&HeaderMap::new(), Some(&made_with)).is_err());
        assert!(admitted(&stamped(json!("nobody")), Some(&made_with)).is_err());
        // A sandbox made with no Developer tool serves nobody, that tool included.
        assert!(admitted(&stamped(tool(&made_with.template, 3)), None).is_err_and(|why| why.contains("no Developer tool")));
    }

    #[tokio::test]
    async fn an_export_is_answered_with_one_line_and_held_until_the_body_is_dropped() {
        use futures_util::StreamExt as _;
        let beneath = std::env::temp_dir().join(format!("developer-sandbox-api-held-test-{}", std::process::id()));
        std::fs::create_dir_all(&beneath).expect("the directory is made");
        let exports = Arc::new(Exports::default());
        let export = export::tests::held(&exports, &beneath, "held").await;
        let (id, digest) = (export.id(), exports.of(export.id()).expect("the export").digest().to_string());
        let said = line(&export, &digest, "linux/amd64", None);
        // With what it was built from, where a `build_image` made it.
        let built = line(&export, &digest, "linux/amd64", Some(&Built::now("5d1e", &digest, "/work/tool", "/work/tool/Containerfile")));
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&built).expect("JSON"), json!({ "export": id, "digest": digest, "platform": "linux/amd64", "context": "/work/tool", "containerfile": "/work/tool/Containerfile" }));
        let mut body = held(export, said).into_data_stream();
        // The line, whole.
        let said = body.next().await.expect("a line").expect("no error");
        assert_eq!(serde_json::from_slice::<serde_json::Value>(&said).expect("JSON"), json!({ "export": id, "digest": digest, "platform": "linux/amd64" }));
        assert!(said.ends_with(b"\n"));
        // Then nothing, and no end, while the export is held.
        assert!(tokio::time::timeout(std::time::Duration::from_millis(50), body.next()).await.is_err());
        assert!(exports.of(id).is_some());
        // Dropped: the export is gone.
        drop(body);
        assert!(exports.of(id).is_none());
        std::fs::remove_dir_all(&beneath).expect("the directory is removed");
    }

    /// A response's status, one of its headers, and its body whole.
    async fn read(response: Response, name: header::HeaderName) -> (StatusCode, Option<String>, Bytes) {
        let stated = response.headers().get(name).and_then(|value| value.to_str().ok()).map(str::to_string);
        let status = response.status();
        (status, stated, axum::body::to_bytes(response.into_body(), usize::MAX).await.expect("a body"))
    }

    #[tokio::test]
    async fn an_image_is_answered_as_a_provider_asks_for_it() {
        use crate::layout::tests::named;
        let beneath = std::env::temp_dir().join(format!("developer-sandbox-api-asks-test-{}", std::process::id()));
        std::fs::create_dir_all(&beneath).expect("the directory is made");
        let exports = Arc::new(Exports::default());
        let export = export::tests::held(&exports, &beneath, "asks").await;
        let layout = exports.of(export.id()).expect("the export");
        // The manifest and the config, each whole, with its media type.
        let (status, kind, manifest) = read(manifest_of(&layout, layout.digest()).await, header::CONTENT_TYPE).await;
        assert_eq!((status, kind.as_deref()), (StatusCode::OK, Some("application/vnd.oci.image.manifest.v1+json")));
        let (status, kind, config) = read(manifest_of(&layout, &named(2)).await, header::CONTENT_TYPE).await;
        assert_eq!((status, kind.as_deref()), (StatusCode::OK, Some("application/vnd.oci.image.config.v1+json")));
        assert_eq!(read(manifest_of(&layout, &named(3)).await, header::CONTENT_TYPE).await.0, StatusCode::NOT_FOUND);
        // A layer: its length first, then its bytes, all of them.
        let (status, length, layer) = read(blob_of(&layout, &named(3)).await, header::CONTENT_LENGTH).await;
        assert_eq!((status, length.as_deref(), &layer[..]), (StatusCode::OK, Some("11"), &b"first layer"[..]));
        let (_, length, large) = read(blob_of(&layout, &named(4)).await, header::CONTENT_LENGTH).await;
        assert_eq!(length, Some(large.len().to_string()));
        assert!(large.len() > 1024 * 1024 && large.iter().all(|byte| *byte == 7));
        // Nothing but the image's own parts, and no file by another name.
        for digest in [named(9), "sha256:../../index.json".to_string(), layout.digest().to_string()] {
            assert_eq!(read(blob_of(&layout, &digest).await, header::CONTENT_LENGTH).await.0, StatusCode::NOT_FOUND, "{digest}");
        }
        // The proof a provider asks for, over the manifest, the config and every layer in order.
        let nonce = [9u8; 32];
        let asked = serde_json::to_vec(&Proving { platform: None, nonce }).expect("JSON");
        let (status, _, proof) = read(proof_of(&layout, &asked).await, header::CONTENT_TYPE).await;
        let mut prover = Prover::new(&nonce);
        for part in [&manifest[..], &config[..], &layer[..], &large[..]] {
            prover.update(part);
        }
        let expected: String = prover.finish().iter().map(|byte| format!("{byte:02x}")).collect();
        assert_eq!((status, serde_json::from_slice::<serde_json::Value>(&proof).expect("JSON")), (StatusCode::OK, json!({ "proof": expected })));
        // A body that is no request for a proof, and one that names a platform of an image of one.
        assert_eq!(read(proof_of(&layout, b"{}").await, header::CONTENT_TYPE).await.0, StatusCode::BAD_REQUEST);
        let platform = serde_json::to_vec(&Proving { platform: Some(named(1)), nonce }).expect("JSON");
        assert_eq!(read(proof_of(&layout, &platform).await, header::CONTENT_TYPE).await.0, StatusCode::NOT_FOUND);
        drop(export);
        std::fs::remove_dir_all(&beneath).expect("the directory is removed");
    }

    #[test]
    fn an_export_that_is_not_held_and_a_caller_that_is_not_served_are_refused() {
        // No sandbox is registered in a test, so nobody is served: rule 1 is asked before anything is looked for.
        let exports = Exports::default();
        let refusal = asked_of(&exports, &stamped(tool(&"ab".repeat(32), 0)), 0).expect_err("a refusal");
        assert_eq!(refusal.status(), StatusCode::FORBIDDEN);
        // The paths are beneath `/api`, which is all the civilization carries to a tool's API.
        for path in [EXPORTS, MANIFEST, BLOB, PROOF] {
            assert!(path.starts_with("/api/"), "{path}");
        }
    }
}
