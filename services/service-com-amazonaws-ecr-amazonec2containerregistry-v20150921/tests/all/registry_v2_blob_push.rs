// SPDX-License-Identifier: CC0-1.0

//! The PUSH half of the Docker Registry v2 data plane — the blob upload a `docker push`
//! makes — end to end over the wire.
//!
//! The RULE asserted over the tables below: **the registry endpoint uploads a blob through a
//! SESSION — a `POST /v2/<name>/blobs/uploads/` opens one and is answered `202` naming it
//! (`Location`, `Docker-Upload-UUID`, and the smallest non-final chunk it accepts in
//! `OCI-Chunk-Min-Length`), a `PATCH` of that location appends the blob's next consecutive
//! bytes and is answered the `Range` the session now holds, and a `PUT` of it carrying
//! `?digest=<digest>` closes the session and registers the assembled bytes under the digest
//! the registry computed over them — and what it registers is one blob of that repository:
//! the blob `/v2/<name>/blobs/<digest>` serves, the one
//! `BatchCheckLayerAvailability` reports AVAILABLE at its own length, and the one
//! `GetDownloadUrlForLayer` hands the bytes of.** A chunk that does not carry on from where
//! the session stands, a digest that is not the digest of what was received, and a session
//! whose non-final chunks are below the part-size floor ECR holds them to store nothing and
//! leave the session exactly as it was.
//!
//! The rows differ along what the rule generalises over: how many chunks the blob is sent
//! in, how large they are, whether the closing `PUT` carries the last bytes (or all of
//! them), how many namespace levels the repository name carries, and which leg of the
//! session a refused request attacks.

use std::collections::BTreeMap;

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::registry_v2_pull::given_credential;
use crate::wire::{at, emulator, fetch_url, layer_digest, ok, registry_host_in, REGION};

/// The header a registry names the upload session it opened in.
const UPLOAD_UUID_HEADER: &str = "docker-upload-uuid";

/// The header a registry states the smallest non-final chunk a session accepts in.
const CHUNK_MIN_LENGTH_HEADER: &str = "oci-chunk-min-length";

/// The smallest a chunk may be unless it is the LAST one of its session: "Layer parts must
/// be at least 5 MiB in size" (`LayerPartTooSmallException`'s own documentation,
/// `smithy_query(query="doc", shape="LayerPartTooSmallException")`). Spelled out here rather
/// than imported, so a wrong floor in the implementation fails this suite.
const CHUNK_MIN_LENGTH: usize = 5 * 1024 * 1024;

/// The header a registry states the content digest of what it holds in.
const CONTENT_DIGEST_HEADER: &str = "docker-content-digest";

/// The media type the registry API's own documents carry: every error document.
const REGISTRY_JSON: &str = "application/json";

/// What the registry answered: the status, its headers, and the bytes it served.
struct Answered {
    status: u16,
    headers: BTreeMap<String, String>,
    bytes: Vec<u8>,
}

impl Answered {
    /// The value of one header, or the empty string when the answer carries none.
    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }

    /// The error code the registry's error document states, or the empty string when the
    /// answer is not one.
    fn code(&self) -> String {
        serde_json::from_slice::<Value>(&self.bytes)
            .ok()
            .and_then(|document| {
                document["errors"][0]["code"]
                    .as_str()
                    .map(ToString::to_string)
            })
            .unwrap_or_default()
    }

    /// The body as text, for a failing assertion to name.
    fn body(&self) -> String {
        String::from_utf8_lossy(&self.bytes).to_string()
    }
}

