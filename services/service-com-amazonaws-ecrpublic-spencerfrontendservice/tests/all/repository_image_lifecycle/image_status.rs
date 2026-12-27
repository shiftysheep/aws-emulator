// SPDX-License-Identifier: CC0-1.0

//! `SetImageStatus`: the status an image of a PREMIUM repository carries, and what a call
//! that sets it leaves behind for a later reader.
//!
//! The rules under test, each stated by the model
//! (`smithy_query(query="doc", shape="SetImageStatusRequest", member="…")`):
//!
//! 1. The tier is the gate. "You can set the image status only in a `PREMIUM` repository",
//!    so a request naming the FREE tier is refused with `InvalidParameterException` and
//!    changes nothing — whatever status it asked for, whichever way it named the image, and
//!    whether or not a repository of that name exists.
//! 2. `deprecationPeriodDays` and `status` are one pair: the member "is required when you
//!    set status to `DEPRECATED`" and must not be given "when you set status to `ACTIVE`",
//!    and the value itself lies in the modelled range 90..365.
//! 3. A `DEPRECATED` call schedules the image for deletion at "the time of the
//!    `SetImageStatus` request plus the deprecation period", and an `ACTIVE` call "cancels
//!    a pending deletion" — both persisted on the image, so `DescribeImages` and
//!    `DescribeImageTags` report what the call wrote and an image nothing set a status on
//!    reports neither member.
//! 4. A manifest list is deleted before the images it references: an image a list
//!    references may be deprecated only once that list is itself scheduled for deletion
//!    before it, and a list may not be set `ACTIVE` while it references a deprecated image.
//!    Both break with `ValidationException`.
//!
//! Every call goes through the front door a client uses, and every assertion is read back
//! through the reporting operations rather than out of the store. The ONE thing reached
//! into the state struct for is the existence of a premium repository itself: the operation
//! that creates one (`CreatePremiumRepository`) is still an unimplemented scaffold, so
//! there is no front door for it yet — the images, the tags and the statuses below are all
//! made over the wire.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::ops::types::{
    RepositoryCatalogData, IMAGE_STATUS_VALUES, REPOSITORY_TYPE_VALUES,
};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::state::{
    self as ecr_state, StoredRepository,
};
use service_com_amazonaws_ecrpublic_spencerfrontendservice::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

use crate::harness::error_message;
use crate::repository_image_lifecycle::{call, digest_of, ok, refused, text, REGISTRY_ID};

/// The tier whose images carry a status, and the tier whose images do not — both of them
/// values the model declares ([`REPOSITORY_TYPE_VALUES`], cross-checked below).
const PREMIUM: &str = ecr_state::PREMIUM_REPOSITORY_TYPE;

/// See [`PREMIUM`].
const FREE: &str = ecr_state::DEFAULT_REPOSITORY_TYPE;

/// The two statuses a call may set ([`IMAGE_STATUS_VALUES`], cross-checked below).
const DEPRECATED: &str = ecr_state::IMAGE_STATUS_DEPRECATED;

/// See [`DEPRECATED`].
const ACTIVE: &str = ecr_state::IMAGE_STATUS_ACTIVE;

/// The message this service states for a request that asked to set an image status in the
/// free tier: the rule the model states for `repositoryType`, in the service's
/// `Invalid parameter at '<member>' failed to satisfy constraint: '<rule>'` template, with
/// the rejected tier quoted from the request.
const FREE_TIER_REFUSAL: &str =
    "Invalid parameter at 'repositoryType' failed to satisfy constraint: 'repositoryType \
     'FREE' does not support setting image status; only 'PREMIUM' does'";

/// What a `DEPRECATED` request that named no deprecation period is told.
const PERIOD_REQUIRED: &str =
    "Invalid parameter at 'deprecationPeriodDays' failed to satisfy constraint: \
     'deprecationPeriodDays is required when status is 'DEPRECATED'. Add \
     deprecationPeriodDays and retry.'";

/// What an `ACTIVE` request that named one anyway is told.
const PERIOD_NOT_FOR_ACTIVE: &str =
    "Invalid parameter at 'deprecationPeriodDays' failed to satisfy constraint: \
     'deprecationPeriodDays can't be specified when status is 'ACTIVE'. Remove \
     deprecationPeriodDays and retry.'";

