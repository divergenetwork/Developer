//! The relay: an image in a sandbox, answered to the provider it is
//! pushed to.
//!
//! A push is not an upload. The provider asks whoever pushes for the
//! image's manifest, for each layer it does not hold, and last for a
//! proof that the whole image is held. This tool pushes, and holds
//! nothing: the image is in a sandbox, written out there as an
//! *export* and served over the sandbox's API. So each ask is passed
//! on to the sandbox, and its answer back. The rules:
//!
//! 1. **This tool is only a relay.** It answers nothing of its own,
//!    proves nothing, and keeps no byte of an image: the proof is the
//!    sandbox's, asked for with the provider's own request.
//! 2. **An export is held for as long as its request is open.** The
//!    sandbox answers the request that makes one with a line, and then
//!    nothing: [`Export`] holds that request, and the sandbox removes
//!    the export when it is dropped.
//! 3. **A layer goes through a pipe of one piece**: see
//!    [`pipe`](crate::pipe). Its bytes are passed on as they come, the
//!    sandbox is slowed to the provider's pace, and never more than one
//!    piece of a layer is held here.
//! 4. **A layer that does not arrive whole is remembered.** A provider
//!    that is sent a short layer says only that the image is malformed,
//!    or that it was not answered. The first thing that went wrong here
//!    is kept, for the push to say in its place: the sandbox's refusal,
//!    a stream that broke, a layer that ended short of its length.
//! 5. **What the sandbox does not hold is answered as not held**, and
//!    is no failure: a provider may ask for what an image has not.

use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use bytes::Bytes;
use diverge_sdk::civilization::endpoints::tools::api::client::execute::execute;
use diverge_sdk::civilization::endpoints::tools::api::client::request::Frame as Request;
use diverge_sdk::civilization::endpoints::tools::api::server::response::Frame as Answer;
use diverge_sdk::provider::client::{Manifest, OciStore};
use diverge_sdk::shared::containers::api::request::Head;
use diverge_sdk::shared::containers::oci::prove::request::Request as Proving;
use diverge_sdk::shared::containers::request::Image;
use futures_util::{Stream, StreamExt as _};
use serde::Deserialize;
use tokio::sync::OnceCell;

use crate::fault::{Fault, once_more, said};
use crate::pipe::pipe;
use crate::sandboxes::Owner;
use crate::state::Shared;
use crate::why::For;

/// The path an export is made at: the sandbox's own.
const EXPORTS: &str = "/api/exports";

/// The path a manifest of an export's image is asked at.
const MANIFEST: &str = "/api/exports/{export}/manifests/{digest}";

/// The path a blob of an export's image is asked at.
const BLOB: &str = "/api/exports/{export}/blobs/{digest}";

/// The path the proof of an export's image is asked at.
const PROOF: &str = "/api/exports/{export}/proof";

/// The most of an answer that is read whole: a manifest, a config, a
/// refusal's words. A layer is never read whole.
const WHOLE: usize = 8 * 1024 * 1024;

/// The most that is held of a layer on its way: one piece, the largest
/// frame the civilization's wire carries. Rule 3.
const PIECE: usize = diverge_sdk::CHUNK_SIZE;

/// The body of an answer, as it comes.
pub type Body = Pin<Box<dyn Stream<Item = Result<Bytes, String>> + Send>>;

/// One answer of the sandbox's API.
pub struct Answered {
    /// Its status.
    pub status: u16,
    /// Its headers.
    pub headers: Vec<(String, String)>,
    /// Its body. Dropped, the request is let go.
    pub body: Body,
}

impl Answered {
    /// The header `name`, whatever its case.
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.iter().find(|(header, _)| header.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
    }
}

/// What can be asked of a sandbox's API: one request, with a body or
/// none.
pub trait Asks: Send + Sync + 'static {
    /// Ask `path` with `method`, and `body` as JSON where there is one.
    fn ask(&self, method: &'static str, path: String, body: Option<Vec<u8>>) -> impl Future<Output = Result<Answered, String>> + Send;
}

/// A sandbox, asked through the civilization.
pub struct Sandbox {
    pub state: Shared,
    /// The sandbox's name, which its agent gave it.
    pub name: String,
    /// Its template, by id: a sandbox is that template's one tool.
    pub template: String,
    /// The agent an image is pushed for, and the reason it gave.
    pub owner: Owner,
    pub reason: String,
}

