// SPDX-License-Identifier: CC0-1.0

//! The part-size floor a layer upload is CLOSED against, over the wire on both planes a
//! layer reaches this registry on.
//!
//! The RULE asserted over the table below: **every part of a layer upload except the LAST
//! must carry at least 5 MiB — "Layer parts must be at least 5 MiB in size"
//! (`LayerPartTooSmallException`, the error `CompleteLayerUpload` declares for it) — so an
//! upload whose earlier parts are smaller is refused when it is closed, registers no layer,
//! and leaves the digest it claimed addressing nothing: `BatchCheckLayerAvailability`
//! reports it `UNAVAILABLE`.** Each part is ACCEPTED as it arrives, because a part is only
//! known to be non-final once another follows it; it is the close that answers for the cut.
//!
//! One rule, asked at both closes: the control plane's `CompleteLayerUpload` answers it with
//! the error it models, and the registry endpoint's `PUT` of an upload session with the
//! distribution `BLOB_UPLOAD_INVALID` document — the same sentence either way.
//!
//! The rows differ along what the rule generalises over: how many parts the cut has, where
//! the short part sits in it (nowhere, first, in the middle, last), and how far from the
//! floor it is — one byte under it, one byte over it, and far below.

use bytes::Bytes;
use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::registry_v2_pull::given_credential;
use crate::wire::{at, emulator, layer_digest, ok, refused, registry_host_in, REGION};

/// The smallest a layer part may be unless it is the LAST one of its upload: "Layer parts
/// must be at least 5 MiB in size" (`LayerPartTooSmallException`'s own documentation,
/// `smithy_query(query="doc", shape="LayerPartTooSmallException",
/// model_path="services/service-com-amazonaws-ecr-amazonec2containerregistry-v20150921/smithy-model/com-amazonaws-ecr-amazonec2containerregistry-v20150921.json")`).
/// Spelled out here rather than imported, so a wrong floor in the implementation fails this
/// suite.
const FLOOR: usize = 5 * 1024 * 1024;

/// The sentence both planes refuse such a close with. Fixed text: ECR states the rule and
/// names neither the part nor its size.
const TOO_SMALL: &str = "All layer parts except the last part should be at least 5MB";

/// One row: how a client cuts its layer up, and whether the close of that upload is refused.
struct Cut {
    /// What this row is, named by every assertion it makes.
    case: &'static str,
    /// The repository suffix this row pushes into, so each row pushes into its own.
    repository: &'static str,
    /// The sizes of the parts, in the order they are sent.
    parts: &'static [usize],
    /// Whether the close is refused for the part-size floor.
    refused: bool,
}

/// The cuts the rule is asserted over.
const CUTS: &[Cut] = &[
    Cut {
        case: "one part, which is the last and may be as small as ECR admits",
        repository: "one-short-part",
        // Two bytes is the smallest part the API's own range rule admits
        // (`UploadLayerPart` requires `partFirstByte` smaller than `partLastByte`).
        parts: &[2],
        refused: false,
    },
    Cut {
        case: "two parts far below the floor",
        repository: "two-tiny-parts",
        parts: &[1024, 1024],
        refused: true,
    },
    Cut {
        case: "a part at the floor followed by the remainder",
        repository: "floor-then-remainder",
        parts: &[FLOOR, 7],
        refused: false,
    },
    Cut {
        case: "a first part one byte under the floor",
        repository: "one-byte-under",
        parts: &[FLOOR - 1, 2],
        refused: true,
    },
    Cut {
        case: "a first part one byte over the floor",
        repository: "one-byte-over",
        parts: &[FLOOR + 1, 2],
        refused: false,
    },
    Cut {
        case: "a short part in the MIDDLE of the cut",
        repository: "short-in-the-middle",
        parts: &[FLOOR, 1024, 1024],
        refused: true,
    },
];