/// The published bounds of `DeprecationPeriodDays` (`range 90..365`), from the model via
/// `smithy_query(query="operation", operation="SetImageStatus")`.
const SHORTEST_PERIOD: i64 = 90;

/// See [`SHORTEST_PERIOD`].
const LONGEST_PERIOD: i64 = 365;

/// One day of a deprecation period, in seconds.
const SECONDS_PER_DAY: i64 = 24 * 60 * 60;

/// How far either side of the window a reported deletion instant may fall: the instant is
/// the call's own, read inside the handler, so the test brackets the call rather than
/// racing it. Generous on purpose — nothing here is a statement about how fast the host is.
const INSTANT_SLACK_SECONDS: i64 = 300;

/// A router with just this service mounted on a fresh engine, holding one repository in
/// each tier.
///
/// One repository per tier on purpose: the tier a request names is half of which repository
/// it addressed, so a name held in the free tier answers nothing a premium request asks. The
/// free one is created over the wire; the premium one is inserted directly, because the
/// operation that creates a premium repository is still a scaffold stub.
async fn registry() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let state = ecr_state::service_state(&*engine).expect("the ecr-public store is reachable");
    {
        let mut store = state.lock();
        store.repositories_created += 1;
        let created_sequence = store.repositories_created;
        let arn = store.repository_arn(PREMIUM_REPOSITORY);
        let registry_id = store.registry_id.clone();
        store.insert_repository(StoredRepository {
            name: PREMIUM_REPOSITORY.to_string(),
            arn,
            registry_id,
            repository_type: PREMIUM.to_string(),
            // A premium repository starts in the DRAFT state, which is the state
            // `SetRepositoryState` moves it out of; nothing in this suite reads it.
            state: Some(ecr_state::REPOSITORY_STATE_DRAFT.to_string()),
            // Sold under one Marketplace product, as a premium repository is; which
            // products they are is nothing this suite reads.
            marketplace_products: vec!["prod-fixture".to_string()],
            created_at: SystemTime::now(),
            created_sequence,
            catalog_data: RepositoryCatalogData::default(),
            tags: BTreeMap::new(),
            policy_text: None,
            images: BTreeMap::new(),
            tag_index: BTreeMap::new(),
            layers: BTreeMap::new(),
            // In no association with a repository of the other tier: nothing in this
            // suite reads one.
            associated_repository: None,
            logo: None,
        });
    }
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    ok(
        &router,
        "CreateRepository",
        json!({"repositoryName": FREE_REPOSITORY}),
        "the free repository of the same name",
    )
    .await;
    router
}

/// The repository held in the premium tier of the registry these cases drive.
const PREMIUM_REPOSITORY: &str = "vendor/paid-app";

/// The repository held in the free tier, created over the wire.
const FREE_REPOSITORY: &str = "vendor/free-app";

/// An image manifest that references no blob at all: a document whose `layers` array is
/// empty states that it references no layer content, so it can be pushed into a repository
/// that holds no layer. `name` is carried in an annotation, so two manifests built here are
/// the same document only when they are asked for identically.
fn image_manifest(name: &str) -> String {
    json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.oci.image.manifest.v1+json",
        "annotations": {"name": name},
        "layers": [],
    })
    .to_string()
}

/// A manifest list naming `children` by digest. A list references manifests rather than
/// blobs, so it too needs no layer in the repository.
fn manifest_list(children: &[&str]) -> String {
    json!({
        "schemaVersion": 2,
        "mediaType": "application/vnd.docker.distribution.manifest.list.v2+json",
        "manifests": children
            .iter()
            .map(|digest| json!({
                "mediaType": "application/vnd.oci.image.manifest.v1+json",
                "digest": digest,
                "size": 1,
                "platform": {"architecture": "amd64", "os": "linux"},
            }))
            .collect::<Vec<Value>>(),
    })
    .to_string()
}