impl Asks for Sandbox {
    async fn ask(&self, method: &'static str, path: String, body: Option<Vec<u8>>) -> Result<Answered, String> {
        // The proxy carries a body only where the head says there is one.
        let headers = match &body {
            Some(body) => vec![("content-type".to_string(), "application/json".to_string()), ("content-length".to_string(), body.len().to_string())],
            None => Vec::new(),
        };
        let doing = &format!("read an image to push out of the sandbox {}, of the tool template {}: {method} {path}", self.name, self.template);
        let justification = For::asked(&self.owner, &self.reason)?.says(doing);
        let request = &Request { justification: Some(justification), tool: crate::target::tool(&self.template, None), head: Head { method: method.to_string(), path, headers }, relay: None };
        let (head, answers) = once_more(|| async {
            let (mut answers, api) = self.state.civilization.open(&self.state.client, |handle| async move { execute(&handle, request).await }).await?;
            // The answer is read however the sending ended: one that is
            // refused is answered before the body is taken.
            if let Some(body) = &body {
                let _ = api.body(body).await;
            }
            let _ = api.end().await;
            let settled = |why: String| Err(Fault::Settled(why));
            match answers.next().await {
                Some(Ok(Answer::Head(head))) => Ok((head, answers)),
                Some(Ok(Answer::Body(_))) => settled("the sandbox answered a body before a status".to_string()),
                Some(Ok(Answer::NotFound)) => settled("the civilization has no such sandbox any more".to_string()),
                Some(Ok(Answer::NoApi)) => settled("the sandbox's image serves no API".to_string()),
                Some(Ok(Answer::Unauthorized)) => Err(Fault::refused(doing, None)),
                Some(Ok(Answer::UnauthorizedWithMessage(message))) => Err(Fault::refused(doing, Some(message))),
                Some(Ok(Answer::UnauthorizedWithError(error))) => Err(Fault::undecided(doing, &error)),
                Some(Ok(Answer::Error(error))) => Err(Fault::failed(doing, &error)),
                Some(Err(error)) => settled(format!("the sandbox's answer did not arrive: {error}")),
                None => settled("the sandbox answered nothing".to_string()),
            }
        })
        .await?;
        // The stream is the request: dropped with the body, it is let go.
        let body = answers.map(|answer| match answer {
            Ok(Answer::Body(bytes)) => Ok(bytes),
            Ok(Answer::Error(error)) => Err(format!("the sandbox's answer broke off: {}", said(&error))),
            Ok(_) => Err("the sandbox's answer broke off".to_string()),
            Err(error) => Err(format!("the sandbox's answer broke off: {error}")),
        });
        Ok(Answered { status: head.status, headers: head.headers.into_iter().collect(), body: Box::pin(body) })
    }
}

/// `template`, with the export's number and a digest in their places.
fn path(template: &str, export: u64, digest: &str) -> String {
    template.replace("{export}", &export.to_string()).replace("{digest}", digest)
}

/// A body, read whole, up to [`WHOLE`]: `None` for one that is larger
/// or that broke off.
async fn whole(mut body: Body) -> Option<Vec<u8>> {
    let mut read = Vec::new();
    while let Some(frame) = body.next().await {
        read.extend_from_slice(&frame.ok()?);
        if read.len() > WHOLE {
            return None;
        }
    }
    Some(read)
}

/// What a refusal says, in the sandbox's own words where it has any.
async fn refusal(answered: Answered) -> String {
    let status = answered.status;
    let said = whole(answered.body).await.unwrap_or_default();
    let words = serde_json::from_slice::<serde_json::Value>(&said).ok().and_then(|said| said.get("error").and_then(serde_json::Value::as_str).map(str::to_string)).unwrap_or_else(|| String::from_utf8_lossy(&said).trim().to_string());
    if words.is_empty() { format!("the sandbox answered {status}") } else { format!("the sandbox answered {status}: {words}") }
}

/// What an export's line says: rule 2.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Stated {
    /// The export's number.
    pub export: u64,
    /// The digest of the image as it was written out: the one pushed.
    pub digest: String,
    /// The one platform the image is for.
    pub platform: String,
    /// The folder its build named, and the Containerfile, where the
    /// sandbox built it.
    #[serde(default)]
    pub context: Option<String>,
    #[serde(default)]
    pub containerfile: Option<String>,
}

/// An export, held: rule 2. Dropped, the sandbox removes it.
pub struct Export {
    /// What its line said.
    pub stated: Stated,
    /// The request that made it, still open.
    _held: Body,
}