/// One request to the registry endpoint exactly as a container client makes it: the method,
/// the `/v2` path, the registry host, the `docker login` credential, and the chunk of the
/// blob it is sending.
async fn registry_call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    credential: Option<&str>,
    content_range: Option<&str>,
    body: &[u8],
) -> Answered {
    let mut request = ::http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", registry_host_in(REGION));
    if let Some(credential) = credential {
        request = request.header("authorization", credential);
    }
    if let Some(content_range) = content_range {
        request = request.header("content-range", content_range);
    }
    let request = request
        .body(Bytes::copy_from_slice(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let headers = response
        .headers()
        .iter()
        .map(|(name, value)| {
            (
                name.as_str().to_string(),
                String::from_utf8_lossy(value.as_bytes()).to_string(),
            )
        })
        .collect();
    let bytes = response.into_body().to_vec();
    Answered {
        status,
        headers,
        bytes,
    }
}

/// Deterministic blob bytes of `length`, keyed by `seed` so two rows push different content.
fn blob_bytes(seed: &str, length: usize) -> Vec<u8> {
    let base = seed.bytes().fold(7u32, |held, byte| {
        held.wrapping_mul(31).wrapping_add(u32::from(byte))
    });
    (0..length)
        .map(|index| {
            let mixed = base
                .wrapping_add(u32::try_from(index).unwrap_or(u32::MAX).wrapping_mul(2_654_435_761));
            u8::try_from(mixed % 251).unwrap_or_default()
        })
        .collect()
}

/// Whether `value` is written the way an upload session id is: five groups of lower-case hex
/// digits of 8, 4, 4, 4 and 12 characters, which is the layout `InitiateLayerUpload`'s
/// `UploadId` pattern spells out and the lower-case UUID a registry client reads.
fn is_session_id(value: &str) -> bool {
    let groups: Vec<&str> = value.split('-').collect();
    groups.len() == 5
        && groups
            .iter()
            .zip([8usize, 4, 4, 4, 12])
            .all(|(group, length)| {
                group.len() == length
                    && group
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
            })
}

/// The `partSize` `InitiateLayerUpload` reports for `repository`: the one figure this
/// registry publishes for the size of a layer part, which the session's own
/// `OCI-Chunk-Min-Length` states as well.
async fn reported_part_size(router: &MultiServiceRouter, case: &str, repository: &str) -> i64 {
    let opened = ok(
        router,
        case,
        "InitiateLayerUpload",
        &json!({"repositoryName": repository}),
    )
    .await;
    at(&opened, "/partSize")
        .as_i64()
        .unwrap_or_else(|| panic!("case {case:?}: InitiateLayerUpload must report a partSize"))
}

/// What `BatchCheckLayerAvailability` reports for `digest` in `repository`: its availability
/// and the size the registry recorded for it.
async fn reported_layer(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    digest: &str,
) -> (String, Option<i64>) {
    let checked = ok(
        router,
        case,
        "BatchCheckLayerAvailability",
        &json!({"repositoryName": repository, "layerDigests": [digest]}),
    )
    .await;
    let layer = at(&checked, "/layers/0");
    (
        layer["layerAvailability"]
            .as_str()
            .unwrap_or_default()
            .to_string(),
        layer["layerSize"].as_i64(),
    )
}

/// One request a leg of a push must refuse: which leg it attacks, what it sends, and the
/// answer the registry API states for that condition.
struct RefusedLeg {
    /// What this row is about, named by every assertion it makes.
    case: &'static str,
    /// The method the request is made with.
    method: &'static str,
    /// The path it addresses.
    path: String,
    /// The bytes it carries.
    body: Vec<u8>,
    /// The `Content-Range` it declares, where it declares one.
    range: Option<String>,
    /// Whether it presents the `docker login` credential this registry minted.
    authorized: bool,
    /// The HTTP status it must be answered.
    status: u16,
    /// The registry API error code it must be answered.
    code: &'static str,
}

/// A blob pushed through the registry's own upload session is a blob of the repository:
/// every leg answers what the API states for it, and what the session registered is what
/// every other reader of that repository then answers.
#[tokio::test]
async fn a_registry_blob_upload_session_lands_the_blob_it_assembled() {
    let router = emulator();
    let credential = given_credential(&router).await;

    // (case, repository, the chunks PATCHed, the bytes the closing PUT carries)
    //
    // Every chunk a later one follows carries at least [`CHUNK_MIN_LENGTH`], which is the
    // floor a session is closed against; what is left over travels as the last chunk,
    // whatever its size.
    let rows: Vec<(&str, &str, Vec<usize>, usize)> = vec![
        ("a one-byte blob in one chunk", "push-one-byte", vec![1], 0),
        (
            "several consecutive chunks",
            "push-three-chunks",
            vec![CHUNK_MIN_LENGTH, CHUNK_MIN_LENGTH, 7],
            0,
        ),
        (
            "the blob's last bytes on the closing put",
            "push-tail-on-put",
            vec![CHUNK_MIN_LENGTH],
            300,
        ),
        (
            "the whole blob on the closing put",
            "push-all-on-put",
            vec![],
            2048,
        ),
        (
            "a repository name with namespace levels",
            "team/platform/push-nested",
            vec![CHUNK_MIN_LENGTH, 1024],
            0,
        ),
    ];

    for (case, repository, chunks, tail) in &rows {
        ok(
            &router,
            case,
            "CreateRepository",
            &json!({"repositoryName": repository}),
        )
        .await;
        let length = chunks.iter().sum::<usize>() + tail;
        let content = blob_bytes(repository, length);
        let digest = layer_digest(&content);

        // The session: opened by a POST carrying no digest and no bytes.
        let opened = registry_call(
            &router,
            "POST",
            &format!("/v2/{repository}/blobs/uploads/"),
            Some(&credential),
            None,
            &[],
        )
        .await;
        assert_eq!(
            opened.status,
            202,
            "case {case:?}: opening a session must be accepted, got {} with {:?}",
            opened.status,
            opened.body()
        );
        let session = opened.header(UPLOAD_UUID_HEADER).to_string();
        assert!(
            is_session_id(&session),
            "case {case:?}: expected a session id written as a lower-case uuid, got {session:?}"
        );
        let location = opened.header("location").to_string();
        assert_eq!(
            location,
            format!(
                "https://{}/v2/{repository}/blobs/uploads/{session}",
                registry_host_in(REGION)
            ),
            "case {case:?}: the opened session must be published as an absolute address under \
             the repository it was opened against, got {location:?}"
        );
        let published_part_size = reported_part_size(&router, case, repository).await;
        assert_eq!(
            opened.header("range"),
            format!("bytes=0-{published_part_size}"),
            "case {case:?}: an opened session must state the byte range it will take, got {:?}",
            opened.header("range")
        );
        assert_eq!(
            opened.header(CHUNK_MIN_LENGTH_HEADER),
            CHUNK_MIN_LENGTH.to_string(),
            "case {case:?}: the session must state the smallest non-final chunk it accepts, \
             got {:?}",
            opened.header(CHUNK_MIN_LENGTH_HEADER)
        );

        // The chunks: each one carries on from where the session stands.
        let mut sent = 0usize;
        for chunk in chunks {
            let first = sent;
            let last = sent + chunk - 1;
            let appended = registry_call(
                &router,
                "PATCH",
                &location,
                Some(&credential),
                Some(&format!("{first}-{last}")),
                &content[first..=last],
            )
            .await;
            assert_eq!(
                appended.status,
                201,
                "case {case:?}: appending bytes {first}-{last} must be accepted, got {} with \
                 {:?}",
                appended.status,
                appended.body()
            );
            assert_eq!(
                appended.header("range"),
                format!("0-{last}"),
                "case {case:?}: the session must report the range it holds, got {:?}",
                appended.header("range")
            );
            assert_eq!(
                appended.header(UPLOAD_UUID_HEADER),
                session,
                "case {case:?}: the answer must name the session it appended to, got {:?}",
                appended.header(UPLOAD_UUID_HEADER)
            );
            assert_eq!(
                appended.header("location"),
                location,
                "case {case:?}: the answer must name the session's own address, got {:?}",
                appended.header("location")
            );
            sent = last + 1;
        }

        // The close: the digest of the whole blob, with its last bytes where the row sends
        // them.
        let closed = registry_call(
            &router,
            "PUT",
            &format!("{location}?digest={digest}"),
            Some(&credential),
            None,
            &content[sent..],
        )
        .await;
        assert_eq!(
            closed.status,
            201,
            "case {case:?}: closing the session must create the blob, got {} with {:?}",
            closed.status,
            closed.body()
        );
        assert_eq!(
            closed.header(CONTENT_DIGEST_HEADER),
            digest,
            "case {case:?}: the close must state the digest the registry computed, got {:?}",
            closed.header(CONTENT_DIGEST_HEADER)
        );
        assert_eq!(
            closed.header("location"),
            format!(
                "https://{}/v2/{repository}/blobs/{digest}",
                registry_host_in(REGION)
            ),
            "case {case:?}: the close must name the blob's own address, got {:?}",
            closed.header("location")
        );

        // What the push landed, read back every way this registry serves a blob.
        let head = registry_call(
            &router,
            "HEAD",
            &format!("/v2/{repository}/blobs/{digest}"),
            Some(&credential),
            None,
            &[],
        )
        .await;
        assert_eq!(
            (head.status, head.header("content-length")),
            (200, length.to_string().as_str()),
            "case {case:?}: the pushed blob must be reported at its own length, got {} with \
             {:?}",
            head.status,
            head.body()
        );
        assert_eq!(
            head.header(CONTENT_DIGEST_HEADER),
            digest,
            "case {case:?}: the blob read must state its digest, got {:?}",
            head.header(CONTENT_DIGEST_HEADER)
        );
        let fetched = registry_call(
            &router,
            "GET",
            &format!("/v2/{repository}/blobs/{digest}"),
            Some(&credential),
            None,
            &[],
        )
        .await;
        // ECR answers a blob `GET` with the address the bytes are fetched FROM, so what the
        // push landed is read by following it.
        assert_eq!(
            fetched.status, 307,
            "case {case:?}: a GET of the pushed blob must redirect to its download address, \
             got {} with {:?}",
            fetched.status,
            fetched.body()
        );
        let (status, served) = fetch_url(&router, case, fetched.header("location")).await;
        assert_eq!(
            (status, served.len()),
            (200, length),
            "case {case:?}: following the redirect must serve the blob's bytes, got {status} \
             of {} bytes",
            served.len()
        );
        assert!(
            served == content,
            "case {case:?}: the blob served must be the bytes pushed, got {} bytes differing",
            served
                .iter()
                .zip(&content)
                .filter(|(served, pushed)| served != pushed)
                .count()
        );

        // And the control plane reports the very same layer.
        assert_eq!(
            reported_layer(&router, case, repository, &digest).await,
            (
                "AVAILABLE".to_string(),
                Some(i64::try_from(length).expect("a test blob fits in an i64"))
            ),
            "case {case:?}: a registry-pushed blob must be an available layer of its size"
        );
        let granted = ok(
            &router,
            case,
            "GetDownloadUrlForLayer",
            &json!({"repositoryName": repository, "layerDigest": digest}),
        )
        .await;
        let url = at(&granted, "/downloadUrl")
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a download URL must be handed out"))
            .to_string();
        let (status, served) = fetch_url(&router, case, &url).await;
        assert_eq!(
            (status, served.len()),
            (200, length),
            "case {case:?}: the layer download must serve the pushed bytes, got {status} of {} \
             bytes",
            served.len()
        );
        assert!(
            served == content,
            "case {case:?}: the layer download must serve exactly the bytes pushed"
        );
    }
}

/// A client that sends a blob and its digest in the opening `POST` pushes the whole blob in
/// that one request — the other thing the uploads endpoint serves.
#[tokio::test]
async fn a_blob_pushed_in_the_opening_post_lands_in_one_request() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "push-monolithic";
    ok(
        &router,
        "monolithic",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;

    // (case, the blob's length)
    let rows = [("a small blob", 16usize), ("a larger blob", 70_000usize)];
    for (case, length) in &rows {
        let content = blob_bytes(case, *length);
        let digest = layer_digest(&content);
        let pushed = registry_call(
            &router,
            "POST",
            &format!("/v2/{repository}/blobs/uploads/?digest={digest}"),
            Some(&credential),
            None,
            &content,
        )
        .await;
        assert_eq!(
            pushed.status,
            201,
            "case {case:?}: a push carrying the digest must create the blob, got {} with {:?}",
            pushed.status,
            pushed.body()
        );
        assert_eq!(
            pushed.header(CONTENT_DIGEST_HEADER),
            digest,
            "case {case:?}: the push must state the digest the registry computed, got {:?}",
            pushed.header(CONTENT_DIGEST_HEADER)
        );
        assert_eq!(
            reported_layer(&router, case, repository, &digest).await,
            (
                "AVAILABLE".to_string(),
                Some(i64::try_from(*length).expect("a test blob fits in an i64"))
            ),
            "case {case:?}: the blob pushed in one request must be an available layer"
        );
    }
}

/// Upload STATUS and upload CANCELLATION are endpoints the registry API defines and ECR does
/// not implement: a request to an open session with any method but the two that carry a push
/// on finds no route at all — a plain `404` rather than the registry API's error document or
/// a method refusal — and the session it addressed is left exactly as it stood, so the push
/// still closes with the blob it was sent.
///
/// The rows are the methods such a request arrives with: the `GET` an upload-status probe
/// uses, the `HEAD` of the same address, and the `DELETE` a cancellation uses.
#[tokio::test]
async fn an_upload_session_serves_neither_status_nor_cancellation() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "session-unserved-methods";
    ok(
        &router,
        "unserved",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;

    let content = blob_bytes(repository, 1024);
    let digest = layer_digest(&content);
    let opened = registry_call(
        &router,
        "POST",
        &format!("/v2/{repository}/blobs/uploads/"),
        Some(&credential),
        None,
        &[],
    )
    .await;
    assert_eq!(
        opened.status,
        202,
        "a session must open before its unserved methods are probed, got {} with {:?}",
        opened.status,
        opened.body()
    );
    let location = opened.header("location").to_string();
    let appended = registry_call(
        &router,
        "PATCH",
        &location,
        Some(&credential),
        Some("0-1023"),
        &content,
    )
    .await;
    assert_eq!(
        appended.status,
        201,
        "the session must take the blob's only chunk, got {} with {:?}",
        appended.status,
        appended.body()
    );

    // (case, the method, whether the answer carries the body a GET of it would)
    let rows: &[(&str, &str, bool)] = &[
        ("the GET an upload-status probe uses", "GET", true),
        ("the HEAD of the same address", "HEAD", false),
        ("the DELETE a cancellation uses", "DELETE", true),
    ];
    for (case, method, with_body) in rows {
        let answered = registry_call(&router, method, &location, Some(&credential), None, &[]).await;
        assert_eq!(
            (answered.status, answered.code().as_str()),
            (404, ""),
            "case {case:?}: expected a route this registry never registered, got {} with {:?}",
            answered.status,
            answered.body()
        );
        if *with_body {
            assert_eq!(
                answered.body(),
                "404 page not found\n",
                "case {case:?}: expected the sentence a server writes for an unregistered \
                 path, got {:?}",
                answered.body()
            );
        }
    }

    // Nothing the probes did moved the session on: it closes with the blob it was sent.
    let closed = registry_call(
        &router,
        "PUT",
        &format!("{location}?digest={digest}"),
        Some(&credential),
        None,
        &[],
    )
    .await;
    assert_eq!(
        closed.status,
        201,
        "the probed session must still close with the blob it holds, got {} with {:?}",
        closed.status,
        closed.body()
    );
    assert_eq!(
        reported_layer(&router, "unserved", repository, &digest).await,
        ("AVAILABLE".to_string(), Some(1024)),
        "the blob the closed session assembled must be an available layer"
    );
}

/// Every leg of a push refuses what it cannot take, in the registry API's own envelope —
/// and a refusal stores nothing: the session it attacked still closes afterwards with the
/// blob it was sent.
#[tokio::test]
async fn a_refused_push_leg_changes_nothing_the_session_holds() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "push-refusals";
    ok(
        &router,
        "refusals",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;

    let content = blob_bytes(repository, CHUNK_MIN_LENGTH + 300);
    let length = content.len();
    // Where the first chunk ends: a chunk another follows carries at least the floor, so the
    // session's own offsets are counted from there.
    let first = CHUNK_MIN_LENGTH;
    let digest = layer_digest(&content);
    let opened = registry_call(
        &router,
        "POST",
        &format!("/v2/{repository}/blobs/uploads/"),
        Some(&credential),
        None,
        &[],
    )
    .await;
    assert_eq!(
        opened.status,
        202,
        "a session must open before its legs are probed, got {} with {:?}",
        opened.status,
        opened.body()
    );
    let location = opened.header("location").to_string();
    let appended = registry_call(
        &router,
        "PATCH",
        &location,
        Some(&credential),
        Some(&format!("0-{}", first - 1)),
        &content[..first],
    )
    .await;
    assert_eq!(
        appended.status,
        201,
        "the session must take its first chunk, got {} with {:?}",
        appended.status,
        appended.body()
    );
    let elsewhere = format!("/v2/{repository}/blobs/uploads/00000000-0000-0000-0000-000000000000");
    let wrong_digest =
        "sha256:0000000000000000000000000000000000000000000000000000000000000000".to_string();

    let rows: Vec<RefusedLeg> = vec![
        RefusedLeg {
            case: "a chunk that does not carry on from where the session stands",
            method: "PATCH",
            path: location.clone(),
            body: content[first + 100..first + 200].to_vec(),
            range: Some(format!("{}-{}", first + 100, first + 199)),
            authorized: true,
            status: 416,
            code: "BLOB_UPLOAD_INVALID",
        },
        RefusedLeg {
            case: "a declared range spanning more bytes than the request carries",
            method: "PATCH",
            path: location.clone(),
            body: content[first..first + 100].to_vec(),
            range: Some(format!("{}-{}", first, first + 199)),
            authorized: true,
            status: 400,
            code: "SIZE_INVALID",
        },
        RefusedLeg {
            case: "a session this registry never opened",
            method: "PATCH",
            path: elsewhere.clone(),
            body: content[first..first + 100].to_vec(),
            range: Some(format!("{}-{}", first, first + 99)),
            authorized: true,
            status: 404,
            code: "BLOB_UPLOAD_UNKNOWN",
        },
        RefusedLeg {
            case: "a close naming a digest that is not the content's",
            method: "PUT",
            path: format!("{location}?digest={wrong_digest}"),
            body: Vec::new(),
            range: None,
            authorized: true,
            status: 400,
            code: "BLOB_UPLOAD_INVALID",
        },
        RefusedLeg {
            case: "a close naming no digest at all",
            method: "PUT",
            path: location.clone(),
            body: Vec::new(),
            range: None,
            authorized: true,
            status: 400,
            code: "DIGEST_INVALID",
        },
        RefusedLeg {
            case: "a session opened against a repository this registry does not hold",
            method: "POST",
            path: "/v2/no-such-repository/blobs/uploads/".to_string(),
            body: Vec::new(),
            range: None,
            authorized: true,
            status: 404,
            code: "NAME_UNKNOWN",
        },
        RefusedLeg {
            case: "a push presenting no credential this registry minted",
            method: "POST",
            path: format!("/v2/{repository}/blobs/uploads/"),
            body: Vec::new(),
            range: None,
            authorized: false,
            status: 401,
            // ECR refuses a credential in its own plain sentence rather than in the
            // registry API's error document, so no code is stated.
            code: "",
        },
    ];

    for row in &rows {
        let case = row.case;
        let refused = registry_call(
            &router,
            row.method,
            &row.path,
            row.authorized.then_some(credential.as_str()),
            row.range.as_deref(),
            &row.body,
        )
        .await;
        assert_eq!(
            refused.status, row.status,
            "case {case:?}: expected HTTP {}, got {} with {:?}",
            row.status,
            refused.status,
            refused.body()
        );
        assert_eq!(
            refused.code(),
            row.code,
            "case {case:?}: expected the code {}, got {:?}",
            row.code,
            refused.body()
        );
        // Every refusal of a REQUEST is the registry API's own error document; a refusal of
        // the CREDENTIAL is ECR's own sentence, which states no code at all.
        if !row.code.is_empty() {
            assert_eq!(
                refused.header("content-type"),
                REGISTRY_JSON,
                "case {case:?}: expected the registry's own error document, got {:?}",
                refused.header("content-type")
            );
        }
    }

    // Nothing above moved the session on: it still holds its first chunk, takes the rest and
    // closes with the blob it was sent.
    let rest = registry_call(
        &router,
        "PATCH",
        &location,
        Some(&credential),
        Some(&format!("{first}-{}", length - 1)),
        &content[first..],
    )
    .await;
    assert_eq!(
        (rest.status, rest.header("range")),
        (201, format!("0-{}", length - 1).as_str()),
        "the session must take the rest of the blob where it stood, got {} with {:?}",
        rest.status,
        rest.body()
    );
    let closed = registry_call(
        &router,
        "PUT",
        &format!("{location}?digest={digest}"),
        Some(&credential),
        None,
        &[],
    )
    .await;
    assert_eq!(
        closed.status,
        201,
        "the session must still close with the blob it was sent, got {} with {:?}",
        closed.status,
        closed.body()
    );
    assert_eq!(
        reported_layer(&router, "refusals", repository, &digest).await,
        (
            "AVAILABLE".to_string(),
            Some(i64::try_from(length).expect("a test layer fits in an i64"))
        ),
        "the blob assembled across the refusals must be an available layer of its own length"
    );
}

/// A layer is CONTENT-ADDRESSED, so pushing one the repository already holds is the same
/// answer as pushing it the first time — whichever plane put it there.
#[tokio::test]
async fn pushing_a_blob_the_repository_already_holds_answers_the_same_creation() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "push-already-held";
    ok(
        &router,
        "already-held",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;

    let content = blob_bytes(repository, 321);
    let digest = layer_digest(&content);
    for attempt in ["the first push", "the same blob pushed again"] {
        let pushed = registry_call(
            &router,
            "POST",
            &format!("/v2/{repository}/blobs/uploads/?digest={digest}"),
            Some(&credential),
            None,
            &content,
        )
        .await;
        assert_eq!(
            (pushed.status, pushed.header(CONTENT_DIGEST_HEADER)),
            (201, digest.as_str()),
            "case {attempt:?}: the blob must be created at its digest, got {} with {:?}",
            pushed.status,
            pushed.body()
        );
        assert_eq!(
            reported_layer(&router, attempt, repository, &digest).await,
            ("AVAILABLE".to_string(), Some(321)),
            "case {attempt:?}: the repository must hold exactly that layer"
        );
    }
}
