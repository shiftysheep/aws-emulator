// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WITHDRAWING a DataZone subscription request: what
//! `DeleteSubscriptionRequest` removes, and what it refuses.
//!
//! Every assertion is made on the HTTP answer only — a handler that answered from a
//! hardcoded value instead of from the store fails here. One FIXTURE seam reaches into a
//! store, the shared helper every suite that needs a project the caller does not own uses
//! ([`crate::harness::attribute_project_to`]), because a project is attributed to the user
//! that created it and this emulator authenticates every caller as one user. Nothing is
//! ASSERTED from a store.
//!
//! The rules under test, each asserted over a TABLE of inputs:
//!
//! 1. An ask that granted NO access is removed: the call answers 204 with no members, the
//!    reader answers the modelled miss for the identifier from then on, the domain's listing
//!    of requests no longer reports it, and a second delete is a miss too — the operation is
//!    not `@idempotent`. Whichever way the ask reached that state (awaiting a decision, or
//!    settled by a reject), and whatever else the domain holds, only the ask addressed goes.
//! 2. An ask the access is GRANTED under is not removable: the call conflicts with the
//!    status the stored request carries, so it is refused 409 `ConflictException` and the
//!    stored record — its status, its reason and the instant it was last updated — is left
//!    exactly as the decision left it.
//! 3. A delete addressing a domain this store serves none for is denied, and one addressing
//!    a request the domain does not hold — including one made in ANOTHER domain — is a miss;
//!    neither removes anything.

use crate::harness::{attribute_project_to, Emulator, DESIGNATION_PROJECT_CONTRIBUTOR};
// The listing fixture every subscription suite shares, and the reader they all round-trip
// through, so nothing here carries a second copy of either.
use crate::subscription_request_decisions::{publish_asset_listing, read_back};
use serde_json::{json, Value};
// The messages and enum members as the service states them, so a drift between these and
// what goes on the wire fails here.
use service_com_amazonaws_datazone_datazone::state::{
    cannot_delete_subscription_request_message, ResourceKind,
    SUBSCRIPTION_REQUEST_STATUS_ACCEPTED, SUBSCRIPTION_REQUEST_STATUS_PENDING,
    SUBSCRIPTION_REQUEST_STATUS_REJECTED,
};
use std::sync::Arc;

/// A `UserProfileId`-shaped id of some OTHER DataZone user (hex groups 8-4-4-4-12,
/// smithy_query shape="UserProfileId"): who a producing project the caller does not own
/// belongs to, so an ask made against its listing awaits a decision.
const ANOTHER_OWNER: &str = "a1b2c3d4-5e6f-4a7b-8c9d-0e1f2a3b4c5d";

/// The DataZone user every call here is made as, read from the service's own constant.
const CALLER: &str = service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID;

/// The reason the fixture's asks are made for.
const REASON: &str = "the quarterly report needs this data";

/// A domain with a producing project that published a listing, and a consuming project that
/// asks for access to it.
struct Catalog {
    domain: String,
    consumer: String,
    listing: String,
}

/// Build the fixture: a settled domain, a producing and a consuming project, and a listing
/// publishing an asset of the producer's own custom type.
///
/// `owned_by_the_caller` decides whether the PRODUCING project stays with the identity every
/// call here is made as. It does not when an ask has to await a decision, because an ask for
/// access to data the asker already owns is resolved when it is made.
async fn catalog(
    dz: &Emulator,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    owned_by_the_caller: bool,
) -> Catalog {
    let domain = dz.available_domain(name).await;
    let producer = dz.project(&domain, "producer").await;
    let consumer = dz.project(&domain, "consumer").await;
    let (_, listing) = publish_asset_listing(dz, &domain, &producer, "Withdrawable").await;
    if !owned_by_the_caller {
        attribute_project_to(engine, &domain, &producer, ANOTHER_OWNER);
        // The producing project is somebody else's now, so the calling identity holds a
        // non-owner MEMBERSHIP in it instead: a decision over what a project publishes is
        // taken by that project's members, and the cases here settle an ask by deciding it.
        dz.add_member(&domain, &producer, CALLER, DESIGNATION_PROJECT_CONTRIBUTOR)
            .await;
    }
    Catalog {
        domain,
        consumer,
        listing,
    }
}