/// Have the sandbox export the image `digest`, and hold the export:
/// rule 2. The line is read as it comes, in however many frames.
pub async fn open<A: Asks>(sandbox: &A, digest: &str) -> Result<Export, String> {
    let asked = serde_json::to_vec(&serde_json::json!({ "digest": digest })).map_err(|error| error.to_string())?;
    let answered = sandbox.ask("POST", EXPORTS.to_string(), Some(asked)).await?;
    if answered.status != 200 {
        return Err(refusal(answered).await);
    }
    let mut body = answered.body;
    let mut line = Vec::new();
    loop {
        if let Some(end) = line.iter().position(|byte| *byte == b'\n') {
            let stated = serde_json::from_slice::<Stated>(&line[..end]).map_err(|error| format!("the sandbox's export does not read: {error}"))?;
            return Ok(Export { stated, _held: body });
        }
        if line.len() > WHOLE {
            return Err("the sandbox answered an export with no end to its first line".to_string());
        }
        match body.next().await {
            Some(Ok(frame)) => line.extend_from_slice(&frame),
            Some(Err(why)) => return Err(why),
            None => return Err("the sandbox ended its export before saying what it is".to_string()),
        }
    }
}

/// An image in a sandbox's export, as a provider asks for it: rule 1.
pub struct Relay<A> {
    sandbox: Arc<A>,
    /// The export's number.
    export: u64,
    /// The digest of the image pushed: the export's.
    digest: String,
    /// The first thing that went wrong: rule 4.
    failed: Failed,
}

/// The first thing that went wrong in a push, where anything did: rule
/// 4. Shared with the tasks that carry its layers.
type Failed = Arc<OnceCell<String>>;

/// Rule 4: `why` is what went wrong, where nothing did before.
fn fail(failed: &Failed, why: String) {
    let _ = failed.set(why);
}

impl<A: Asks> Relay<A> {
    /// The relay of the export `stated`, of `sandbox`.
    pub fn new(sandbox: Arc<A>, stated: &Stated) -> Arc<Self> {
        Arc::new(Relay { sandbox, export: stated.export, digest: stated.digest.clone(), failed: Failed::default() })
    }

    /// Rule 4: `why` is what went wrong, where nothing did before.
    fn fail(&self, why: String) {
        fail(&self.failed, why);
    }

    /// The first thing that went wrong here, where anything did: rule 4.
    pub fn failure(&self) -> Option<String> {
        self.failed.get().cloned()
    }

    /// Ask the sandbox, and answer what it said where it holds what was
    /// asked for: `None` for what it does not hold, rule 5, and for a
    /// failure, rule 4.
    async fn held(&self, method: &'static str, path: String, body: Option<Vec<u8>>, what: &str) -> Option<Answered> {
        match self.sandbox.ask(method, path, body).await {
            Ok(answered) if answered.status == 200 => Some(answered),
            // Rule 5.
            Ok(answered) if answered.status == 404 => None,
            Ok(answered) => {
                let said = refusal(answered).await;
                self.fail(format!("{what} was not answered: {said}"));
                None
            }
            Err(why) => {
                self.fail(format!("{what} was not answered: {why}"));
                None
            }
        }
    }
}

/// Carry a layer's bytes from `body` into the pipe `feed`, and say
/// whether they were all there: rule 4. `stated` is the length the
/// sandbox stated, where it stated one.
async fn pump(mut body: Body, feed: crate::pipe::Feed, stated: Option<u64>) -> Result<(), String> {
    let mut carried: u64 = 0;
    let of = |carried: u64| stated.map_or_else(|| format!("after {carried} bytes"), |stated| format!("after {carried} of {stated} bytes"));
    while let Some(frame) = body.next().await {
        let frame = frame.map_err(|why| format!("{why}, {}", of(carried)))?;
        carried += frame.len() as u64;
        // Nobody takes it any more: the push is over, and this is no failure of the layer's.
        if feed.send(frame).await.is_err() {
            return Ok(());
        }
    }
    match stated {
        Some(stated) if stated != carried => Err(format!("it ended {}", of(carried))),
        _ => Ok(()),
    }
}

impl<A: Asks> OciStore for Relay<A> {
    type Blob = Pin<Box<dyn Stream<Item = Bytes> + Send>>;

    async fn holds(&self, image: &Image) -> Option<String> {
        (image.digest == self.digest).then(|| crate::NAME.to_string())
    }

