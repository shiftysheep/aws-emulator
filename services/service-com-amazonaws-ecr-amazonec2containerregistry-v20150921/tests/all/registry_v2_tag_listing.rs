// SPDX-License-Identifier: CC0-1.0

//! The tag listing of the Docker Registry v2 data plane, end to end over the wire.
//!
//! The RULE asserted over the tables below: **`GET /v2/<name>/tags/list` answers
//! `{"name":…,"tags":[…]}` — the repository the request named and every tag it holds, in
//! lexical order — which is the one tag index `ListImages` reports from, so the registry
//! endpoint and the AWS API cannot enumerate two different repositories; a retag moves the
//! listing with it, a page carries at most the `n` entries it asked for and names the next
//! page in `Link`, and a name this registry holds no repository of is refused
//! `NAME_UNKNOWN` in the sentence ECR states for a repository that is not in a registry.**
//!
//! The rows differ along what the rule generalises over: how many tags the repository holds
//! (none, one, several), how many namespace levels its name carries, which read method the
//! client uses, the page size asked for (one, several, every entry, more than are held) and
//! where a page carries on from.

use serde_json::{json, Value};

use crate::registry_v2_pull::{fetch, given_credential};
use crate::wire::{at, emulator, given_layer, ok, registry_host_in, REGION};

/// The media type the registry API's own documents carry, which a listing is one of.
const REGISTRY_JSON: &str = "application/json";

/// Create `repository` and publish one image under each of `tags`, through the documented
/// push: the blobs first, then the manifest that references them.
///
/// Every tag points at an image of its own, so a listing has as many entries as the
/// repository has tags.
async fn given_repository(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    repository: &str,
    tags: &[&str],
) {
    ok(
        router,
        case,
        "CreateRepository",
        &json!({"repositoryName": repository}),
    )
    .await;
    for tag in tags {
        let config = format!("{repository}:{tag}-config").into_bytes();
        let config_digest = given_layer(router, case, repository, &config).await;
        let manifest = json!({
            "schemaVersion": 2,
            "mediaType": "application/vnd.oci.image.manifest.v1+json",
            "config": {
                "mediaType": "application/vnd.oci.image.config.v1+json",
                "digest": config_digest,
                "size": config.len(),
            },
            // An image has to have at least one layer, and this one's is that same blob: a
            // manifest naming one blob as its configuration and as its only layer is what
            // the recorded probe images push.
            "layers": [{"digest": config_digest, "size": config.len()}],
        })
        .to_string();
        ok(
            router,
            case,
            "PutImage",
            &json!({
                "repositoryName": repository,
                "imageManifest": manifest,
                "imageTag": tag,
            }),
        )
        .await;
    }
}

/// The tags a listing document reports, or a panic naming the case.
fn listed_tags(case: &str, repository: &str, body: &str) -> Vec<String> {
    let document: Value = serde_json::from_str(body)
        .unwrap_or_else(|error| panic!("case {case:?}: the listing must be JSON ({error}): {body}"));
    assert_eq!(
        document["name"],
        json!(repository),
        "case {case:?}: expected the listing to name the repository it is of, got {body}"
    );
    document["tags"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: expected a tags array, got {body}"))
        .iter()
        .map(|tag| tag.as_str().unwrap_or_default().to_string())
        .collect()
}

/// The tags `ListImages` reports for `repository`, sorted, which is what the listing has to
/// agree with.
async fn api_tags(
    router: &smithy_server_runtime::MultiServiceRouter,
    case: &str,
    repository: &str,
) -> Vec<String> {
    let listed = ok(
        router,
        case,
        "ListImages",
        &json!({"repositoryName": repository}),
    )
    .await;
    let mut tags: Vec<String> = listed["imageIds"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|id| id["imageTag"].as_str().map(ToString::to_string))
        .collect();
    tags.sort();
    tags
}

#[tokio::test]
async fn the_tag_listing_reports_every_tag_the_repository_holds() {
    let router = emulator();
    let credential = given_credential(&router).await;

    // (case, the repository name, the tags it holds, the read method)
    let rows: Vec<(&str, &str, Vec<&str>, &str)> = vec![
        ("a repository holding no tag at all", "tl-untagged", vec![], "GET"),
        ("one tag", "tl-single", vec!["v1"], "GET"),
        (
            "several tags, answered in lexical order",
            "tl-several",
            vec!["gamma", "alpha", "beta"],
            "GET",
        ),
        (
            "a repository name with namespace levels",
            "tl-team/platform/service",
            vec!["latest", "2024.1"],
            "GET",
        ),
        (
            "HEAD reports on the listing without its bytes",
            "tl-probed",
            vec!["v1", "v2"],
            "HEAD",
        ),
    ];

    for (case, repository, tags, method) in &rows {
        given_repository(&router, case, repository, tags).await;
        let fetched = fetch(
            &router,
            method,
            &format!("/v2/{repository}/tags/list"),
            Some(&credential),
            None,
        )
        .await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: expected HTTP 200 from the tag listing, got {} with {:?}",
            fetched.status, fetched.body
        );
        assert_eq!(
            fetched.content_type, REGISTRY_JSON,
            "case {case:?}: expected the registry's own document type, got {:?}",
            fetched.content_type
        );
        if *method == "HEAD" {
            assert!(
                fetched.body.is_empty(),
                "case {case:?}: a HEAD must carry no body, got {:?}",
                fetched.body
            );
            continue;
        }
        let listed = listed_tags(case, repository, &fetched.body);
        let mut expected: Vec<String> = tags.iter().map(ToString::to_string).collect();
        expected.sort();
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the tags the repository holds in lexical order, got \
             {listed:?}"
        );
        assert_eq!(
            listed,
            api_tags(&router, case, repository).await,
            "case {case:?}: expected the listing to agree with ListImages, got {listed:?}"
        );
    }
}