/// Ask for access to `catalog`'s listing for its consumer project, and answer the id of the
/// request that was created.
async fn ask(dz: &Emulator, catalog: &Catalog) -> String {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{}/subscription-requests", catalog.domain),
            Some(json!({
                "subscribedPrincipals": [{ "project": { "identifier": catalog.consumer } }],
                "subscribedListings": [{ "identifier": catalog.listing }],
                "requestReason": REASON,
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "asking for access: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.s("id")
}

/// Withdraw the ask `id` of `domain`.
async fn withdraw(dz: &Emulator, domain: &str, id: &str) -> crate::harness::Answer {
    dz.call(
        "DELETE",
        &format!("/v2/domains/{domain}/subscription-requests/{id}"),
        None,
    )
    .await
}

/// Take `decision` ("accept" or "reject") on the ask `id` of `domain`.
async fn decide(dz: &Emulator, domain: &str, id: &str, decision: &str) {
    let decided = dz
        .call(
            "PUT",
            &format!("/v2/domains/{domain}/subscription-requests/{id}/{decision}"),
            None,
        )
        .await;
    assert_eq!(
        decided.status, 200,
        "taking the {decision} decision: expected 200, got {} {:?}",
        decided.status, decided.body
    );
}

/// The ids `ListSubscriptionRequests` reports for `domain` in `status`.
async fn listed(dz: &Emulator, domain: &str, status: &str) -> Vec<String> {
    let listing = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/subscription-requests?status={status}"),
            None,
        )
        .await;
    assert_eq!(
        listing.status, 200,
        "listing {status} requests: expected 200, got {} {:?}",
        listing.status, listing.body
    );
    listing
        .body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.get("id")
                        .and_then(Value::as_str)
                        .unwrap_or("<absent>")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// A member of a body as a string, or `"<absent>"` so a message says which member was
/// missing.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string()
}

#[tokio::test]
async fn an_ask_that_granted_no_access_is_removed() {
    // The rows span the class: HOW the ask reached a state that holds no access (awaiting a
    // decision, revised while it waited, or settled by a reject), and WHAT ELSE the domain
    // holds beside it, because a delete takes the ask addressed and nothing else.
    //
    // (label, decision taken, revised first, companion asks, the status it carries)
    let rows: Vec<(&str, Option<&str>, bool, usize, &str)> = vec![
        (
            "an ask still awaiting a decision",
            None,
            false,
            0,
            SUBSCRIPTION_REQUEST_STATUS_PENDING,
        ),
        (
            "an ask revised while it waited",
            None,
            true,
            0,
            SUBSCRIPTION_REQUEST_STATUS_PENDING,
        ),
        (
            "an ask a reject settled",
            Some("reject"),
            false,
            0,
            SUBSCRIPTION_REQUEST_STATUS_REJECTED,
        ),
        (
            "one open ask of three the domain holds",
            None,
            false,
            2,
            SUBSCRIPTION_REQUEST_STATUS_PENDING,
        ),
    ];

    for (index, (label, decision, revised, companions, status)) in rows.into_iter().enumerate() {
        let (dz, engine) = Emulator::with_engine();
        let catalog = catalog(&dz, &engine, &format!("withdrawal-{index}"), false).await;
        let id = ask(&dz, &catalog).await;
        let mut others = Vec::new();
        for _ in 0..companions {
            others.push(ask(&dz, &catalog).await);
        }
        if revised {
            let revision = dz
                .call(
                    "PATCH",
                    &format!(
                        "/v2/domains/{}/subscription-requests/{id}",
                        catalog.domain
                    ),
                    Some(json!({ "requestReason": "a revised reason" })),
                )
                .await;
            assert_eq!(
                revision.status, 200,
                "case {label:?}: revising the ask: expected 200, got {} {:?}",
                revision.status, revision.body
            );
        }
        if let Some(decision) = decision {
            decide(&dz, &catalog.domain, &id, decision).await;
        }

        // It reads and lists before the delete, so the miss afterwards is the delete's doing.
        let before = read_back(&dz, &catalog.domain, &id).await;
        assert_eq!(
            member(&before, "status"),
            status,
            "case {label:?}: the fixture's ask must carry the status under test, got {before:?}"
        );
        assert!(
            listed(&dz, &catalog.domain, status).await.contains(&id),
            "case {label:?}: the ask must be listed before the delete, got {:?}",
            listed(&dz, &catalog.domain, status).await
        );

        let removed = withdraw(&dz, &catalog.domain, &id).await;
        assert_eq!(
            removed.status, 204,
            "case {label:?}: expected 204, got {} {:?}",
            removed.status, removed.body
        );
        // `DeleteSubscriptionRequest` has no output members (smithy_query
        // operation="DeleteSubscriptionRequest"), so a 204 carries nothing.
        assert!(
            removed.body == Value::Null || removed.body == json!({}),
            "case {label:?}: a 204 must carry no members, got {:?}",
            removed.body
        );

        // The reader and a SECOND delete both answer the modelled miss — the operation is not
        // `@idempotent` — with the service's own fixed sentence and never the identifier the
        // caller sent.
        assert_eq!(
            ResourceKind::SubscriptionRequest.not_found_message(),
            "subscriptionRequest entity not found",
            "case {label:?}: the sentence DataZone words a missing request with, stated in one \
             place, got {:?}",
            ResourceKind::SubscriptionRequest.not_found_message()
        );
        let expected_miss = (
            404u16,
            "ResourceNotFoundException".to_string(),
            ResourceKind::SubscriptionRequest.not_found_message(),
        );
        let gone = dz
            .call(
                "GET",
                &format!("/v2/domains/{}/subscription-requests/{id}", catalog.domain),
                None,
            )
            .await;
        assert_eq!(
            (gone.status, gone.error_code.clone(), gone.s("message")),
            expected_miss,
            "case {label:?}: the reader must report the removal, got {} {:?}",
            gone.status,
            gone.body
        );
        let again = withdraw(&dz, &catalog.domain, &id).await;
        assert_eq!(
            (again.status, again.error_code.clone(), again.s("message")),
            expected_miss,
            "case {label:?}: a second delete must be a miss, got {} {:?}",
            again.status,
            again.body
        );
        assert!(
            !listed(&dz, &catalog.domain, status).await.contains(&id),
            "case {label:?}: the listing must not report the removed ask, got {:?}",
            listed(&dz, &catalog.domain, status).await
        );

        // Only the ask addressed went: every other ask the domain holds still reads back and
        // is still listed.
        let still_listed = listed(&dz, &catalog.domain, SUBSCRIPTION_REQUEST_STATUS_PENDING).await;
        for other in &others {
            let kept = read_back(&dz, &catalog.domain, other).await;
            assert_eq!(
                member(&kept, "requestReason"),
                REASON,
                "case {label:?}: the delete left ask {other} alone, got {kept:?}"
            );
            assert!(
                still_listed.contains(other),
                "case {label:?}: the listing still reports ask {other}, got {still_listed:?}"
            );
        }
    }
}

#[tokio::test]
async fn an_ask_the_access_is_granted_under_conflicts_with_its_status() {
    // The rows span the class: HOW the ask came to grant the access — a reviewer's accept, or
    // the ask resolving itself because the asker already owns what it asked for.
    //
    // (label, the decision taken on the wire, whether the caller owns the producing project)
    let rows: Vec<(&str, Option<&str>, bool)> = vec![
        ("an ask an accept granted", Some("accept"), false),
        ("an ask that granted itself when it was made", None, true),
    ];

    for (index, (label, decision, owned_by_the_caller)) in rows.into_iter().enumerate() {
        let (dz, engine) = Emulator::with_engine();
        let catalog = catalog(
            &dz,
            &engine,
            &format!("granted-{index}"),
            owned_by_the_caller,
        )
        .await;
        let id = ask(&dz, &catalog).await;
        if let Some(decision) = decision {
            decide(&dz, &catalog.domain, &id, decision).await;
        }
        let granted = read_back(&dz, &catalog.domain, &id).await;
        assert_eq!(
            member(&granted, "status"),
            SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
            "case {label:?}: the fixture's ask must grant the access, got {granted:?}"
        );

        let refused = withdraw(&dz, &catalog.domain, &id).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (409, "ConflictException"),
            "case {label:?}: expected a 409 ConflictException, got {} {:?}",
            refused.status,
            refused.body
        );
        // Fixed text around ONE variable part, the status the stored ask carries, naming the
        // modelled shape the delete addresses.
        let expected_message = format!(
            "Unable to delete SubscriptionRequest with status {SUBSCRIPTION_REQUEST_STATUS_ACCEPTED}."
        );
        assert_eq!(
            member(&refused.body, "message"),
            expected_message,
            "case {label:?}: the refusal names the status the stored ask carries, got {:?}",
            refused.body
        );
        assert_eq!(
            cannot_delete_subscription_request_message(SUBSCRIPTION_REQUEST_STATUS_ACCEPTED),
            expected_message,
            "case {label:?}: and the service states that one sentence in one place"
        );

        // The refusal removed nothing and wrote nothing: the ask reads back exactly as the
        // decision left it, and the listing still reports it.
        let read = read_back(&dz, &catalog.domain, &id).await;
        assert_eq!(
            read.get("status"),
            granted.get("status"),
            "case {label:?}: the refused delete left the status alone, got {read:?}"
        );
        assert_eq!(
            member(&read, "requestReason"),
            REASON,
            "case {label:?}: the refused delete left the reason alone, got {read:?}"
        );
        assert_eq!(
            read.get("updatedAt"),
            granted.get("updatedAt"),
            "case {label:?}: the refused delete did not move updatedAt, got {read:?}"
        );
        assert!(
            listed(&dz, &catalog.domain, SUBSCRIPTION_REQUEST_STATUS_ACCEPTED)
                .await
                .contains(&id),
            "case {label:?}: the listing still reports the ask, got {read:?}"
        );
    }
}

#[tokio::test]
async fn a_delete_addressing_nothing_this_domain_holds_is_refused() {
    let (dz, engine) = Emulator::with_engine();
    let here = catalog(&dz, &engine, "withdrawal-refusals", false).await;
    let open = ask(&dz, &here).await;
    // A second domain, so a case can address an ask through a domain that does not hold it:
    // a request is nested under the domain it was made in, so the identifier of one made
    // elsewhere names nothing here.
    let elsewhere = catalog(&dz, &engine, "withdrawal-elsewhere", false).await;
    let made_elsewhere = ask(&dz, &elsewhere).await;

    // (label, domain, request id, expected status, expected error code)
    let rows: Vec<(&str, String, String, u16, &str)> = vec![
        (
            // A permission is held ON a domain, so the caller holds none on an identifier
            // the store serves no domain for: authorization decides the call before any
            // lookup.
            "a domain nothing created",
            "dzd_doesnotexist".to_string(),
            open.clone(),
            403,
            "AccessDeniedException",
        ),
        (
            "a request id nothing recorded",
            here.domain.clone(),
            "nosuchrequest".to_string(),
            404,
            "ResourceNotFoundException",
        ),
        (
            "an ask made in another domain",
            here.domain.clone(),
            made_elsewhere.clone(),
            404,
            "ResourceNotFoundException",
        ),
    ];

    for (label, domain, id, status, code) in rows {
        let refused = withdraw(&dz, &domain, &id).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (status, code),
            "case {label:?}: got {} {:?}",
            refused.status,
            refused.body
        );
    }

    // Every refusal removed nothing: the ask made here and the one made elsewhere both still
    // read back, and the one made here still takes a delete.
    let read = read_back(&dz, &here.domain, &open).await;
    assert_eq!(
        member(&read, "requestReason"),
        REASON,
        "the refusals left the ask as it was made, got {read:?}"
    );
    let kept = read_back(&dz, &elsewhere.domain, &made_elsewhere).await;
    assert_eq!(
        member(&kept, "requestReason"),
        REASON,
        "the refusal left the ask made in the other domain alone, got {kept:?}"
    );
    let removed = withdraw(&dz, &here.domain, &open).await;
    assert_eq!(
        removed.status, 204,
        "a delete after the refusals: got {} {:?}",
        removed.status, removed.body
    );
}
