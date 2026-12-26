// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the two members every answer that reports a stored SUBSCRIPTION
//! carries beside its status: whether the access has been PUSHED to the principal that holds
//! it, and WHO last changed the record.
//!
//! Two rules, each asserted over a TABLE of subscriptions rather than one request:
//!
//! 1. Every answer that reports a subscription states, under `pushedSubscription`, that the
//!    access the subscription records has been pushed to the principal that holds it: the
//!    access is delivered with the record that materialises it, and giving it up again does
//!    not undo the delivery, so the member is reported — as a boolean, true — on every
//!    subscription this service reports, whatever its status and whichever operation reports
//!    it (the read of one, the two calls that give its access up, and each entry of a page of
//!    them).
//! 2. `updatedBy` reports the DataZone user whose call last CHANGED the subscription. A
//!    subscription is not originated by the call that records it — the access is materialised
//!    by a decision taken on an ask the domain already held — so the record carries that
//!    principal as its last updater as well as its creator from the moment it exists, and
//!    each later change to it (a revoke, a cancel) replaces the member with the caller that
//!    made that change.
//!
//! The rows differ along what the rules generalise over: the subscription's lifecycle status
//! (approved, cancelled, revoked) and which operation reports it. A second case varies the
//! CREATOR away from the caller, so a response that restated `createdBy` under `updatedBy`
//! fails where one that reports the last change passes.
//!
//! Every assertion is made on the HTTP answer. Two FIXTURE seams reach into the store — the
//! DataZone user a producing project belongs to ([`crate::harness::attribute_project_to`]),
//! because no wire call records a project another user owns, and the user a stored
//! subscription was created by ([`attribute_subscription_to`]), because this emulator
//! authenticates every caller as one user. Nothing is ASSERTED from a store.

use crate::harness::{attribute_project_to, Emulator, DESIGNATION_PROJECT_CONTRIBUTOR};
use crate::subscription_request_decisions::publish_asset_listing;
use serde_json::{json, Value};
use service_com_amazonaws_datazone_datazone::state::{
    CALLER_USER_PROFILE_ID, SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
    SUBSCRIPTION_REQUEST_STATUS_PENDING, SUBSCRIPTION_STATUS_APPROVED,
    SUBSCRIPTION_STATUS_CANCELLED, SUBSCRIPTION_STATUS_REVOKED,
};
use std::sync::Arc;

/// A `UserProfileId`-shaped id of some OTHER DataZone user (hex groups 8-4-4-4-12,
/// smithy_query shape="UserProfileId"), and not the one this emulator authenticates the
/// caller as: who the producing project belongs to, so every ask made here awaits a decision
/// and there is an accept to take.
const ANOTHER_OWNER: &str = "f0e1d2c3-b4a5-4968-8716-253443526170";

/// A second such id: the user a stored subscription is attributed to in the case that varies
/// the creator away from the caller.
const ANOTHER_CREATOR: &str = "0a1b2c3d-4e5f-4061-8273-8495a6b7c8d9";

/// The member a reported subscription states its push state under — a member the model
/// declares on none of the shapes that report a subscription, which the live wire carries on
/// every one of them.
const PUSHED_SUBSCRIPTION: &str = "pushedSubscription";

/// A member of a response body as a string, or `"<absent>"` so a message says which member
/// was missing.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string()
}

/// A domain holding a producing project with a published listing and a consuming project,
/// with the producing project in [`ANOTHER_OWNER`]'s hands.
struct Catalog {
    domain: String,
    consumer: String,
    listing: String,
}

/// Build the fixture: a settled domain, two projects and a listing publishing an asset of the
/// producer's own custom type, the producing project handed to somebody else.
async fn catalog(
    dz: &Emulator,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    asset_type: &str,
) -> Catalog {
    let domain = dz.available_domain(name).await;
    let producer = dz.project(&domain, "producer").await;
    let consumer = dz.project(&domain, "consumer").await;
    let (_, listing) = publish_asset_listing(dz, &domain, &producer, asset_type).await;
    attribute_project_to(engine, &domain, &producer, ANOTHER_OWNER);
    // The producing project is somebody else's now, so the ask awaits a decision; the
    // calling identity still holds a non-owner MEMBERSHIP in it, which is who a decision
    // over what the project publishes is taken by.
    dz.add_member(
        &domain,
        &producer,
        CALLER_USER_PROFILE_ID,
        DESIGNATION_PROJECT_CONTRIBUTOR,
    )
    .await;
    Catalog {
        domain,
        consumer,
        listing,
    }
}