/// Deterministic layer bytes of `length`, keyed by `seed` so two rows push different content.
fn layer_bytes(seed: &str, length: usize) -> Vec<u8> {
    let base = seed.bytes().fold(11u32, |held, byte| {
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

/// The offsets `parts` cuts a layer into: `(first, last)` per part, in the order they are
/// sent.
fn offsets(parts: &[usize]) -> Vec<(usize, usize)> {
    let mut sent = 0usize;
    parts
        .iter()
        .map(|size| {
            let first = sent;
            sent += size;
            (first, sent)
        })
        .collect()
}

/// What `BatchCheckLayerAvailability` reports for `digest` in `repository`.
async fn availability(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    digest: &str,
) -> Value {
    let checked = ok(
        router,
        case,
        "BatchCheckLayerAvailability",
        &json!({"repositoryName": repository, "layerDigests": [digest]}),
    )
    .await;
    at(&checked, "/layers/0/layerAvailability")
}

/// Create `repository` and answer the upload id `InitiateLayerUpload` opened against it.
async fn given_upload(router: &MultiServiceRouter, case: &str, repository: &str) -> String {
    ok(
        router,
        case,
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    let opened = ok(
        router,
        case,
        "InitiateLayerUpload",
        &json!({"repositoryName": repository}),
    )
    .await;
    opened["uploadId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: InitiateLayerUpload must hand back an uploadId"))
        .to_string()
}

/// The control plane's push sequence: every part through `UploadLayerPart`, then the
/// `CompleteLayerUpload` the row expects to be refused or served.
#[tokio::test]
async fn the_api_close_answers_for_the_cut_the_client_sent() {
    let router = emulator();

    for cut in CUTS {
        let case = cut.case;
        let repository = format!("api-{}", cut.repository);
        let upload_id = given_upload(&router, case, &repository).await;
        let content = layer_bytes(cut.repository, cut.parts.iter().sum());
        let digest = layer_digest(&content);

        // Every part is ACCEPTED as it arrives: what the cut is only becomes a question at
        // the close.
        for (first, end) in offsets(cut.parts) {
            let answer = ok(
                &router,
                case,
                "UploadLayerPart",
                &json!({
                    "repositoryName": repository,
                    "uploadId": upload_id,
                    "partFirstByte": first,
                    "partLastByte": end - 1,
                    "layerPartBlob": aws_smithy_types::base64::encode(&content[first..end]),
                }),
            )
            .await;
            assert_eq!(
                at(&answer, "/lastByteReceived"),
                json!(end - 1),
                "case {case:?}: the part at byte {first} must be accepted where it was sent, \
                 got {answer:?}"
            );
        }

        let completion = json!({
            "repositoryName": repository,
            "uploadId": upload_id,
            "layerDigests": [digest.clone()],
        });
        if cut.refused {
            let body = refused(
                &router,
                case,
                "CompleteLayerUpload",
                &completion,
                "LayerPartTooSmallException",
            )
            .await;
            assert_eq!(
                body["message"].as_str(),
                Some(TOO_SMALL),
                "case {case:?}: expected the sentence ECR states the floor with, got {body:?}"
            );
            assert_eq!(
                availability(&router, case, &repository, &digest).await,
                json!("UNAVAILABLE"),
                "case {case:?}: a refused close registers no layer, so the digest addresses \
                 nothing"
            );
        } else {
            let completed = ok(&router, case, "CompleteLayerUpload", &completion).await;
            assert_eq!(
                completed["layerDigest"].as_str(),
                Some(digest.as_str()),
                "case {case:?}: the close must register the layer under the digest of its \
                 bytes, got {completed:?}"
            );
            assert_eq!(
                availability(&router, case, &repository, &digest).await,
                json!("AVAILABLE"),
                "case {case:?}: the registered layer must be available"
            );
        }
    }
}

/// The registry endpoint's own upload session: the same cuts through `PATCH`, then the `PUT`
/// that closes the session — refused in the distribution error document for the same rule.
#[tokio::test]
async fn the_registry_session_close_answers_for_the_cut_the_client_sent() {
    let router = emulator();
    let credential = given_credential(&router).await;

    for cut in CUTS {
        let case = cut.case;
        let repository = format!("registry-{}", cut.repository);
        ok(
            &router,
            case,
            "CreateRepository",
            &json!({"repositoryName": repository}),
        )
        .await;
        let content = layer_bytes(cut.repository, cut.parts.iter().sum());
        let digest = layer_digest(&content);

        let opened = session_call(
            &router,
            "POST",
            &format!("/v2/{repository}/blobs/uploads/"),
            &credential,
            None,
            &[],
        )
        .await;
        assert_eq!(
            opened.0, 202,
            "case {case:?}: opening a session must be accepted, got {} with {:?}",
            opened.0, opened.2
        );
        let location = opened.1;
        assert_eq!(
            opened.3,
            FLOOR.to_string(),
            "case {case:?}: the session must state the smallest non-final chunk it accepts, \
             got {:?}",
            opened.3
        );

        for (first, end) in offsets(cut.parts) {
            let appended = session_call(
                &router,
                "PATCH",
                &location,
                &credential,
                Some(&format!("{first}-{}", end - 1)),
                &content[first..end],
            )
            .await;
            assert_eq!(
                appended.0, 201,
                "case {case:?}: the chunk at byte {first} must be accepted where it was sent, \
                 got {} with {:?}",
                appended.0, appended.2
            );
        }

        let closed = session_call(
            &router,
            "PUT",
            &format!("{location}?digest={digest}"),
            &credential,
            None,
            &[],
        )
        .await;
        if cut.refused {
            assert_eq!(
                closed.0, 400,
                "case {case:?}: expected the close to be refused, got {} with {:?}",
                closed.0, closed.2
            );
            let document: Value = serde_json::from_str(&closed.2).unwrap_or_else(|error| {
                panic!("case {case:?}: the refusal must be the registry's own document ({error}): {:?}", closed.2)
            });
            assert_eq!(
                (
                    document["errors"][0]["code"].as_str(),
                    document["errors"][0]["message"].as_str()
                ),
                (Some("BLOB_UPLOAD_INVALID"), Some(TOO_SMALL)),
                "case {case:?}: expected the distribution refusal for the floor, got {:?}",
                closed.2
            );
            assert_eq!(
                availability(&router, case, &repository, &digest).await,
                json!("UNAVAILABLE"),
                "case {case:?}: a refused close commits nothing, so the digest addresses \
                 nothing"
            );
        } else {
            assert_eq!(
                closed.0, 201,
                "case {case:?}: expected the close to create the blob, got {} with {:?}",
                closed.0, closed.2
            );
            assert_eq!(
                availability(&router, case, &repository, &digest).await,
                json!("AVAILABLE"),
                "case {case:?}: the committed blob must be an available layer"
            );
        }
    }
}

/// One request to the registry endpoint as a container client makes it, answering the status,
/// the `Location` it named, its body as text and the smallest chunk it stated.
async fn session_call(
    router: &MultiServiceRouter,
    method: &str,
    path: &str,
    credential: &str,
    content_range: Option<&str>,
    body: &[u8],
) -> (u16, String, String, String) {
    let mut request = ::http::Request::builder()
        .method(method)
        .uri(path)
        .header("host", registry_host_in(REGION))
        .header("authorization", credential);
    if let Some(content_range) = content_range {
        request = request.header("content-range", content_range);
    }
    let request = request
        .body(Bytes::copy_from_slice(body))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let header = |name: &str| {
        response
            .headers()
            .get(name)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default()
            .to_string()
    };
    let location = header("location");
    let chunk_min = header("oci-chunk-min-length");
    let text = String::from_utf8_lossy(&response.into_body()).to_string();
    (status, location, text, chunk_min)
}