/// Push `manifest` into `repository` in `tier`, under `tag` when one is given, and answer
/// the digest it is stored under.
async fn push(
    router: &MultiServiceRouter,
    tier: &str,
    repository: &str,
    manifest: &str,
    tag: Option<&str>,
    case: &str,
) -> String {
    let mut body = json!({
        "repositoryName": repository,
        "repositoryType": tier,
        "imageManifest": manifest,
    });
    if let Some(tag) = tag {
        body["imageTag"] = json!(tag);
    }
    let pushed = ok(router, "PutImage", body, case).await;
    let digest = text(&pushed, &["image", "imageId", "imageDigest"], case);
    assert_eq!(
        digest,
        digest_of(manifest),
        "case {case:?}: expected the push to store the manifest under its own digest"
    );
    digest
}

/// The `ImageDetail` `DescribeImages` reports for `digest` in `repository`, in `tier`.
async fn described(
    router: &MultiServiceRouter,
    tier: &str,
    repository: &str,
    digest: &str,
    case: &str,
) -> Value {
    let page = ok(
        router,
        "DescribeImages",
        json!({
            "repositoryName": repository,
            "repositoryType": tier,
            "imageIds": [{"imageDigest": digest}],
        }),
        case,
    )
    .await;
    page["imageDetails"][0].clone()
}

/// The status and scheduled-deletion instant a response or a described image carries, as
/// the pair a caller reads: the status when one is stated, and the instant in epoch seconds
/// when one is.
fn reported_status(body: &Value) -> (Option<String>, Option<f64>) {
    (
        body.get("imageStatus")
            .or_else(|| body.get("status"))
            .and_then(Value::as_str)
            .map(ToString::to_string),
        body.get("scheduledDeletionAt").and_then(Value::as_f64),
    )
}

/// Seconds since the epoch, as a response renders a timestamp.
fn epoch_seconds(at: SystemTime) -> i64 {
    i64::try_from(
        at.duration_since(SystemTime::UNIX_EPOCH)
            .expect("the clock is after the epoch")
            .as_secs(),
    )
    .expect("the instant fits in a long")
}

/// Assert that `reported` is the deletion instant a call made between `before` and `after`
/// schedules for a `days`-day deprecation period.
fn assert_scheduled_for(reported: Option<f64>, before: SystemTime, after: SystemTime, days: i64, case: &str) {
    let reported = reported.unwrap_or_else(|| {
        panic!("case {case:?}: expected a scheduledDeletionAt for a deprecated image, got none")
    });
    let floor = epoch_seconds(before) + days * SECONDS_PER_DAY - INSTANT_SLACK_SECONDS;
    let ceiling = epoch_seconds(after) + days * SECONDS_PER_DAY + INSTANT_SLACK_SECONDS;
    let reported_seconds = reported as i64;
    assert!(
        reported_seconds >= floor && reported_seconds <= ceiling,
        "case {case:?}: expected a deletion instant in [{floor}, {ceiling}] (the request plus \
         {days} days), got {reported_seconds}"
    );
}

#[tokio::test]
async fn the_tiers_and_statuses_under_test_are_the_ones_the_model_declares() {
    for tier in [PREMIUM, FREE] {
        assert!(
            REPOSITORY_TYPE_VALUES.contains(&tier),
            "case {tier:?}: expected one of {REPOSITORY_TYPE_VALUES:?}, got {tier:?}"
        );
    }
    for status in [ACTIVE, DEPRECATED] {
        assert!(
            IMAGE_STATUS_VALUES.contains(&status),
            "case {status:?}: expected one of {IMAGE_STATUS_VALUES:?}, got {status:?}"
        );
    }
}