/// Attribute the stored subscription `subscription` of `domain` to the DataZone user
/// `user_profile_id`, as though that user's decision had materialised it.
///
/// A FIXTURE seam, for the reason the module doc states: this emulator authenticates every
/// caller as one user, so no sequence of wire calls records a subscription another user
/// created. Nothing is asserted from the store.
fn attribute_subscription_to(
    engine: &Arc<engine::InMemoryEngine>,
    domain: &str,
    subscription: &str,
    user_profile_id: &str,
) {
    let state = service_com_amazonaws_datazone_datazone::state::service_state(&**engine)
        .expect("the DataZone store is reachable");
    let mut store = state.lock();
    let stored = store
        .domains
        .get_mut(domain)
        .and_then(|domain| domain.subscriptions.get_mut(subscription))
        .expect("the fixture's subscription is stored");
    stored.created_by = user_profile_id.to_string();
    stored.updated_by = Some(user_profile_id.to_string());
}

/// Ask for access to `catalog`'s listing on behalf of its consuming project, let the awaited
/// decision accept it, and answer the id of the subscription that decision materialised.
async fn granted_subscription(dz: &Emulator, catalog: &Catalog) -> String {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{}/subscription-requests", catalog.domain),
            Some(json!({
                "subscribedPrincipals": [{ "project": { "identifier": catalog.consumer } }],
                "subscribedListings": [{ "identifier": catalog.listing }],
                "requestReason": "the consumer asks for the published asset",
            })),
        )
        .await;
    assert_eq!(
        (created.status, created.s("status")),
        (201, SUBSCRIPTION_REQUEST_STATUS_PENDING.to_string()),
        "asking for access: expected 201 PENDING, got {} {:?}",
        created.status,
        created.body
    );
    let request = created.s("id");
    let decided = dz
        .call(
            "PUT",
            &format!(
                "/v2/domains/{}/subscription-requests/{request}/accept",
                catalog.domain
            ),
            None,
        )
        .await;
    assert_eq!(
        (decided.status, decided.s("status")),
        (200, SUBSCRIPTION_REQUEST_STATUS_ACCEPTED.to_string()),
        "accepting the ask: expected 200 ACCEPTED, got {} {:?}",
        decided.status,
        decided.body
    );
    let listed = dz
        .call(
            "GET",
            &format!(
                "/v2/domains/{}/subscriptions?subscriptionRequestIdentifier={request}",
                catalog.domain
            ),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the subscriptions of {request}: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    let found = listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    assert_eq!(
        found.len(),
        1,
        "the accepted ask materialised exactly one access, got {:?}",
        listed.body
    );
    member(&found[0], "id")
}

/// The one subscription of `domain` that `ListSubscriptions` reports under `subscription`,
/// read from the page of the `status` it is in.
///
/// The status is named because a listing that names none is a listing of the APPROVED ones
/// alone ("if not provided, by default, Amazon DataZone returns only APPROVED subscriptions",
/// smithy_query query="doc" shape="ListSubscriptionsInput" member="status").
async fn listed_subscription(
    dz: &Emulator,
    domain: &str,
    subscription: &str,
    status: &str,
) -> Value {
    let listed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/subscriptions?status={status}"),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the subscriptions of {domain}: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    let found: Vec<Value> = listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .filter(|item| member(item, "id") == subscription)
                .cloned()
                .collect()
        })
        .unwrap_or_default();
    assert_eq!(
        found.len(),
        1,
        "the page reports subscription {subscription} exactly once, got {:?}",
        listed.body
    );
    found[0].clone()
}

/// Assert that `reported` — a body or a page entry reporting the subscription — states the
/// access as pushed and names `updated_by` as the last caller to change it.
fn assert_push_and_audit(case: &str, what: &str, reported: &Value, updated_by: &str) {
    assert_eq!(
        reported.get(PUSHED_SUBSCRIPTION),
        Some(&Value::Bool(true)),
        "case {case:?}: {what} states the access as pushed, got {reported:?}"
    );
    assert_eq!(
        member(reported, "updatedBy"),
        updated_by.to_string(),
        "case {case:?}: {what} names the caller that last changed the record, got {reported:?}"
    );
}