    /// The manifest, or the config, passed on whole.
    async fn manifest(&self, image: &Image, digest: &str) -> Option<Manifest> {
        if image.digest != self.digest {
            return None;
        }
        let what = format!("the manifest {digest}");
        let answered = self.held("GET", path(MANIFEST, self.export, digest), None, &what).await?;
        let media_type = answered.header("content-type").unwrap_or_default().to_string();
        match whole(answered.body).await {
            Some(body) => Some(Manifest { media_type, body: Bytes::from(body) }),
            None => {
                self.fail(format!("{what} did not arrive whole"));
                None
            }
        }
    }

    /// A layer, or the config, through the pipe: rule 3.
    async fn blob(&self, image: &Image, digest: &str) -> Option<Self::Blob> {
        if image.digest != self.digest {
            return None;
        }
        let what = format!("the layer {digest}");
        let answered = self.held("GET", path(BLOB, self.export, digest), None, &what).await?;
        let stated = answered.header("content-length").and_then(|length| length.parse::<u64>().ok());
        let (feed, taken) = pipe(PIECE);
        let failed = self.failed.clone();
        tokio::spawn(async move {
            if let Err(why) = pump(answered.body, feed, stated).await {
                fail(&failed, format!("{what} did not arrive whole: {why}"));
            }
        });
        Some(Box::pin(taken.pieces()))
    }

    /// The proof, asked of the sandbox with the provider's own request:
    /// rule 1.
    async fn prove(&self, image: &Image, request: &Proving) -> Option<[u8; 32]> {
        if image.digest != self.digest {
            return None;
        }
        let asked = serde_json::to_vec(request).ok()?;
        let answered = self.held("POST", path(PROOF, self.export, ""), Some(asked), "the proof").await?;
        let said = whole(answered.body).await.and_then(|said| serde_json::from_slice::<serde_json::Value>(&said).ok());
        let proof = said.as_ref().and_then(|said| said.get("proof")).and_then(serde_json::Value::as_str).and_then(unhex);
        if proof.is_none() {
            self.fail("the sandbox answered a proof that does not read".to_string());
        }
        proof
    }
}

/// 32 bytes, from 64 hexadecimal characters.
fn unhex(text: &str) -> Option<[u8; 32]> {
    let text = text.as_bytes();
    if text.len() != 64 {
        return None;
    }
    let mut bytes = [0u8; 32];
    for (byte, pair) in bytes.iter_mut().zip(text.chunks(2)) {
        *byte = u8::from_str_radix(std::str::from_utf8(pair).ok()?, 16).ok()?;
    }
    Some(bytes)
}

#[cfg(test)]
pub(crate) mod tests {
    use std::collections::HashMap;

    use serde_json::json;

    use tokio::sync::Mutex;

    use super::*;

    /// What a sandbox in a test answers one request with.
    #[derive(Clone)]
    pub(crate) struct Canned {
        pub status: u16,
        pub headers: Vec<(&'static str, String)>,
        /// The body's frames, in order.
        pub frames: Vec<Result<Bytes, String>>,
        /// Whether the body stays open after them.
        pub held: bool,
    }

    impl Canned {
        pub(crate) fn of(status: u16, frames: &[&[u8]]) -> Canned {
            Canned { status, headers: Vec::new(), frames: frames.iter().map(|frame| Ok(Bytes::copy_from_slice(frame))).collect(), held: false }
        }

        pub(crate) fn with(mut self, name: &'static str, value: &str) -> Canned {
            self.headers.push((name, value.to_string()));
            self
        }
    }

    /// One request a sandbox in a test was asked: its method, its path
    /// and its body.
    pub(crate) type Request = (String, String, Option<Vec<u8>>);

    /// A sandbox in a test: what it answers, by method and path, and
    /// what it was asked.
    #[derive(Default)]
    pub(crate) struct Fake {
        pub answers: HashMap<(&'static str, String), Canned>,
        pub asked: Mutex<Vec<Request>>,
    }

    impl Asks for Fake {
        async fn ask(&self, method: &'static str, path: String, body: Option<Vec<u8>>) -> Result<Answered, String> {
            self.asked.lock().await.push((method.to_string(), path.clone(), body));
            let canned = self.answers.get(&(method, path.clone())).cloned().ok_or_else(|| format!("the civilization has no such sandbox any more ({path})"))?;
            let frames = futures_util::stream::iter(canned.frames);
            let body: Body = if canned.held { Box::pin(frames.chain(futures_util::stream::pending())) } else { Box::pin(frames) };
            Ok(Answered { status: canned.status, headers: canned.headers.into_iter().map(|(name, value)| (name.to_string(), value)).collect(), body })
        }
    }

