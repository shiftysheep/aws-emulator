// SPDX-License-Identifier: CC0-1.0

//! What a mutating subscription request is told when the `If-Match` it carried is not the
//! record's current entity tag.
//!
//! RULE: an `If-Match` value that is not the subscription's current entity tag is refused as
//! a value the caller has to correct in its next request — HTTP 400 `ValidationException`
//! with `Invalid or outdated ETag '<the rejected tag>': retrieve current ETag and retry.`,
//! naming the subscription to re-read in `resourceId` — and the sentence's single variable
//! part is the tag the request carried, quoted back BYTE FOR BYTE however it is written, so a
//! caller holding several tags is told which one was refused.
//! The refusal writes nothing, and the record's current tag is then admitted by the same
//! call. `ConflictException` (HTTP 409) is not that refusal: the model declares both classes
//! on all six `ifMatch`-bearing operations and picks between them for neither trigger
//! (`smithy_query(query="operation", operation="CancelSubscription")`), and this service
//! leaves the conflict for a conflicting state of the subscription itself — a change already
//! pending on it, which `a_lost_version_is_the_validation_class` pins beside this one.
//!
//! What this suite adds to `precondition_failure_is_one_mapping`'s table of the mapping's two
//! arms — which drives the six `ifMatch`-bearing operations through both arms, so this suite
//! does not repeat them — is the VARIABLE part of the sentence: its rows are tags DERIVED from
//! the record's own current tag — the form a client that cached a tag and had it invalidated
//! actually sends — and tags written with the characters the sentence's own quoting could
//! swallow, each asserted to come back exactly as it was sent. The row sequence is the one a
//! client under optimistic concurrency walks: refused on a stale tag, the subscription
//! unchanged, and cancelled under the tag it then reads.
//!
//! The HTTP harness is `subscription_wire_form`'s, so this file adds no second copy of it,
//! and no row waits on wall-clock time.

use serde_json::json;

use super::precondition_failure_is_one_mapping::etag_mismatch_message;
use super::subscription_wire_form::{call, create, create_body, router};

/// The rejected tag is quoted back exactly as the request wrote it, whatever it is written
/// with.
///
/// The rows derive the rejected tag from the record's CURRENT tag, so each is a value a
/// client that cached a tag and lost it really sends, and they differ along how it is
/// derived: a suffix, a prefix, the tag doubled, a tag carrying the quote character the
/// sentence itself uses, one carrying a space, one carrying the colon that separates the
/// sentence's two halves, an empty tag and a long one. One subscription answers them all:
/// the refusal is inert, so no row can disturb the next.
#[tokio::test]
async fn the_refused_tag_is_quoted_back_verbatim() {
    let router = router();
    // The free tier of the family whose composition the model documents, activated by the
    // create, so every row's call is weighed on its tag rather than on the record's state.
    let created = create(
        &router,
        create_body("CloudFront", "FREE", 2, None, Some("IMMEDIATE")),
    )
    .await;
    let arn = created.string("arn");
    let current = created.require_etag("the subject");

    let rejected = [
        ("a suffix on the current tag", format!("{current}-stale")),
        ("a prefix on the current tag", format!("stale-{current}")),
        ("the current tag doubled", format!("{current}{current}")),
        (
            "a tag carrying the quote character",
            format!("'{current}'"),
        ),
        ("a tag carrying a space", format!("{current} stale")),
        ("a tag carrying a colon", format!("etag:{current}")),
        ("an empty tag", String::new()),
        ("a long tag", "f".repeat(128)),
    ];

    for (case, tag) in &rejected {
        assert_ne!(
            *tag, current,
            "case {case:?}: the rejected tag must differ from the record's current one"
        );

        let refused = call(
            &router,
            "CancelSubscription",
            json!({"arn": arn.clone()}),
            Some(tag),
        )
        .await;
        assert_eq!(
            (refused.status, refused.error_code.as_deref()),
            (400, Some("ValidationException")),
            "case {case:?}: expected 400 ValidationException, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            refused.message(case),
            etag_mismatch_message(tag),
            "case {case:?}: the sentence must quote {tag:?} back as it was sent, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.opt_string("resourceId").as_deref(),
            Some(arn.as_str()),
            "case {case:?}: the refusal must name the subscription to re-read, got {:?}",
            refused.body
        );
        assert_eq!(
            refused.etag, None,
            "case {case:?}: a refused mutation publishes no entity tag, got {:?}",
            refused.etag
        );

        // Inert: the subscription is still the ACTIVE record the create published, with no
        // scheduled change and the tag it had.
        let unchanged = call(&router, "GetSubscription", json!({"arn": arn.clone()}), None).await;
        assert_eq!(
            unchanged.body, created.body,
            "case {case:?}: a refused cancel must not change the subscription"
        );
        assert_eq!(
            unchanged.require_etag(case),
            current,
            "case {case:?}: a refused cancel must not mint a new tag"
        );
    }

    // The tag the record does publish is admitted by the very same call.
    let accepted = call(
        &router,
        "CancelSubscription",
        json!({"arn": arn}),
        Some(&current),
    )
    .await;
    assert_eq!(
        accepted.status, 200,
        "case \"the record's current tag\": the cancel must be served, got {} {:?}",
        accepted.status, accepted.body
    );
    assert_eq!(
        accepted.body["scheduledChange"]["changeType"].as_str(),
        Some("CANCELLATION"),
        "case \"the record's current tag\": the cancel must schedule one, got {:?}",
        accepted.body
    );
}