#[tokio::test]
async fn every_answer_reporting_a_subscription_states_its_push_state_and_last_updater() {
    // The rows differ along what the rules generalise over: the lifecycle status the
    // subscription is reported in, and so which call last changed it.
    let rows: Vec<(&str, Option<(&str, &str)>)> = vec![
        ("the access as the decision materialised it", None),
        (
            "the access the subscriber gave up",
            Some(("cancel", SUBSCRIPTION_STATUS_CANCELLED)),
        ),
        (
            "the access the producer took away",
            Some(("revoke", SUBSCRIPTION_STATUS_REVOKED)),
        ),
    ];

    for (index, (label, given_up)) in rows.into_iter().enumerate() {
        let (dz, engine) = Emulator::with_engine();
        let catalog = catalog(
            &dz,
            &engine,
            &format!("subscription-push-{index}"),
            "PushedType",
        )
        .await;
        let subscription = granted_subscription(&dz, &catalog).await;

        // The call that gives the access up reports the record it just changed.
        let expected_status = match given_up {
            None => SUBSCRIPTION_STATUS_APPROVED,
            Some((call, status)) => {
                let answer = dz
                    .call(
                        "PUT",
                        &format!(
                            "/v2/domains/{}/subscriptions/{subscription}/{call}",
                            catalog.domain
                        ),
                        None,
                    )
                    .await;
                assert_eq!(
                    (answer.status, answer.s("status")),
                    (200, status.to_string()),
                    "case {label:?}: giving the access up with {call}: expected 200 {status}, \
                     got {} {:?}",
                    answer.status,
                    answer.body
                );
                assert_push_and_audit(
                    label,
                    &format!("the {call} answer"),
                    &answer.body,
                    CALLER_USER_PROFILE_ID,
                );
                status
            }
        };

        // The authoritative read of the one subscription.
        let read = dz
            .call(
                "GET",
                &format!("/v2/domains/{}/subscriptions/{subscription}", catalog.domain),
                None,
            )
            .await;
        assert_eq!(
            (read.status, read.s("status")),
            (200, expected_status.to_string()),
            "case {label:?}: reading {subscription}: expected 200 {expected_status}, got {} {:?}",
            read.status,
            read.body
        );
        assert_push_and_audit(label, "the read", &read.body, CALLER_USER_PROFILE_ID);
        // An untouched access reports the principal whose decision materialised it as both
        // its creator and its last updater: that decision is itself the change.
        assert_eq!(
            read.s("createdBy"),
            CALLER_USER_PROFILE_ID.to_string(),
            "case {label:?}: the read names the principal that materialised the access, got {:?}",
            read.body
        );

        // And every entry of the page reporting it states the same.
        let entry = listed_subscription(&dz, &catalog.domain, &subscription, expected_status).await;
        assert_eq!(
            member(&entry, "status"),
            expected_status.to_string(),
            "case {label:?}: the page reports {subscription} as {expected_status}, got {entry:?}"
        );
        assert_push_and_audit(label, "the page entry", &entry, CALLER_USER_PROFILE_ID);
        // The page is a view of the same record the read answers, so the published listing
        // it reports — down to the `forms` string — is the one the read reports.
        assert_eq!(
            entry.get("subscribedListing"),
            read.body.get("subscribedListing"),
            "case {label:?}: the page and the read report one subscribed listing, got \
             {entry:?} and {:?}",
            read.body
        );
    }
}

#[tokio::test]
async fn updated_by_names_the_caller_that_changed_the_record_not_its_creator() {
    let (dz, engine) = Emulator::with_engine();
    let catalog = catalog(&dz, &engine, "subscription-last-updater", "UpdatedByType").await;
    let subscription = granted_subscription(&dz, &catalog).await;
    // The access was materialised by somebody else's decision, so the creator this read
    // reports is not the caller that cancels it below.
    attribute_subscription_to(&engine, &catalog.domain, &subscription, ANOTHER_CREATOR);

    let read = dz
        .call(
            "GET",
            &format!("/v2/domains/{}/subscriptions/{subscription}", catalog.domain),
            None,
        )
        .await;
    assert_eq!(
        (
            read.status,
            read.s("createdBy"),
            read.s("updatedBy"),
            read.body.get(PUSHED_SUBSCRIPTION).cloned(),
        ),
        (
            200,
            ANOTHER_CREATOR.to_string(),
            ANOTHER_CREATOR.to_string(),
            Some(Value::Bool(true)),
        ),
        "an access nobody has changed since reports its creator as its last updater, got {} {:?}",
        read.status,
        read.body
    );

    let cancelled = dz
        .call(
            "PUT",
            &format!(
                "/v2/domains/{}/subscriptions/{subscription}/cancel",
                catalog.domain
            ),
            None,
        )
        .await;
    assert_eq!(
        (
            cancelled.status,
            cancelled.s("status"),
            cancelled.s("createdBy"),
            cancelled.s("updatedBy"),
        ),
        (
            200,
            SUBSCRIPTION_STATUS_CANCELLED.to_string(),
            ANOTHER_CREATOR.to_string(),
            CALLER_USER_PROFILE_ID.to_string(),
        ),
        "the cancel names the caller that made the change and leaves the creator alone, got {} \
         {:?}",
        cancelled.status,
        cancelled.body
    );

    // The readers report that same change from this call on.
    let read_again = dz
        .call(
            "GET",
            &format!("/v2/domains/{}/subscriptions/{subscription}", catalog.domain),
            None,
        )
        .await;
    assert_eq!(
        (read_again.s("createdBy"), read_again.s("updatedBy")),
        (
            ANOTHER_CREATOR.to_string(),
            CALLER_USER_PROFILE_ID.to_string(),
        ),
        "the read reports the change the cancel recorded, got {} {:?}",
        read_again.status,
        read_again.body
    );
    let entry = listed_subscription(
        &dz,
        &catalog.domain,
        &subscription,
        SUBSCRIPTION_STATUS_CANCELLED,
    )
    .await;
    assert_eq!(
        (member(&entry, "createdBy"), member(&entry, "updatedBy")),
        (
            ANOTHER_CREATOR.to_string(),
            CALLER_USER_PROFILE_ID.to_string(),
        ),
        "the page entry reports it too, got {entry:?}"
    );
}