/// The tags the listing reports for `repository` right now.
async fn listing_of(
    router: &smithy_server_runtime::MultiServiceRouter,
    credential: &str,
    repository: &str,
) -> Vec<String> {
    let fetched = fetch(
        router,
        "GET",
        &format!("/v2/{repository}/tags/list"),
        Some(credential),
        None,
    )
    .await;
    listed_tags("retag", repository, &fetched.body)
}

#[tokio::test]
async fn the_tag_listing_follows_a_retag() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "tl-retagged";
    given_repository(&router, "retag", repository, &["release", "spare"]).await;
    assert_eq!(
        listing_of(&router, &credential, repository).await,
        vec!["release".to_string(), "spare".to_string()],
        "case \"the tags as pushed\": expected both tags"
    );

    // The image `spare` points at, published under `release` as well: the tag MOVES, so the
    // listing still reports the two names the repository holds.
    let spare = ok(
        &router,
        "retag",
        "BatchGetImage",
        &json!({"repositoryName": repository, "imageIds": [{"imageTag": "spare"}]}),
    )
    .await;
    let manifest = at(&spare, "/images/0/imageManifest")
        .as_str()
        .unwrap_or_default()
        .to_string();
    ok(
        &router,
        "retag",
        "PutImage",
        &json!({
            "repositoryName": repository,
            "imageManifest": manifest,
            "imageTag": "release",
        }),
    )
    .await;
    assert_eq!(
        listing_of(&router, &credential, repository).await,
        vec!["release".to_string(), "spare".to_string()],
        "case \"after a retag\": expected the listing to follow the tag"
    );

    // And a tag taken off the repository leaves the listing.
    ok(
        &router,
        "retag",
        "BatchDeleteImage",
        &json!({"repositoryName": repository, "imageIds": [{"imageTag": "spare"}]}),
    )
    .await;
    assert_eq!(
        listing_of(&router, &credential, repository).await,
        vec!["release".to_string()],
        "case \"after a tag is deleted\": expected the deleted tag to leave the listing"
    );
}