#[tokio::test]
async fn the_free_tier_carries_no_image_status() {
    let router = registry().await;
    let free_digest = push(
        &router,
        FREE,
        FREE_REPOSITORY,
        &image_manifest("free-image"),
        Some("release"),
        "the free repository's image",
    )
    .await;

    // Every row names the FREE tier and differs along what the rule generalises over: the
    // status asked for, whether a deprecation period came with it, how the image was named,
    // whether the image and the repository exist at all, and whether the request named the
    // registry.
    let rows: &[(&str, Value)] = &[
        (
            "active, no period, named by tag",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "imageId": {"imageTag": "release"}, "status": ACTIVE}),
        ),
        (
            "deprecated with the shortest period, named by digest",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "imageId": {"imageDigest": free_digest.clone()}, "status": DEPRECATED,
                   "deprecationPeriodDays": SHORTEST_PERIOD}),
        ),
        (
            "deprecated with no period at all",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "imageId": {"imageDigest": free_digest.clone()}, "status": DEPRECATED}),
        ),
        (
            "deprecated with the longest period, named by digest and tag",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "imageId": {"imageDigest": free_digest.clone(), "imageTag": "release"},
                   "status": DEPRECATED, "deprecationPeriodDays": LONGEST_PERIOD}),
        ),
        (
            "active on an image this registry does not hold",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "imageId": {"imageTag": "absent"}, "status": ACTIVE}),
        ),
        (
            "active on a repository no tier of this registry holds",
            json!({"repositoryName": "vendor/nothing-here", "repositoryType": FREE,
                   "imageId": {"imageTag": "release"}, "status": ACTIVE}),
        ),
        (
            "active with this registry named explicitly",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "registryId": REGISTRY_ID, "imageId": {"imageTag": "release"},
                   "status": ACTIVE}),
        ),
        (
            "active with an imageId naming neither a digest nor a tag",
            json!({"repositoryName": FREE_REPOSITORY, "repositoryType": FREE,
                   "imageId": {}, "status": ACTIVE}),
        ),
    ];

    for (case, body) in rows {
        let refusal = refused(
            &router,
            "SetImageStatus",
            body.clone(),
            "InvalidParameterException",
            case,
        )
        .await;
        let message = error_message(&refusal);
        assert_eq!(
            message, FREE_TIER_REFUSAL,
            "case {case:?}: expected {FREE_TIER_REFUSAL:?}, got {message:?}"
        );
    }

    // Nothing the refusals touched: the free repository's image still states no status.
    let detail = described(
        &router,
        FREE,
        FREE_REPOSITORY,
        &free_digest,
        "the free image after the refusals",
    )
    .await;
    assert_eq!(
        reported_status(&detail),
        (None, None),
        "case \"the free image after the refusals\": expected no status and no deletion \
         instant, got {detail}"
    );
}

