// SPDX-License-Identifier: CC0-1.0

//! The grammar an `imageIds` entry's `imageDigest` is held to, and what an entry outside it is
//! reported as, end to end over the wire.
//!
//! RULE: an `imageIds` entry whose `imageDigest` is not a content digest of the form ECR states
//! for one — an algorithm token of at most 20 characters, a colon, and at most 128 hex digits —
//! is reported as that entry's own `InvalidImageDigest` failure, with the fixed sentence quoting
//! the very expression the digest had to satisfy, while every other entry of the same request is
//! carried out. A digest INSIDE the grammar that addresses no stored manifest is a different
//! answer: nothing of this repository answers to it, which is `ImageNotFound`.
//!
//! The rows differ along what the rule generalises over: the KIND of value a digest can fail to
//! be — hex that is not hex, a missing half, a character the algorithm token does not admit, and
//! each half one character past the length its bound allows — rather than along one digest's
//! spelling. The last row is the control: a well-formed digest nothing was pushed under.
//!
//! `ImageFailureCode` carries `InvalidImageDigest` for exactly this
//! (`smithy_query(query="shape", shape="ImageFailureCode")`); the sentence and its expression are
//! the service's recorded behaviour, so both are spelled out literally here — as a client pinned
//! to them spells them — and a change in either fails this suite.

use serde_json::{json, Value};

use crate::wire::{at, emulator, ok};

/// The `ImageFailureCode` an entry outside the grammar is reported under.
const INVALID_IMAGE_DIGEST: &str = "InvalidImageDigest";

/// The `ImageFailureCode` an entry inside the grammar that addresses nothing is reported under.
const IMAGE_NOT_FOUND: &str = "ImageNotFound";

/// The one sentence reported beside [`INVALID_IMAGE_DIGEST`]: the expression an image digest has
/// to satisfy, with both of its length bounds, and nothing of the request.
const INVALID_IMAGE_DIGEST_REASON: &str = "Invalid request parameters: image digest should \
     satisfy the regex '[a-zA-Z0-9-_+.]{1,20}:[a-fA-F0-9]{1,128}'";

/// The one sentence reported beside [`IMAGE_NOT_FOUND`].
const IMAGE_NOT_FOUND_REASON: &str = "Requested image not found";

/// A manifest that declares the one layer an image has to have, with a descriptor naming no
/// blob — so the push needs no blob uploaded first, and what is under test is how an entry is
/// REPORTED rather than what a repository holds.
fn manifest(mark: &str) -> String {
    json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "layers": [{"size": 1}],
        "mark": mark,
    })
    .to_string()
}

#[tokio::test]
async fn a_digest_outside_the_grammar_is_reported_with_the_expression_it_had_to_satisfy() {
    let router = emulator();
    let over_long_algorithm = format!("{}:abcdef", "a".repeat(21));
    let over_long_hex = format!("sha256:{}", "a".repeat(129));
    let absent_digest = format!("sha256:{}", "0".repeat(64));

    // (case, the digest the entry names, the failure class it can only be answered as)
    let rows: Vec<(&str, String, &str)> = vec![
        (
            "hex that is not hex",
            "sha256:zz-not-a-hex-digest".to_string(),
            INVALID_IMAGE_DIGEST,
        ),
        ("no colon at all", "sha256".to_string(), INVALID_IMAGE_DIGEST),
        (
            "no hex after the colon",
            "sha256:".to_string(),
            INVALID_IMAGE_DIGEST,
        ),
        (
            "no algorithm before the colon",
            ":abcdef".to_string(),
            INVALID_IMAGE_DIGEST,
        ),
        (
            "a character the algorithm token does not admit",
            "sha/256:abcdef".to_string(),
            INVALID_IMAGE_DIGEST,
        ),
        (
            "an algorithm token one character past its bound",
            over_long_algorithm,
            INVALID_IMAGE_DIGEST,
        ),
        (
            "hex one character past its bound",
            over_long_hex,
            INVALID_IMAGE_DIGEST,
        ),
        (
            // The control: inside the grammar, so the repository simply holds nothing
            // under it.
            "a well-formed digest nothing was pushed under",
            absent_digest,
            IMAGE_NOT_FOUND,
        ),
    ];

    for (index, (case, digest, code)) in rows.iter().enumerate() {
        // A fresh repository per row, holding one tagged image: the entry named BESIDE the
        // failing one, which the request must still carry out.
        let repository = format!("digest-grammar-{index}");
        ok(
            &router,
            case,
            "CreateRepository",
            &json!({"repositoryName": repository}),
        )
        .await;
        let pushed = ok(
            &router,
            case,
            "PutImage",
            &json!({
                "repositoryName": repository,
                "imageManifest": manifest(case),
                "imageTag": "toss",
            }),
        )
        .await;
        let tossed = at(&pushed, "/image/imageId/imageDigest");

        let answer = ok(
            &router,
            case,
            "BatchDeleteImage",
            &json!({
                "repositoryName": repository,
                "imageIds": [{"imageDigest": digest}, {"imageTag": "toss"}],
            }),
        )
        .await;

        // The failing entry is reported on its own, echoed exactly as the request wrote it,
        // under the class and the sentence of its own failure.
        assert_eq!(
            at(&answer, "/failures"),
            json!([{
                "imageId": {"imageDigest": digest},
                "failureCode": code,
                "failureReason": if *code == INVALID_IMAGE_DIGEST {
                    INVALID_IMAGE_DIGEST_REASON
                } else {
                    IMAGE_NOT_FOUND_REASON
                },
            }]),
            "case {case:?}: expected one {code} failure for {digest:?}, got {answer}"
        );
        // And the entry beside it was still acted on: the tagged image is gone.
        assert_eq!(
            at(&answer, "/imageIds"),
            json!([{"imageDigest": tossed, "imageTag": "toss"}]),
            "case {case:?}: expected the tagged image beside it to be deleted, got {answer}"
        );
        let listed = ok(
            &router,
            case,
            "ListImages",
            &json!({"repositoryName": repository}),
        )
        .await;
        assert_eq!(
            at(&listed, "/imageIds"),
            Value::Array(Vec::new()),
            "case {case:?}: expected the repository to hold no image afterwards, got {listed}"
        );
    }
}
