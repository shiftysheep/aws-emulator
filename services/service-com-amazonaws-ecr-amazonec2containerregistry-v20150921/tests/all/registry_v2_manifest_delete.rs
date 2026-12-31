// SPDX-License-Identifier: CC0-1.0

//! The DELETE a registry client makes to remove one image, end to end over the wire.
//!
//! RULE: `DELETE /v2/<name>/manifests/<reference>` removes the image that reference addresses and
//! nothing else, and is answered `202 Accepted` with an empty body. Afterwards that address holds
//! nothing — a `GET` of it and a repeat `DELETE` are the registry API's `404 MANIFEST_UNKNOWN`,
//! the control plane's own readers no longer report the image, and every OTHER image of the
//! repository is still pulled exactly as before. It removes what a delete of the same identifier
//! removes through `BatchDeleteImage`: a reference written the way content is addressed takes the
//! manifest and every tag that pointed at it, and a tag reference detaches that tag, taking the
//! manifest with it once it was the last one.
//!
//! The rows differ along what the rule generalises over: which reference form addresses the image
//! (its digest, a tag of it, a tag of an image that carries two), and what the reference addresses
//! nothing of (a digest the repository holds no manifest for, a tag it does not carry, a value
//! that is no digest at all, and a repository this registry does not hold).

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::registry_v2_pull::{fetch, given_credential};
use crate::wire::{
    at, call, emulator, emulator_with_engine, ok, published_registry_authority,
    registry_connect_and_send, REGION,
};

/// A manifest declaring the one layer an image has to have, with a descriptor naming no blob — so
/// nothing has to be uploaded before the push — distinguished by `mark`, so each push of this
/// suite stores its own content.
fn manifest(mark: &str) -> String {
    json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "layers": [{"size": 1}],
        "mark": mark,
    })
    .to_string()
}

/// Push `mark`'s manifest into `repository` under `tags` and answer the digest it is stored
/// under.
async fn given_image(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    mark: &str,
    tags: &[&str],
) -> String {
    let document = manifest(mark);
    let mut digest = Value::Null;
    for tag in tags {
        let pushed = ok(
            router,
            case,
            "PutImage",
            &json!({
                "repositoryName": repository,
                "imageManifest": document,
                "imageTag": tag,
            }),
        )
        .await;
        digest = at(&pushed, "/image/imageId/imageDigest");
    }
    digest
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: PutImage must report the stored digest"))
        .to_string()
}