    fn digest(number: u8) -> String {
        format!("sha256:{}", format!("{number:02x}").repeat(32))
    }

    fn stated() -> Stated {
        Stated { export: 3, digest: digest(1), platform: "linux/amd64".to_string(), context: None, containerfile: None }
    }

    fn image() -> Image {
        Image { digest: digest(1), references: Vec::new() }
    }

    fn relay(answers: Vec<((&'static str, String), Canned)>) -> (Arc<Fake>, Arc<Relay<Fake>>) {
        let fake = Arc::new(Fake { answers: answers.into_iter().collect(), asked: Mutex::default() });
        (fake.clone(), Relay::new(fake, &stated()))
    }

    #[test]
    fn the_paths_are_the_ones_the_sandbox_serves() {
        // The sandbox is a crate of this workspace: its own source says the paths.
        let api = include_str!("../../Developer-Sandbox/src/api.rs");
        for (name, served) in [("EXPORTS", EXPORTS), ("MANIFEST", MANIFEST), ("BLOB", BLOB), ("PROOF", PROOF)] {
            assert!(api.contains(&format!("pub const {name}: &str = \"{served}\";")), "the sandbox serves another path for {name}");
        }
        assert_eq!(path(MANIFEST, 3, "sha256:aa"), "/api/exports/3/manifests/sha256:aa");
        assert_eq!(path(BLOB, 3, "sha256:aa"), "/api/exports/3/blobs/sha256:aa");
        assert_eq!(path(PROOF, 3, ""), "/api/exports/3/proof");
    }

    #[tokio::test]
    async fn an_export_is_its_line_however_it_comes_and_is_held_after() {
        let line = json!({ "export": 3, "digest": digest(1), "platform": "linux/amd64" }).to_string() + "\n";
        let (head, tail) = line.as_bytes().split_at(11);
        let mut canned = Canned::of(200, &[head, tail]);
        canned.held = true;
        let fake = Fake { answers: [(("POST", EXPORTS.to_string()), canned)].into(), asked: Mutex::default() };
        let export = open(&fake, &digest(1)).await.expect("an export");
        assert_eq!(export.stated, stated());
        // What was asked: the digest, as JSON.
        let asked = fake.asked.lock().await.clone();
        assert_eq!(asked.len(), 1);
        assert_eq!(serde_json::from_slice::<serde_json::Value>(asked[0].2.as_deref().expect("a body")).expect("JSON"), json!({ "digest": digest(1) }));
        // A refusal is said in the sandbox's words.
        let refused = Fake { answers: [(("POST", EXPORTS.to_string()), Canned::of(502, &[br#"{"error":"no image of that digest"}"#]))].into(), asked: Mutex::default() };
        assert!(open(&refused, &digest(1)).await.is_err_and(|why| why.contains("502") && why.contains("no image of that digest")));
        // An export that ends before its line, and a sandbox that is not there.
        let short = Fake { answers: [(("POST", EXPORTS.to_string()), Canned::of(200, &[b"{\"export\""]))].into(), asked: Mutex::default() };
        assert!(open(&short, &digest(1)).await.is_err_and(|why| why.contains("ended its export")));
        assert!(open(&Fake::default(), &digest(1)).await.is_err());
    }

    #[tokio::test]
    async fn a_manifest_and_a_proof_are_passed_on_whole() {
        let proof = "0f".repeat(32);
        let (fake, relay) = relay(vec![
            (("GET", path(MANIFEST, 3, &digest(1))), Canned::of(200, &[b"{\"schema", b"Version\":2}"]).with("Content-Type", "application/vnd.oci.image.manifest.v1+json")),
            (("GET", path(MANIFEST, 3, &digest(9))), Canned::of(404, &[br#"{"error":"none"}"#])),
            (("POST", path(PROOF, 3, "")), Canned::of(200, &[json!({ "proof": proof }).to_string().as_bytes()])),
        ]);
        let manifest = relay.manifest(&image(), &digest(1)).await.expect("the manifest");
        assert_eq!((manifest.media_type.as_str(), &manifest.body[..]), ("application/vnd.oci.image.manifest.v1+json", &b"{\"schemaVersion\":2}"[..]));
        // What the sandbox does not hold is not held, and is no failure.
        assert!(relay.manifest(&image(), &digest(9)).await.is_none());
        assert_eq!(relay.failure(), None);
        // Nothing of another image is asked of the sandbox at all.
        let other = Image { digest: digest(7), references: Vec::new() };
        assert!(relay.manifest(&other, &digest(1)).await.is_none() && relay.holds(&other).await.is_none());
        assert!(relay.holds(&image()).await.is_some());
        // The proof is the sandbox's, asked for with the provider's own request.
        let request = Proving { platform: None, nonce: [4u8; 32] };
        assert_eq!(relay.prove(&image(), &request).await, Some([0x0f; 32]));
        let asked = fake.asked.lock().await.clone();
        let sent = asked.iter().find(|(method, ..)| method == "POST").and_then(|(.., body)| body.clone()).expect("the request");
        assert_eq!(serde_json::from_slice::<Proving>(&sent).expect("the provider's request"), request);
        assert_eq!(relay.failure(), None);
    }

    #[tokio::test]
    async fn a_layer_is_carried_whole_and_one_that_is_not_is_remembered() {
        let large = vec![5u8; 300_000];
        let (_, relay) = relay(vec![
            (("GET", path(BLOB, 3, &digest(2))), Canned::of(200, &[b"first ", b"layer"]).with("content-length", "11")),
            (("GET", path(BLOB, 3, &digest(3))), Canned::of(200, &[&large[..100_000], &large[100_000..]]).with("Content-Length", "300000")),
            (("GET", path(BLOB, 3, &digest(9))), Canned::of(404, &[])),
        ]);
        let all = |blob: Pin<Box<dyn Stream<Item = Bytes> + Send>>| async move { blob.collect::<Vec<Bytes>>().await.concat() };
        assert_eq!(all(relay.blob(&image(), &digest(2)).await.expect("the layer")).await, b"first layer");
        assert_eq!(all(relay.blob(&image(), &digest(3)).await.expect("the layer")).await, large);
        assert!(relay.blob(&image(), &digest(9)).await.is_none());
        assert_eq!(relay.failure(), None);
        // Short of its length; broken off; refused: each is what the push then says, the first of them.
        let broken = Canned { status: 200, headers: vec![("content-length", "11".to_string())], frames: vec![Ok(Bytes::from_static(b"fir")), Err("the sandbox's answer broke off".to_string())], held: false };
        for (canned, said) in [
            (Canned::of(200, &[b"first"]).with("content-length", "11"), "it ended after 5 of 11 bytes"),
            (broken, "the sandbox's answer broke off, after 3 of 11 bytes"),
            (Canned::of(500, &[br#"{"error":"the disk is gone"}"#]), "the sandbox answered 500: the disk is gone"),
        ] {
            let (_, relay) = relay_of(canned);
            if let Some(blob) = relay.blob(&image(), &digest(2)).await {
                let _ = all(blob).await;
            }
            // The pump says what it found once the stream it fed has ended.
            for _ in 0..50 {
                if relay.failure().is_some() {
                    break;
                }
                tokio::task::yield_now().await;
            }
            let failure = relay.failure().expect("what went wrong");
            assert!(failure.contains(&digest(2)) && failure.contains(said), "{failure}");
        }
        // A proof that does not read is remembered too.
        let (_, unread) = super::tests::relay(vec![(("POST", path(PROOF, 3, "")), Canned::of(200, &[br#"{"proof":"zz"}"#]))]);
        assert_eq!(unread.prove(&image(), &Proving { platform: None, nonce: [0u8; 32] }).await, None);
        assert!(unread.failure().is_some_and(|why| why.contains("does not read")));
    }

    /// A relay whose sandbox answers the layer `digest(2)` with `canned`.
    fn relay_of(canned: Canned) -> (Arc<Fake>, Arc<Relay<Fake>>) {
        relay(vec![(("GET", path(BLOB, 3, &digest(2))), canned)])
    }

    #[test]
    fn a_proof_is_64_hexadecimal_characters() {
        assert_eq!(unhex(&"0f".repeat(32)), Some([0x0f; 32]));
        assert_eq!(unhex(&"0F".repeat(32)), Some([0x0f; 32]));
        for text in ["", "0f", &"0g".repeat(32), &"0f".repeat(33)] {
            assert_eq!(unhex(text), None, "{text}");
        }
    }
}
