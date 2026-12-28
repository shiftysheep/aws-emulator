// SPDX-License-Identifier: CC0-1.0

//! What a push has to hand this registry as an `imageManifest`, end to end over the wire.
//!
//! RULE: a push stores an IMAGE, and an image is made of layers — an image manifest declares
//! them (`layers`, or `fsLayers` for a V2 schema 1 document) and a manifest list declares the
//! child manifests that carry them — so a document declaring neither is refused with HTTP 400
//! `InvalidParameterException` stating the constraint it failed, and NOTHING is stored: a text
//! that is no JSON object fails `Invalid JSON syntax`, and a readable document declaring no
//! layer fails `Image has to have at least 1 layer`.
//!
//! The suite is a TABLE whose rows differ along what the rule generalises over: which member
//! declares the content and how many entries it carries, whether the document is an image
//! manifest or a list, how the document fails to be a JSON object, and how long it is. The
//! recorded instances — a one-character document and an image manifest whose layer list is
//! empty — are two of the rows, marked as such. Every case goes through the router, so each
//! exercises routing, the boundary validator, the handler and the persisted state, which the
//! listing of the repository reads back.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::wire::{call, emulator, given_layer, ok};

/// The error code ECR states a refused parameter with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The whole clause, written out literally: the point of this suite is that the service
/// builds exactly this from the request, so computing it from the implementation would
/// assert nothing.
fn clause(constraint: &str) -> String {
    format!("Invalid parameter at 'ImageManifest' failed to satisfy constraint: '{constraint}'")
}

/// The identifiers the repository's listing reports, as `(digest, tag)` pairs.
async fn listed(router: &MultiServiceRouter, case: &str, repository: &str) -> Vec<Value> {
    let listing = ok(
        router,
        case,
        "ListImages",
        &json!({"repositoryName": repository}),
    )
    .await;
    listing["imageIds"]
        .as_array()
        .cloned()
        .unwrap_or_default()
}