#[tokio::test]
async fn the_deprecation_period_belongs_to_the_deprecated_status_alone() {
    let router = registry().await;
    let digest = push(
        &router,
        PREMIUM,
        PREMIUM_REPOSITORY,
        &image_manifest("period-pairing"),
        Some("current"),
        "the image the pairing is checked on",
    )
    .await;

    // (case, status, the period the request carried, the message it is refused with)
    let rows: &[(&str, &str, Option<i64>, String)] = &[
        (
            "deprecated with no period",
            DEPRECATED,
            None,
            PERIOD_REQUIRED.to_string(),
        ),
        (
            "active with the shortest period",
            ACTIVE,
            Some(SHORTEST_PERIOD),
            PERIOD_NOT_FOR_ACTIVE.to_string(),
        ),
        (
            "active with the longest period",
            ACTIVE,
            Some(LONGEST_PERIOD),
            PERIOD_NOT_FOR_ACTIVE.to_string(),
        ),
        (
            "deprecated one day under the floor",
            DEPRECATED,
            Some(SHORTEST_PERIOD - 1),
            format!(
                "Invalid parameter at 'deprecationPeriodDays' failed to satisfy constraint: \
                 'Member must have value greater than or equal to {SHORTEST_PERIOD}'"
            ),
        ),
        (
            "deprecated one day over the ceiling",
            DEPRECATED,
            Some(LONGEST_PERIOD + 1),
            format!(
                "Invalid parameter at 'deprecationPeriodDays' failed to satisfy constraint: \
                 'Member must have value less than or equal to {LONGEST_PERIOD}'"
            ),
        ),
    ];

    for (case, status, period, expected) in rows {
        let mut body = json!({
            "repositoryName": PREMIUM_REPOSITORY,
            "repositoryType": PREMIUM,
            "imageId": {"imageDigest": digest.clone()},
            "status": status,
        });
        if let Some(period) = period {
            body["deprecationPeriodDays"] = json!(period);
        }
        let refusal = refused(
            &router,
            "SetImageStatus",
            body,
            "InvalidParameterException",
            case,
        )
        .await;
        let message = error_message(&refusal);
        assert_eq!(
            message, *expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // None of them set a status: the image is still the one the push left.
    let detail = described(
        &router,
        PREMIUM,
        PREMIUM_REPOSITORY,
        &digest,
        "the premium image after the refusals",
    )
    .await;
    assert_eq!(
        reported_status(&detail),
        (None, None),
        "case \"the premium image after the refusals\": expected no status and no deletion \
         instant, got {detail}"
    );
}

#[tokio::test]
async fn a_deprecated_image_is_scheduled_for_deletion_and_an_active_one_is_not() {
    let router = registry().await;

    // One row per way the rule is reached: the period asked for, how the image is named,
    // and whether it carries a tag at all.
    // (case, the tag pushed with the image, the identifier the call names it by, period)
    let rows: &[(&str, Option<&str>, &str, i64)] = &[
        ("the shortest period, named by digest", Some("a"), "digest", SHORTEST_PERIOD),
        ("a period inside the range, named by tag", Some("b"), "tag", 120),
        ("the longest period, named by digest and tag", Some("c"), "both", LONGEST_PERIOD),
        ("an untagged image, named by digest", None, "digest", 200),
    ];

    for (case, tag, naming, days) in rows {
        let digest = push(
            &router,
            PREMIUM,
            PREMIUM_REPOSITORY,
            &image_manifest(case),
            *tag,
            case,
        )
        .await;
        let image_id = match (*naming, tag) {
            ("tag", Some(tag)) => json!({"imageTag": tag}),
            ("both", Some(tag)) => json!({"imageDigest": digest.clone(), "imageTag": tag}),
            _ => json!({"imageDigest": digest.clone()}),
        };

        let before = SystemTime::now();
        let answered = ok(
            &router,
            "SetImageStatus",
            json!({
                "repositoryName": PREMIUM_REPOSITORY,
                "repositoryType": PREMIUM,
                "imageId": image_id.clone(),
                "status": DEPRECATED,
                "deprecationPeriodDays": days,
            }),
            case,
        )
        .await;
        let after = SystemTime::now();

        assert_eq!(
            answered["repositoryName"],
            json!(PREMIUM_REPOSITORY),
            "case {case:?}: expected the request's repository echoed, got {answered}"
        );
        assert_eq!(
            answered["repositoryType"],
            json!(PREMIUM),
            "case {case:?}: expected the tier echoed, got {answered}"
        );
        assert_eq!(
            answered["imageId"]["imageDigest"],
            json!(digest.clone()),
            "case {case:?}: expected the resolved digest reported, got {answered}"
        );
        assert_eq!(
            answered["status"],
            json!(DEPRECATED),
            "case {case:?}: expected the status set reported back, got {answered}"
        );
        let (_, answered_at) = reported_status(&answered);
        assert_scheduled_for(answered_at, before, after, *days, case);

        // What a later reader sees is what the call wrote.
        let detail = described(&router, PREMIUM, PREMIUM_REPOSITORY, &digest, case).await;
        let (described_status, described_at) = reported_status(&detail);
        assert_eq!(
            described_status.as_deref(),
            Some(DEPRECATED),
            "case {case:?}: expected DescribeImages to report the deprecated status, got {detail}"
        );
        assert_eq!(
            described_at, answered_at,
            "case {case:?}: expected DescribeImages to report the instant the call scheduled, \
             got {described_at:?} against {answered_at:?}"
        );

        // A tagged image reports the same pair through the tag reader.
        if let Some(tag) = tag {
            let tags = ok(
                &router,
                "DescribeImageTags",
                json!({"repositoryName": PREMIUM_REPOSITORY, "repositoryType": PREMIUM}),
                case,
            )
            .await;
            let entry = tags["imageTagDetails"]
                .as_array()
                .unwrap_or(&Vec::new())
                .iter()
                .find(|entry| entry["imageTag"] == json!(tag))
                .cloned()
                .unwrap_or_else(|| panic!("case {case:?}: expected a tag entry for {tag:?}"));
            let (tagged_status, tagged_at) = reported_status(&entry["imageDetail"]);
            assert_eq!(
                tagged_status.as_deref(),
                Some(DEPRECATED),
                "case {case:?}: expected the tag reader to report the status too, got {entry}"
            );
            assert_eq!(
                tagged_at, answered_at,
                "case {case:?}: expected the tag reader to report the same instant, got {entry}"
            );
        }

        // "ACTIVE: Cancels a pending deletion" — and the instant goes with it.
        let cancelled = ok(
            &router,
            "SetImageStatus",
            json!({
                "repositoryName": PREMIUM_REPOSITORY,
                "repositoryType": PREMIUM,
                "imageId": image_id,
                "status": ACTIVE,
            }),
            case,
        )
        .await;
        assert_eq!(
            reported_status(&cancelled),
            (Some(ACTIVE.to_string()), None),
            "case {case:?}: expected ACTIVE and no deletion instant, got {cancelled}"
        );
        let detail = described(&router, PREMIUM, PREMIUM_REPOSITORY, &digest, case).await;
        assert_eq!(
            reported_status(&detail),
            (Some(ACTIVE.to_string()), None),
            "case {case:?}: expected the cancelled deletion to be what a reader sees, got {detail}"
        );
    }
}

#[tokio::test]
async fn a_status_is_set_only_on_an_image_this_registry_holds() {
    let router = registry().await;
    let digest = push(
        &router,
        PREMIUM,
        PREMIUM_REPOSITORY,
        &image_manifest("resolution"),
        Some("current"),
        "the image the lookups resolve against",
    )
    .await;
    let absent = digest_of(&image_manifest("never-pushed"));

    // (case, the request, the error code it is refused with, the message)
    let rows: &[(&str, Value, &str, String)] = &[
        (
            "a digest no image of the repository carries",
            json!({"repositoryName": PREMIUM_REPOSITORY, "repositoryType": PREMIUM,
                   "imageId": {"imageDigest": absent.clone()}, "status": ACTIVE}),
            "ImageNotFoundException",
            format!(
                "The image with imageId {{imageDigest:'{absent}', imageTag:'null'}} does not \
                 exist within the repository with name '{PREMIUM_REPOSITORY}' in the registry \
                 with id '{REGISTRY_ID}'"
            ),
        ),
        (
            "a tag the repository does not carry",
            json!({"repositoryName": PREMIUM_REPOSITORY, "repositoryType": PREMIUM,
                   "imageId": {"imageTag": "absent"}, "status": ACTIVE}),
            "ImageNotFoundException",
            format!(
                "The image with imageId {{imageDigest:'null', imageTag:'absent'}} does not \
                 exist within the repository with name '{PREMIUM_REPOSITORY}' in the registry \
                 with id '{REGISTRY_ID}'"
            ),
        ),
        (
            "a tag that points at another digest",
            json!({"repositoryName": PREMIUM_REPOSITORY, "repositoryType": PREMIUM,
                   "imageId": {"imageDigest": absent.clone(), "imageTag": "current"},
                   "status": ACTIVE}),
            "ImageNotFoundException",
            format!(
                "The image with imageId {{imageDigest:'{absent}', imageTag:'current'}} does \
                 not exist within the repository with name '{PREMIUM_REPOSITORY}' in the \
                 registry with id '{REGISTRY_ID}'"
            ),
        ),
        (
            "an imageId naming neither a digest nor a tag",
            json!({"repositoryName": PREMIUM_REPOSITORY, "repositoryType": PREMIUM,
                   "imageId": {}, "status": ACTIVE}),
            "InvalidParameterException",
            "Invalid parameter at 'imageId' failed to satisfy constraint: 'Member must specify \
             either imageDigest or imageTag'"
                .to_string(),
        ),
        (
            "a premium repository this registry does not hold",
            json!({"repositoryName": "vendor/nothing-here", "repositoryType": PREMIUM,
                   "imageId": {"imageDigest": digest.clone()}, "status": ACTIVE}),
            "RepositoryNotFoundException",
            format!(
                "The repository with name 'vendor/nothing-here' does not exist in the registry \
                 with id '{REGISTRY_ID}'"
            ),
        ),
        (
            "another account's registry",
            json!({"repositoryName": PREMIUM_REPOSITORY, "repositoryType": PREMIUM,
                   "registryId": "999999999999",
                   "imageId": {"imageDigest": digest.clone()}, "status": ACTIVE}),
            "RepositoryNotFoundException",
            format!(
                "The repository with name '{PREMIUM_REPOSITORY}' does not exist in the registry \
                 with id '999999999999'"
            ),
        ),
    ];

    for (case, body, code, expected) in rows {
        let refusal = refused(&router, "SetImageStatus", body.clone(), code, case).await;
        let message = error_message(&refusal);
        assert_eq!(
            message, *expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );
    }

    // A name this registry holds only in the free tier is no premium repository: the
    // request named a repository that does not exist.
    let refusal = refused(
        &router,
        "SetImageStatus",
        json!({"repositoryName": FREE_REPOSITORY, "repositoryType": PREMIUM,
               "imageId": {"imageTag": "release"}, "status": ACTIVE}),
        "RepositoryNotFoundException",
        "the free repository addressed as a premium one",
    )
    .await;
    let message = error_message(&refusal);
    assert!(
        message.contains(FREE_REPOSITORY),
        "case \"the free repository addressed as a premium one\": expected the name in the \
         message, got {message:?}"
    );
}

#[tokio::test]
async fn a_manifest_list_is_deleted_before_the_images_it_references() {
    let router = registry().await;
    let child = push(
        &router,
        PREMIUM,
        PREMIUM_REPOSITORY,
        &image_manifest("referenced-child"),
        Some("child"),
        "the referenced image",
    )
    .await;
    let list = push(
        &router,
        PREMIUM,
        PREMIUM_REPOSITORY,
        &manifest_list(&[&child]),
        Some("list"),
        "the manifest list",
    )
    .await;

    let set = |image: String, status: &'static str, days: Option<i64>| {
        let mut body = json!({
            "repositoryName": PREMIUM_REPOSITORY,
            "repositoryType": PREMIUM,
            "imageId": {"imageDigest": image},
            "status": status,
        });
        if let Some(days) = days {
            body["deprecationPeriodDays"] = json!(days);
        }
        body
    };

    // The child cannot be deprecated while the list that references it is not.
    let refusal = refused(
        &router,
        "SetImageStatus",
        set(child.clone(), DEPRECATED, Some(SHORTEST_PERIOD)),
        "ValidationException",
        "the child of an active manifest list",
    )
    .await;
    let message = error_message(&refusal);
    assert!(
        message.contains(&child) && message.contains(&list),
        "case \"the child of an active manifest list\": expected the image and the list named, \
         got {message:?}"
    );

    // Nor while the list is scheduled for deletion AFTER it.
    ok(
        &router,
        "SetImageStatus",
        set(list.clone(), DEPRECATED, Some(LONGEST_PERIOD)),
        "the list deprecated last",
    )
    .await;
    refused(
        &router,
        "SetImageStatus",
        set(child.clone(), DEPRECATED, Some(SHORTEST_PERIOD)),
        "ValidationException",
        "the list deleted after the image it references",
    )
    .await;

    // With the list scheduled for deletion first, the image it references may follow.
    ok(
        &router,
        "SetImageStatus",
        set(list.clone(), DEPRECATED, Some(SHORTEST_PERIOD)),
        "the list deprecated first",
    )
    .await;
    let deprecated = ok(
        &router,
        "SetImageStatus",
        set(child.clone(), DEPRECATED, Some(LONGEST_PERIOD)),
        "the image behind a list deleted before it",
    )
    .await;
    assert_eq!(
        deprecated["status"],
        json!(DEPRECATED),
        "case \"the image behind a list deleted before it\": expected the status set, got \
         {deprecated}"
    );

    // And the list cannot be made active again while it still references a deprecated
    // image.
    let refusal = refused(
        &router,
        "SetImageStatus",
        set(list.clone(), ACTIVE, None),
        "ValidationException",
        "a list over a deprecated image",
    )
    .await;
    let message = error_message(&refusal);
    assert!(
        message.contains(&child),
        "case \"a list over a deprecated image\": expected the deprecated image named, got \
         {message:?}"
    );

    // Once the image is active again, so may the list be.
    ok(
        &router,
        "SetImageStatus",
        set(child.clone(), ACTIVE, None),
        "the referenced image made active",
    )
    .await;
    let activated = ok(
        &router,
        "SetImageStatus",
        set(list.clone(), ACTIVE, None),
        "the list made active",
    )
    .await;
    assert_eq!(
        reported_status(&activated),
        (Some(ACTIVE.to_string()), None),
        "case \"the list made active\": expected ACTIVE and no deletion instant, got {activated}"
    );
}

#[tokio::test]
async fn the_status_of_one_image_says_nothing_about_another() {
    let router = registry().await;
    let touched = push(
        &router,
        PREMIUM,
        PREMIUM_REPOSITORY,
        &image_manifest("touched"),
        Some("touched"),
        "the image a call acts on",
    )
    .await;
    let untouched = push(
        &router,
        PREMIUM,
        PREMIUM_REPOSITORY,
        &image_manifest("untouched"),
        Some("untouched"),
        "the image beside it",
    )
    .await;

    ok(
        &router,
        "SetImageStatus",
        json!({
            "repositoryName": PREMIUM_REPOSITORY,
            "repositoryType": PREMIUM,
            "imageId": {"imageDigest": touched.clone()},
            "status": DEPRECATED,
            "deprecationPeriodDays": SHORTEST_PERIOD,
        }),
        "the image a call acts on",
    )
    .await;

    let detail = described(
        &router,
        PREMIUM,
        PREMIUM_REPOSITORY,
        &untouched,
        "the image beside it",
    )
    .await;
    assert_eq!(
        reported_status(&detail),
        (None, None),
        "case \"the image beside it\": expected no status and no deletion instant, got {detail}"
    );

    // The refused calls of this suite never reach the store, and the one that did leaves
    // exactly one image carrying a status.
    let page = ok(
        &router,
        "DescribeImages",
        json!({"repositoryName": PREMIUM_REPOSITORY, "repositoryType": PREMIUM}),
        "the whole premium repository",
    )
    .await;
    let with_status: Vec<&Value> = page["imageDetails"]
        .as_array()
        .map(|details| {
            details
                .iter()
                .filter(|detail| detail.get("imageStatus").is_some())
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        with_status.len(),
        1,
        "case \"the whole premium repository\": expected exactly one image carrying a status, \
         got {page}"
    );
    // A deprecation period is reported as an instant in the future, never as the period.
    let (_, scheduled) = reported_status(with_status[0]);
    let soonest = epoch_seconds(SystemTime::now() + Duration::from_secs(1));
    assert!(
        scheduled.is_some_and(|at| at as i64 > soonest),
        "case \"the whole premium repository\": expected a deletion instant in the future, got \
         {scheduled:?}"
    );
}

#[tokio::test]
async fn setting_a_status_is_idempotent_in_what_a_reader_sees() {
    let router = registry().await;
    let digest = push(
        &router,
        PREMIUM,
        PREMIUM_REPOSITORY,
        &image_manifest("repeated"),
        None,
        "the repeated call",
    )
    .await;
    let body = json!({
        "repositoryName": PREMIUM_REPOSITORY,
        "repositoryType": PREMIUM,
        "imageId": {"imageDigest": digest.clone()},
        "status": ACTIVE,
    });

    for round in 1..=3 {
        let case = format!("round {round}");
        let answered = ok(&router, "SetImageStatus", body.clone(), &case).await;
        assert_eq!(
            reported_status(&answered),
            (Some(ACTIVE.to_string()), None),
            "case {case:?}: expected ACTIVE and no deletion instant, got {answered}"
        );
        let detail = described(&router, PREMIUM, PREMIUM_REPOSITORY, &digest, &case).await;
        assert_eq!(
            reported_status(&detail),
            (Some(ACTIVE.to_string()), None),
            "case {case:?}: expected the reader to agree, got {detail}"
        );
    }

    // A status is not a read: describing the image does not move it.
    let (status, _) = reported_status(
        &described(
            &router,
            PREMIUM,
            PREMIUM_REPOSITORY,
            &digest,
            "after the reads",
        )
        .await,
    );
    assert_eq!(
        status.as_deref(),
        Some(ACTIVE),
        "case \"after the reads\": expected the status to survive the reads, got {status:?}"
    );
    let (code, _) = call(
        &router,
        "SetImageStatus",
        json!({
            "repositoryName": PREMIUM_REPOSITORY,
            "repositoryType": PREMIUM,
            "imageId": {"imageDigest": digest},
            "status": DEPRECATED,
            "deprecationPeriodDays": SHORTEST_PERIOD,
        }),
    )
    .await;
    assert_eq!(
        code, 200,
        "case \"after the reads\": expected a later deprecation to be served, got {code}"
    );
}