#[tokio::test]
async fn a_tag_listing_page_carries_at_most_the_entries_it_asked_for() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "tl-paged";
    let held = ["alpha", "beta", "gamma", "delta"];
    given_repository(&router, "paged", repository, &held).await;
    // Lexical order, which is the order a page walks the index in.
    let ordered = ["alpha", "beta", "delta", "gamma"];

    // (case, the page size asked for, the entry it carries on after, the page expected)
    struct Page<'a> {
        case: &'a str,
        /// `n`, the most entries the page may carry; `None` asks for the whole listing.
        size: Option<usize>,
        /// `last`, the entry the page carries on after; `None` is the first page.
        last: Option<&'a str>,
        /// The entries the page must carry.
        expected: Vec<&'a str>,
    }
    let rows: Vec<Page<'_>> = vec![
        Page {
            case: "no page asked for at all",
            size: None,
            last: None,
            expected: ordered.to_vec(),
        },
        Page {
            case: "one entry",
            size: Some(1),
            last: None,
            expected: vec!["alpha"],
        },
        Page {
            case: "two entries",
            size: Some(2),
            last: None,
            expected: vec!["alpha", "beta"],
        },
        Page {
            case: "as many entries as the repository holds",
            size: Some(4),
            last: None,
            expected: ordered.to_vec(),
        },
        Page {
            case: "more entries than are held",
            size: Some(10),
            last: None,
            expected: ordered.to_vec(),
        },
        Page {
            case: "a page carrying on after the first entry",
            size: Some(2),
            last: Some("alpha"),
            expected: vec!["beta", "delta"],
        },
        Page {
            case: "a page carrying on after the last entry",
            size: Some(2),
            last: Some("gamma"),
            expected: vec![],
        },
    ];

    for row in &rows {
        let case = row.case;
        let mut query: Vec<String> = Vec::new();
        if let Some(size) = row.size {
            query.push(format!("n={size}"));
        }
        if let Some(last) = row.last {
            query.push(format!("last={last}"));
        }
        let path = format!(
            "/v2/{repository}/tags/list{}{}",
            if query.is_empty() { "" } else { "?" },
            query.join("&")
        );
        let fetched = fetch(&router, "GET", &path, Some(&credential), None).await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: expected HTTP 200 from {path}, got {} with {:?}",
            fetched.status, fetched.body
        );
        let listed = listed_tags(case, repository, &fetched.body);
        let expected: Vec<String> = row.expected.iter().map(ToString::to_string).collect();
        assert_eq!(
            listed, expected,
            "case {case:?}: expected the page {expected:?}, got {listed:?}"
        );
        if let Some(size) = row.size {
            assert!(
                listed.len() <= size,
                "case {case:?}: a page must carry at most the {size} entries it asked for, got \
                 {listed:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_page_that_left_entries_behind_it_names_the_next_one() {
    let router = emulator();
    let credential = given_credential(&router).await;
    let repository = "tl-linked";
    given_repository(&router, "linked", repository, &["alpha", "beta", "gamma"]).await;

    // Walking the index one entry at a time: every page but the last names the next.
    let mut walked: Vec<String> = Vec::new();
    let mut path = format!("/v2/{repository}/tags/list?n=1");
    for step in 0..3 {
        let case = format!("page {step}");
        let fetched = fetch(&router, "GET", &path, Some(&credential), None).await;
        assert_eq!(
            fetched.status, 200,
            "case {case:?}: expected HTTP 200 from {path}, got {}",
            fetched.status
        );
        walked.extend(listed_tags(&case, repository, &fetched.body));
        let link = fetched.link.clone();
        if step < 2 {
            let next = link.strip_suffix("; rel=\"next\"").unwrap_or_default();
            let next = next.trim_start_matches('<').trim_end_matches('>');
            assert!(
                next.starts_with(&format!(
                    "https://{}/v2/{repository}/tags/list?",
                    registry_host_in(REGION)
                )),
                "case {case:?}: expected the next page to be named as an absolute address on \
                 this registry, got {link:?}"
            );
            path = next
                .split_once("/v2/")
                .map(|(_authority, rest)| format!("/v2/{rest}"))
                .unwrap_or_default();
        } else {
            assert!(
                link.is_empty(),
                "case {case:?}: the last page must name no next page, got {link:?}"
            );
        }
    }
    assert_eq!(
        walked,
        vec![
            "alpha".to_string(),
            "beta".to_string(),
            "gamma".to_string()
        ],
        "walking the pages must enumerate the repository exactly once, got {walked:?}"
    );
}

#[tokio::test]
async fn the_tag_listing_of_a_repository_this_registry_does_not_hold_is_refused() {
    let router = emulator();
    let credential = given_credential(&router).await;
    // The rows differ along how the absent name is written: a flat one and one carrying
    // namespace levels, which a repository name "can be specified with" either way.
    for repository in ["tl-absent", "tl-absent/with/namespaces"] {
        let case = repository;
        let fetched = fetch(
            &router,
            "GET",
            &format!("/v2/{repository}/tags/list"),
            Some(&credential),
            None,
        )
        .await;
        assert_eq!(
            fetched.status, 404,
            "case {case:?}: expected HTTP 404, got {} with {:?}",
            fetched.status, fetched.body
        );
        assert_eq!(
            fetched.code(),
            "NAME_UNKNOWN",
            "case {case:?}: expected the registry API's own code, got {:?}",
            fetched.body
        );
        assert!(
            fetched.body.contains(&format!(
                "The repository with name '{repository}' does not exist in the registry with id"
            )),
            "case {case:?}: expected ECR's own sentence for a repository that is not in a \
             registry, naming the name that was asked for, got {:?}",
            fetched.body
        );
    }
}