/// A document declaring a layer of its own, or the child manifests that carry layers, is
/// stored and listed; one declaring neither is refused in ECR's own clause and the
/// repository is left holding nothing.
#[tokio::test]
async fn a_push_stores_only_a_document_that_declares_an_image() {
    let router = emulator();
    let repository = "manifest-contract";
    ok(
        &router,
        "the repository every row pushes into",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    // The one blob the accepted rows name, in the repository first: a manifest cannot be
    // pushed before every blob it references is there.
    let layer_bytes = b"the layer the accepted manifests declare".to_vec();
    let layer = given_layer(&router, "the declared layer", repository, &layer_bytes).await;
    let descriptor = json!({
        "mediaType": "application/vnd.oci.image.layer.v1.tar+gzip",
        "digest": layer,
        "size": layer_bytes.len(),
    });
    let child = format!("sha256:{}", "c".repeat(64));

    // (case, the document pushed, the constraint it fails — none where it declares an image)
    let rows: Vec<(&str, String, Option<&str>)> = vec![
        (
            "an image manifest declaring one layer",
            json!({
                "schemaVersion": 2,
                "mediaType": "application/vnd.oci.image.manifest.v1+json",
                "layers": [descriptor],
            })
            .to_string(),
            None,
        ),
        (
            "an image manifest declaring the same layer three times",
            json!({
                "schemaVersion": 2,
                "mediaType": "application/vnd.docker.distribution.manifest.v2+json",
                "layers": [descriptor, descriptor, descriptor],
            })
            .to_string(),
            None,
        ),
        (
            "a V2 schema 1 manifest, whose layers are fsLayers",
            json!({"schemaVersion": 1, "name": "app", "fsLayers": [{"blobSum": layer}]})
                .to_string(),
            None,
        ),
        (
            "a manifest list, whose children carry the layers",
            json!({
                "schemaVersion": 2,
                "mediaType": "application/vnd.oci.image.index.v1+json",
                "manifests": [{"digest": child, "size": 11}],
            })
            .to_string(),
            None,
        ),
        (
            "a layer descriptor naming no blob, which is still a declared layer",
            json!({"schemaVersion": 2, "layers": [{"size": 7}]}).to_string(),
            None,
        ),
        (
            // The recorded instance: an image manifest whose layer list is empty.
            "an image manifest whose layer list is empty",
            json!({
                "schemaVersion": 2,
                "mediaType": "application/vnd.oci.image.manifest.v1+json",
                "layers": [],
            })
            .to_string(),
            Some("Image has to have at least 1 layer"),
        ),
        (
            "a configuration descriptor and no layer at all",
            json!({"schemaVersion": 2, "config": {"digest": layer, "size": 3}}).to_string(),
            Some("Image has to have at least 1 layer"),
        ),
        (
            "an empty fsLayers list",
            json!({"schemaVersion": 1, "name": "app", "fsLayers": []}).to_string(),
            Some("Image has to have at least 1 layer"),
        ),
        (
            "a manifest list referencing no manifest",
            json!({"schemaVersion": 2, "manifests": []}).to_string(),
            Some("Image has to have at least 1 layer"),
        ),
        (
            "a document stating nothing but its schema version",
            json!({"schemaVersion": 2}).to_string(),
            Some("Image has to have at least 1 layer"),
        ),
        (
            "an empty JSON object",
            "{}".to_string(),
            Some("Image has to have at least 1 layer"),
        ),
        (
            "a layers member that is no array",
            json!({"schemaVersion": 2, "layers": "sha256:none"}).to_string(),
            Some("Image has to have at least 1 layer"),
        ),
        (
            // The recorded instance: the shortest document the modelled `@length(min: 1)`
            // admits.
            "one character, the shortest document the model admits",
            "{".to_string(),
            Some("Invalid JSON syntax"),
        ),
        (
            "a JSON array rather than an object",
            json!([{"layers": [{"size": 1}]}]).to_string(),
            Some("Invalid JSON syntax"),
        ),
        (
            "a JSON string rather than an object",
            json!("layers").to_string(),
            Some("Invalid JSON syntax"),
        ),
        (
            "a long text that is no JSON at all",
            "n".repeat(4096),
            Some("Invalid JSON syntax"),
        ),
    ];

    let mut stored = 0usize;
    for (index, (case, manifest, constraint)) in rows.iter().enumerate() {
        let answer = call(
            &router,
            "PutImage",
            &json!({
                "repositoryName": repository,
                "imageManifest": manifest,
                "imageTag": format!("v{index}"),
            }),
        )
        .await;

        match constraint {
            None => {
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: a document declaring an image is stored, got {} with {:?}",
                    answer.status, answer.body
                );
                stored += 1;
            }
            Some(constraint) => {
                assert_eq!(
                    answer.status, 400,
                    "case {case:?}: expected HTTP 400, got {} with {:?}",
                    answer.status, answer.body
                );
                assert_eq!(
                    answer.error_code(),
                    INVALID_PARAMETER,
                    "case {case:?}: expected {INVALID_PARAMETER}, got {:?}",
                    answer.body
                );
                assert_eq!(
                    answer.message(),
                    clause(constraint),
                    "case {case:?}: expected {:?}, got {:?}",
                    clause(constraint),
                    answer.message()
                );
            }
        }

        // Every refused push stored nothing: the repository holds exactly the images the
        // accepted rows put in it, so a refusal is visible in the listing too.
        let identifiers = listed(&router, case, repository).await;
        assert_eq!(
            identifiers.len(),
            stored,
            "case {case:?}: expected {stored} stored image(s), got {identifiers:?}"
        );
    }
}

/// A repository whose only push was refused holds no image at all: the listing reports no
/// identifier, and neither does the metadata read.
#[tokio::test]
async fn a_repository_whose_push_was_refused_lists_no_image() {
    let router = emulator();
    let repository = "refused-push";
    ok(
        &router,
        "the repository the refused push names",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;

    // The rows differ in the tag the refused push carried, which changes nothing about what
    // the repository holds afterwards.
    for (case, tag) in [
        ("a one-character tag", "a"),
        ("a tag of the usual shape", "latest"),
        ("a tag at a sensible ceiling", "release-2026-01-01-build-00042"),
    ] {
        let answer = call(
            &router,
            "PutImage",
            &json!({
                "repositoryName": repository,
                "imageManifest": json!({"schemaVersion": 2, "layers": []}).to_string(),
                "imageTag": tag,
            }),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case:?}: a layerless manifest is refused, got {} with {:?}",
            answer.status, answer.body
        );

        let identifiers = listed(&router, case, repository).await;
        assert!(
            identifiers.is_empty(),
            "case {case:?}: the repository must hold no image, got {identifiers:?}"
        );
        let described = ok(
            &router,
            case,
            "DescribeImages",
            &json!({"repositoryName": repository}),
        )
        .await;
        assert_eq!(
            described["imageDetails"].as_array().map_or(0, Vec::len),
            0,
            "case {case:?}: the repository must describe no image, got {described:?}"
        );
    }
}