/// Create `repository` holding two images: one the row deletes and one that must still pull
/// afterwards. Answers `(the digest of the first, the digest of the second)`.
async fn given_repository(
    router: &MultiServiceRouter,
    case: &str,
    repository: &str,
    tags: &[&str],
) -> (String, String) {
    ok(
        router,
        case,
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    let deleted = given_image(router, case, repository, "the image the row deletes", tags).await;
    let kept = given_image(router, case, repository, "the image that stays", &["keep"]).await;
    (deleted, kept)
}

#[tokio::test]
async fn a_manifest_delete_removes_exactly_the_image_its_reference_addresses() {
    let router = emulator();
    let credential = given_credential(&router).await;

    // (case, repository name, the tags the deleted image carries, whether the reference is its
    //  digest, whether the manifest itself goes)
    let rows: Vec<(&str, &str, &[&str], bool, bool)> = vec![
        (
            "a reference written as content is addressed",
            "manifest-delete-by-digest",
            &["v1"],
            true,
            true,
        ),
        (
            "the only tag of an image",
            "manifest-delete-by-only-tag",
            &["v1"],
            false,
            true,
        ),
        (
            "one tag of an image that carries two",
            "manifest-delete-by-one-of-two-tags",
            &["v1", "also"],
            false,
            false,
        ),
    ];

    for (case, repository, tags, by_digest, manifest_goes) in &rows {
        let (deleted, kept) = given_repository(&router, case, repository, tags).await;
        let reference = if *by_digest {
            deleted.clone()
        } else {
            tags[0].to_string()
        };
        let path = format!("/v2/{repository}/manifests/{reference}");

        // The image is there to be pulled before the delete, so the 404s below are the
        // delete's own doing.
        let before = fetch(&router, "GET", &path, Some(&credential), None).await;
        assert_eq!(
            before.status, 200,
            "case {case:?}: expected the image to pull before the delete, got {} with {:?}",
            before.status, before.body
        );

        let removed = fetch(&router, "DELETE", &path, Some(&credential), None).await;
        assert_eq!(
            (removed.status, removed.body.as_str()),
            (202, ""),
            "case {case:?}: expected the delete to be accepted with no body, got {} with {:?}",
            removed.status,
            removed.body
        );

        // The address holds nothing now: the pull and a repeat delete are both the registry
        // API's own answer for a reference this repository answers to no image with.
        for (method_case, method) in [("a pull of it", "GET"), ("a repeat delete", "DELETE")] {
            let gone = fetch(&router, method, &path, Some(&credential), None).await;
            assert_eq!(
                (gone.status, gone.code(), gone.message()),
                (
                    404,
                    "MANIFEST_UNKNOWN".to_string(),
                    "Requested image not found".to_string()
                ),
                "case {case:?}: expected {method_case} to find nothing, got {} with {:?}",
                gone.status,
                gone.body
            );
        }

        // What the control plane reports follows the same removal: the manifest is gone where
        // the reference took it, and the tag is gone either way.
        let described = call(
            &router,
            "DescribeImages",
            &json!({
                "repositoryName": repository,
                "imageIds": [{"imageDigest": deleted.clone()}],
            }),
        )
        .await;
        if *manifest_goes {
            assert_eq!(
                (described.status, described.error_code()),
                (400, "ImageNotFoundException"),
                "case {case:?}: expected the deleted manifest to be gone, got {} with {}",
                described.status,
                described.body
            );
        } else {
            assert_eq!(
                at(&described.body, "/imageDetails/0/imageTags"),
                json!([tags[1]]),
                "case {case:?}: expected the image to keep the tag the delete did not name, \
                 got {}",
                described.body
            );
        }
        let listed = ok(
            &router,
            case,
            "ListImages",
            &json!({"repositoryName": repository}),
        )
        .await;
        let tagged: Vec<String> = listed["imageIds"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .iter()
            .filter_map(|id| id["imageTag"].as_str().map(ToString::to_string))
            .collect();
        assert!(
            !tagged.contains(&tags[0].to_string()),
            "case {case:?}: expected the listing to drop the deleted tag, got {tagged:?}"
        );

        // And the repository's other image is untouched: a delete removes one image, not the
        // repository's contents.
        let other = fetch(
            &router,
            "GET",
            &format!("/v2/{repository}/manifests/keep"),
            Some(&credential),
            None,
        )
        .await;
        assert_eq!(
            (other.status, other.content_digest.as_str()),
            (200, kept.as_str()),
            "case {case:?}: expected the repository's other image to still pull, got {} with \
             {:?}",
            other.status,
            other.body
        );
    }
}

/// The delete reaches the registry at the address it PUBLISHES, over a connection a container
/// client opens to it — the transport a `docker`/`oras`-style client really uses — and is
/// answered there exactly as it is through the front door: `202` with no body, and the image
/// gone.
#[tokio::test]
async fn the_published_registry_address_serves_the_delete() {
    let (router, engine) = emulator_with_engine();
    let repository = "manifest-delete-over-the-socket";
    let (deleted, kept) = given_repository(&router, "seed", repository, &["v1"]).await;
    let issued = ok(&router, "seed", "GetAuthorizationToken", &json!({})).await;
    let token = at(&issued, "/authorizationData/0/authorizationToken")
        .as_str()
        .unwrap_or_else(|| panic!("GetAuthorizationToken must issue a token, got {issued}"))
        .to_string();
    let authority = published_registry_authority(&engine, REGION);
    let path = format!("/v2/{repository}/manifests/{deleted}");

    let (status, body) = registry_connect_and_send(
        &engine,
        "the published registry address",
        &authority,
        "DELETE",
        &path,
        &token,
        None,
    )
    .await;
    assert_eq!(
        (status, body.as_str()),
        (202, ""),
        "expected the published address to accept the delete with no body, got {status} with \
         {body:?}"
    );

    // The same address then holds nothing for that reference, and still serves the other image.
    let (gone, _body) = registry_connect_and_send(
        &engine,
        "the deleted reference",
        &authority,
        "GET",
        &path,
        &token,
        None,
    )
    .await;
    assert_eq!(
        gone, 404,
        "expected the deleted reference to be gone at the published address, got {gone}"
    );
    let (served, document) = registry_connect_and_send(
        &engine,
        "the image that stays",
        &authority,
        "GET",
        &format!("/v2/{repository}/manifests/keep"),
        &token,
        None,
    )
    .await;
    assert_eq!(
        served, 200,
        "expected the repository's other image to still be served, got {served} with \
         {document:?}"
    );
    let described = ok(
        &router,
        "the image that stays",
        "DescribeImages",
        &json!({"repositoryName": repository, "imageIds": [{"imageDigest": kept}]}),
    )
    .await;
    assert_eq!(
        at(&described, "/imageDetails/0/imageTags"),
        json!(["keep"]),
        "expected the other image to be untouched by the delete, got {described}"
    );
}

/// A client that KEEPS its connection open is answered both requests it sends on it: the delete
/// and the read that follows, each framed as its own answer — a container client reuses one
/// connection for a whole session, so an answer this plane mis-framed would leave every later
/// request on that connection unanswered.
#[tokio::test]
async fn one_connection_carries_the_delete_and_the_read_that_follows() {
    use ::tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};

    let (router, engine) = emulator_with_engine();
    let repository = "manifest-delete-on-one-connection";
    let (deleted, _kept) = given_repository(&router, "seed", repository, &["v1"]).await;
    let issued = ok(&router, "seed", "GetAuthorizationToken", &json!({})).await;
    let token = at(&issued, "/authorizationData/0/authorizationToken")
        .as_str()
        .unwrap_or_else(|| panic!("GetAuthorizationToken must issue a token, got {issued}"))
        .to_string();
    let authority = published_registry_authority(&engine, REGION);
    let path = format!("/v2/{repository}/manifests/{deleted}");

    let host = service_common::data_plane_addressing::host_only(&authority);
    let port = service_common::data_plane_addressing::addressed_port(Some(&authority))
        .and_then(|port| u16::try_from(port).ok())
        .expect("the published authority carries the port its socket is bound on");
    let planes = service_common::dialable_data_planes::DialablePlanes::of(&*engine)
        .expect("the engine vends the dialable-plane records");
    let dialled = planes
        .dialable(host, port)
        .expect("this emulator answers at the published authority");
    let mut stream = dialled
        .plane
        .dial(None)
        .await
        .expect("a connection to the published authority is opened");

    // Both requests on ONE connection: the delete, then the read of the address it emptied.
    let session = format!(
        "DELETE {path} HTTP/1.1\r\nHost: {authority}\r\nAuthorization: Basic {token}\r\n\r\n\
         GET {path} HTTP/1.1\r\nHost: {authority}\r\nAuthorization: Basic {token}\r\n\
         Connection: close\r\n\r\n"
    );
    stream
        .write_all(session.as_bytes())
        .await
        .expect("the session is written to the published authority");
    let mut answered = Vec::new();
    stream
        .read_to_end(&mut answered)
        .await
        .expect("the answers are read back from the published authority");
    let answered = String::from_utf8_lossy(&answered).into_owned();
    let statuses: Vec<&str> = answered
        .split("\r\n")
        .filter(|line| line.starts_with("HTTP/1.1 "))
        .collect();
    assert_eq!(
        statuses.len(),
        2,
        "expected one answer per request on the connection, got {answered:?}"
    );
    assert!(
        statuses[0].starts_with("HTTP/1.1 202"),
        "expected the delete to be accepted, got {:?}",
        statuses[0]
    );
    assert!(
        statuses[1].starts_with("HTTP/1.1 404"),
        "expected the read of the emptied address to find nothing, got {:?}",
        statuses[1]
    );
}

/// A delete whose reference addresses nothing removes nothing, and is answered the registry API's
/// own document for what it could not find.
#[tokio::test]
async fn a_delete_that_addresses_nothing_removes_nothing() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "manifest-delete-refusals";
    let (digest, _kept) = given_repository(&router, "seed", repository, &["v1"]).await;
    let absent_digest = format!("sha256:{}", "0".repeat(64));

    // (case, the path the delete addresses, the status and code it is refused with)
    let rows: Vec<(&str, String, u16, &str)> = vec![
        (
            "a digest this repository holds no manifest for",
            format!("/v2/{repository}/manifests/{absent_digest}"),
            404,
            "MANIFEST_UNKNOWN",
        ),
        (
            "a tag this repository does not carry",
            format!("/v2/{repository}/manifests/absent"),
            404,
            "MANIFEST_UNKNOWN",
        ),
        (
            "a reference that is no digest at all",
            format!("/v2/{repository}/manifests/sha256:zz-not-a-hex-digest"),
            404,
            "MANIFEST_UNKNOWN",
        ),
        (
            "a repository this registry does not hold",
            "/v2/no-such-repository/manifests/v1".to_string(),
            404,
            "NAME_UNKNOWN",
        ),
    ];

    for (case, path, status, code) in &rows {
        let refused = fetch(&router, "DELETE", path, Some(&credential), None).await;
        assert_eq!(
            (refused.status, refused.code()),
            (*status, (*code).to_string()),
            "case {case:?}: expected HTTP {status} {code}, got {} with {:?}",
            refused.status,
            refused.body
        );
    }

    // Nothing of the repository was removed by any of them.
    let pulled = fetch(
        &router,
        "GET",
        &format!("/v2/{repository}/manifests/v1"),
        Some(&credential),
        None,
    )
    .await;
    assert_eq!(
        (pulled.status, pulled.content_digest.as_str()),
        (200, digest.as_str()),
        "expected the stored image to be untouched by the refused deletes, got {} with {:?}",
        pulled.status,
        pulled.body
    );
}
