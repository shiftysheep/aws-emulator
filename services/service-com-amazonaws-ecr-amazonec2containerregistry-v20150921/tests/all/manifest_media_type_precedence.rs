// SPDX-License-Identifier: CC0-1.0

//! Which media type a pushed manifest is STORED under, end to end over both planes.
//!
//! RULE: the media type an image reports is the one its manifest DOCUMENT declares about itself;
//! the type the request states only types a document that declares none. `PutImage` documents
//! exactly that for its own parameter — "The media type of the image manifest. If you push an
//! image manifest that does not contain the `mediaType` field, you must specify the
//! `imageManifestMediaType` in the request."
//! (`smithy_query(query="doc", shape="PutImageRequest", member="imageManifestMediaType")`) — so a
//! document that types itself is stored as what it says it is, whatever the request stated
//! beside it, and every reader of the image reports that type. The registry endpoint's own
//! manifest `PUT` carries the same fact in its `Content-Type`, and is held to the same rule.
//!
//! The rows differ along what the rule generalises over: whether the document declares a type,
//! whether the request states one, and whether the two agree — including the crossing where they
//! disagree in each direction.

use serde_json::{json, Value};

use crate::registry_v2_pull::{fetch, given_credential};
use crate::wire::{at, emulator, ok, registry_host_in, REGION};

/// The media type of the Docker image manifest V2 schema 2, one of the two interchangeable
/// image-manifest schemas (`smithy_query(query="doc", shape="BatchGetImageRequest",
/// member="acceptedMediaTypes")` lists it as a value a client may accept).
const DOCKER_V2_MANIFEST: &str = "application/vnd.docker.distribution.manifest.v2+json";

/// The media type of the OCI image manifest, the other of the two.
const OCI_MANIFEST: &str = "application/vnd.oci.image.manifest.v1+json";

/// A manifest declaring the one layer an image has to have — with a descriptor naming no blob, so
/// nothing has to be uploaded first — stating `declared` as its own media type where it states
/// one at all.
fn manifest(declared: Option<&str>, mark: &str) -> String {
    let mut document = json!({
        "schemaVersion": 2,
        "layers": [{"size": 1}],
        "mark": mark,
    });
    if let Some(declared) = declared {
        document["mediaType"] = json!(declared);
    }
    document.to_string()
}

/// One row of the table: what the document declares, what the request states, and the type the
/// stored image must therefore report.
struct Row {
    /// What this row is about, named by every assertion it makes.
    case: &'static str,
    /// The `mediaType` the pushed document declares, where it declares one.
    declared: Option<&'static str>,
    /// The media type the request states beside it, where it states one.
    stated: Option<&'static str>,
    /// The media type every read of the stored image must report, and `None` for a document
    /// nothing types.
    stored: Option<&'static str>,
}

/// The rows both planes are driven over.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a document declaring the OCI schema under a request stating the Docker one",
            declared: Some(OCI_MANIFEST),
            stated: Some(DOCKER_V2_MANIFEST),
            stored: Some(OCI_MANIFEST),
        },
        Row {
            case: "a document declaring the Docker schema under a request stating the OCI one",
            declared: Some(DOCKER_V2_MANIFEST),
            stated: Some(OCI_MANIFEST),
            stored: Some(DOCKER_V2_MANIFEST),
        },
        Row {
            case: "a document and a request that agree",
            declared: Some(OCI_MANIFEST),
            stated: Some(OCI_MANIFEST),
            stored: Some(OCI_MANIFEST),
        },
        Row {
            case: "a document that declares a type under a request that states none",
            declared: Some(DOCKER_V2_MANIFEST),
            stated: None,
            stored: Some(DOCKER_V2_MANIFEST),
        },
        Row {
            case: "a document that declares none under a request that states one",
            declared: None,
            stated: Some(OCI_MANIFEST),
            stored: Some(OCI_MANIFEST),
        },
        Row {
            case: "a document that declares none under a request that states none",
            declared: None,
            stated: None,
            stored: None,
        },
    ]
}

/// The API's own push: the parameter types a document that types nothing, and never overrides one
/// that types itself — in the push's own answer and in every later read of the image.
#[tokio::test]
async fn put_image_stores_the_media_type_the_manifest_declares() {
    let router = emulator();
    let repository = "media-type-precedence";
    ok(
        &router,
        "seed",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let document = manifest(row.declared, case);
        let tag = format!("v{index}");
        let mut request = json!({
            "repositoryName": repository,
            "imageManifest": document,
            "imageTag": tag,
        });
        if let Some(stated) = row.stated {
            request["imageManifestMediaType"] = json!(stated);
        }
        let pushed = ok(&router, case, "PutImage", &request).await;
        let expected = row.stored.map_or(Value::Null, |stored| json!(stored));
        assert_eq!(
            at(&pushed, "/image/imageManifestMediaType"),
            expected,
            "case {case:?}: expected the push to report {expected}, got {pushed}"
        );
        let digest = at(&pushed, "/image/imageId/imageDigest");

        let described = ok(
            &router,
            case,
            "DescribeImages",
            &json!({
                "repositoryName": repository,
                "imageIds": [{"imageDigest": digest.clone()}],
            }),
        )
        .await;
        assert_eq!(
            at(&described, "/imageDetails/0/imageManifestMediaType"),
            expected,
            "case {case:?}: expected DescribeImages to report {expected}, got {described}"
        );

        let read = ok(
            &router,
            case,
            "BatchGetImage",
            &json!({
                "repositoryName": repository,
                "imageIds": [{"imageDigest": digest}],
            }),
        )
        .await;
        assert_eq!(
            at(&read, "/images/0/imageManifestMediaType"),
            expected,
            "case {case:?}: expected BatchGetImage to report {expected}, got {read}"
        );
    }
}

/// The registry endpoint's own push: the `Content-Type` a client declares its manifest under
/// carries the same fact as the API's parameter, and is held to the same rule — so an image
/// pushed either way reports the type its document declares.
#[tokio::test]
async fn a_registry_manifest_push_stores_the_media_type_the_document_declares() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "media-type-precedence-registry";
    ok(
        &router,
        "seed",
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;

    for (index, row) in rows().iter().enumerate() {
        let case = row.case;
        let document = manifest(row.declared, case);
        let tag = format!("r{index}");
        let pushed = fetch_push(
            &router,
            &format!("/v2/{repository}/manifests/{tag}"),
            &credential,
            row.stated,
            &document,
        )
        .await;
        assert_eq!(
            pushed, 201,
            "case {case:?}: expected the registry push to create the image, got {pushed}"
        );

        let described = ok(
            &router,
            case,
            "DescribeImages",
            &json!({
                "repositoryName": repository,
                "imageIds": [{"imageTag": tag}],
            }),
        )
        .await;
        let expected = row.stored.map_or(Value::Null, |stored| json!(stored));
        assert_eq!(
            at(&described, "/imageDetails/0/imageManifestMediaType"),
            expected,
            "case {case:?}: expected DescribeImages to report {expected}, got {described}"
        );

        // And a pull serves the document under the type it was stored as, which is the type
        // the document itself declares.
        let served = fetch(
            &router,
            "GET",
            &format!("/v2/{repository}/manifests/{tag}"),
            Some(&credential),
            None,
        )
        .await;
        let served_type = row.stored.unwrap_or("application/json");
        assert_eq!(
            (served.status, served.content_type.as_str()),
            (200, served_type),
            "case {case:?}: expected the pull to serve {served_type}, got {} with {:?}",
            served.status,
            served.content_type
        );
    }
}

/// One manifest `PUT` on the registry endpoint, declaring `content_type` where the row states
/// one, and the status it was answered.
async fn fetch_push(
    router: &smithy_server_runtime::MultiServiceRouter,
    path: &str,
    credential: &str,
    content_type: Option<&str>,
    document: &str,
) -> u16 {
    let mut request = ::http::Request::builder()
        .method("PUT")
        .uri(path)
        .header("host", registry_host_in(REGION))
        .header("authorization", credential);
    if let Some(content_type) = content_type {
        request = request.header("content-type", content_type);
    }
    let request = request
        .body(::bytes::Bytes::copy_from_slice(document.as_bytes()))
        .expect("the test request is well formed");
    router.dispatch(request).await.status().as_u16()
}
