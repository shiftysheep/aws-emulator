// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for REVISING a DataZone subscription request: what
//! `UpdateSubscriptionRequest` writes on an ask that is still open, and what it refuses on
//! one a decision has already settled.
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
//! 1. A revision of an ask that is still awaiting a decision REPLACES the reason it was made
//!    for with the one the call carries — whatever that reason's size or form, and each
//!    further revision replacing the one before it — records the caller as `updatedBy` and
//!    the instant as `updatedAt`, and leaves every other member of the ask (its id, who made
//!    it, when, the principals and listings it names, and the status it carries) exactly as
//!    it was. `GetSubscriptionRequestDetails` reads back exactly that.
//! 2. An ask a decision has already settled takes NO revision: whichever decision settled it,
//!    and however it was settled, the call conflicts with the status the stored request
//!    carries, so it is refused 409 `ConflictException` and the stored record — its reason,
//!    its status and the instant it was last updated — is left where the decision left it.
//!    The refusal's only variable part is that stored status: whatever reason the call
//!    carries, and however big it is, nothing the caller sent appears in the sentence.
//! 3. A revision addressing a domain this store serves none for is denied, and one addressing
//!    a request the domain does not hold is a miss; neither writes anything.

use crate::harness::{attribute_project_to, Emulator, DESIGNATION_PROJECT_CONTRIBUTOR};
// The listing fixture every subscription suite shares, and the reader they all round-trip
// through, so nothing here carries a second copy of either.
use crate::subscription_request_decisions::{publish_asset_listing, read_back};
use serde_json::{json, Value};
// The message and the enum members as the service states them, so a drift between these and
// what goes on the wire fails here.
use service_com_amazonaws_datazone_datazone::state::{
    cannot_update_message, SUBSCRIPTION_REQUEST_STATUS_ACCEPTED, SUBSCRIPTION_REQUEST_STATUS_PENDING,
    SUBSCRIPTION_REQUEST_STATUS_REJECTED,
};
use std::sync::Arc;

/// The DataZone user every call here is attributed to, read from the service's own constant
/// so a drift between it and the value on the wire fails here.
const CALLER: &str = service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID;

/// A `UserProfileId`-shaped id of some OTHER DataZone user (hex groups 8-4-4-4-12,
/// smithy_query shape="UserProfileId"): who a producing project the caller does not own
/// belongs to, so an ask made against its listing awaits a decision.
const ANOTHER_OWNER: &str = "d4e5f6a7-2b3c-4d5e-8f90-1a2b3c4d5e6f";

/// The longest reason the model admits: `RequestReason` is `@length` 1..4096 (smithy_query
/// operation="UpdateSubscriptionRequest").
const LONGEST_REASON: usize = 4096;

/// The reason the fixture's ask is made for, which every revision below replaces.
const ORIGINAL_REASON: &str = "the quarterly report needs this data";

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
    let (_, listing) = publish_asset_listing(dz, &domain, &producer, "Revisable").await;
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

/// Ask for access to `catalog`'s listing for its consumer project, and answer the created
/// request.
async fn ask(dz: &Emulator, catalog: &Catalog) -> Value {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{}/subscription-requests", catalog.domain),
            Some(json!({
                "subscribedPrincipals": [{ "project": { "identifier": catalog.consumer } }],
                "subscribedListings": [{ "identifier": catalog.listing }],
                "requestReason": ORIGINAL_REASON,
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "asking for access: expected 201, got {} {:?}",
        created.status, created.body
    );
    created.body
}

/// Revise the ask `id` of `domain` with `reason`.
async fn revise(
    dz: &Emulator,
    domain: &str,
    id: &str,
    reason: &str,
) -> crate::harness::Answer {
    dz.call(
        "PATCH",
        &format!("/v2/domains/{domain}/subscription-requests/{id}"),
        Some(json!({ "requestReason": reason })),
    )
    .await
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
async fn a_revision_of_an_open_ask_replaces_its_reason() {
    // The rows differ along what the rule generalises over: the SIZE of the reason (each
    // published bound of the modelled length, and an ordinary one between them), its FORM
    // (ASCII prose, punctuation and non-ASCII text), and the NUMBER of revisions, because a
    // revision replaces the reason stored rather than the one the ask was created with.
    let rows: Vec<(&str, Vec<String>)> = vec![
        (
            "the shortest reason the model admits",
            vec!["x".to_string()],
        ),
        (
            "an ordinary sentence",
            vec!["the monthly forecast needs this data instead".to_string()],
        ),
        (
            "a reason carrying punctuation and non-ASCII text",
            vec!["raison d'être: l'équipe « analytics », 2026".to_string()],
        ),
        (
            "the longest reason the model admits",
            vec!["r".repeat(LONGEST_REASON)],
        ),
        (
            "a reason one past the shortest, revised twice",
            vec!["ab".to_string(), "the second revision wins".to_string()],
        ),
    ];

    for (index, (label, revisions)) in rows.into_iter().enumerate() {
        let (dz, engine) = Emulator::with_engine();
        let catalog = catalog(&dz, &engine, &format!("revision-{index}"), false).await;
        let created = ask(&dz, &catalog).await;
        let id = member(&created, "id");
        assert_eq!(
            member(&created, "status"),
            SUBSCRIPTION_REQUEST_STATUS_PENDING,
            "case {label:?}: the fixture's ask must await a decision, got {created:?}"
        );

        for reason in &revisions {
            let revised = revise(&dz, &catalog.domain, &id, reason).await;
            assert_eq!(
                revised.status, 200,
                "case {label:?}: expected 200, got {} {:?}",
                revised.status, revised.body
            );
            assert_eq!(
                member(&revised.body, "requestReason"),
                *reason,
                "case {label:?}: the revision replaces the stored reason, got {:?}",
                member(&revised.body, "requestReason")
            );
            assert_eq!(
                member(&revised.body, "updatedBy"),
                CALLER,
                "case {label:?}: the caller that revised the ask is its updater, got {:?}",
                revised.body
            );
            assert_eq!(
                member(&revised.body, "status"),
                SUBSCRIPTION_REQUEST_STATUS_PENDING,
                "case {label:?}: a revision takes no decision, got {:?}",
                revised.body
            );
            assert_eq!(
                member(&revised.body, "id"),
                id,
                "case {label:?}: the revision is reported on the ask it addressed, got {:?}",
                revised.body
            );
            assert_eq!(
                member(&revised.body, "createdBy"),
                CALLER,
                "case {label:?}: a revision does not change who made the ask, got {:?}",
                revised.body
            );
            assert_eq!(
                revised.body.get("createdAt"),
                created.get("createdAt"),
                "case {label:?}: a revision does not move createdAt, got {:?}",
                revised.body
            );
            assert_eq!(
                revised.body.get("subscribedPrincipals"),
                created.get("subscribedPrincipals"),
                "case {label:?}: a revision does not change who the ask is for, got {:?}",
                revised.body
            );
            assert_eq!(
                revised.body.get("subscribedListings"),
                created.get("subscribedListings"),
                "case {label:?}: a revision does not change what the ask is against, got {:?}",
                revised.body
            );
            assert_eq!(
                revised.body.get("reviewerId"),
                None,
                "case {label:?}: a revision is not a decision, got {:?}",
                revised.body
            );
            assert_eq!(
                revised.body.get("decisionComment"),
                None,
                "case {label:?}: a revision carries no decision comment, got {:?}",
                revised.body
            );
            // The instant the revision was recorded is at or after the instant the ask was
            // made: both are RFC 3339 timestamps, which order as text.
            let (made, revised_at) = (
                member(&created, "createdAt"),
                member(&revised.body, "updatedAt"),
            );
            assert!(
                revised_at >= made,
                "case {label:?}: expected updatedAt at or after createdAt {made:?}, got {revised_at:?}"
            );
        }

        // The round trip: the reader that wrote none of it reports the revised ask.
        let reason = revisions.last().expect("each case revises at least once");
        let read = read_back(&dz, &catalog.domain, &id).await;
        assert_eq!(
            member(&read, "requestReason"),
            *reason,
            "case {label:?}: the reader reports the revised reason, got {:?}",
            member(&read, "requestReason")
        );
        assert_eq!(
            member(&read, "updatedBy"),
            CALLER,
            "case {label:?}: the reader reports the stored updater, got {read:?}"
        );
        assert_eq!(
            member(&read, "status"),
            SUBSCRIPTION_REQUEST_STATUS_PENDING,
            "case {label:?}: the reader reports an ask still awaiting a decision, got {read:?}"
        );
    }
}

#[tokio::test]
async fn a_revision_of_a_settled_ask_conflicts_with_the_status_it_carries() {
    // The rows span the class: which decision settled the ask, and whether a reviewer took
    // it at all — an ask for access the asker already owns is resolved when it is made, by
    // nobody.
    let rows: Vec<(&str, Option<&str>, bool, &str)> = vec![
        (
            "an ask an accept settled",
            Some("accept"),
            false,
            SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
        ),
        (
            "an ask a reject settled",
            Some("reject"),
            false,
            SUBSCRIPTION_REQUEST_STATUS_REJECTED,
        ),
        (
            "an ask that resolved itself when it was made",
            None,
            true,
            SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
        ),
    ];

    for (index, (label, decision, owned_by_the_caller, settled_status)) in
        rows.into_iter().enumerate()
    {
        let (dz, engine) = Emulator::with_engine();
        let catalog = catalog(
            &dz,
            &engine,
            &format!("settled-{index}"),
            owned_by_the_caller,
        )
        .await;
        let id = member(&ask(&dz, &catalog).await, "id");
        if let Some(decision) = decision {
            let decided = dz
                .call(
                    "PUT",
                    &format!(
                        "/v2/domains/{}/subscription-requests/{id}/{decision}",
                        catalog.domain
                    ),
                    None,
                )
                .await;
            assert_eq!(
                decided.status, 200,
                "case {label:?}: settling the ask: expected 200, got {} {:?}",
                decided.status, decided.body
            );
        }
        let settled = read_back(&dz, &catalog.domain, &id).await;
        assert_eq!(
            member(&settled, "status"),
            settled_status,
            "case {label:?}: the fixture's ask must be settled, got {settled:?}"
        );

        let refused = revise(&dz, &catalog.domain, &id, "a revision of a settled ask").await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (409, "ConflictException"),
            "case {label:?}: expected a 409 ConflictException, got {} {:?}",
            refused.status,
            refused.body
        );
        // The sentence AWS words this conflict with: fixed text around ONE variable part, the
        // status the stored ask carries, naming the modelled shape the revision addresses.
        let expected_message =
            format!("Unable to update SubscriptionRequest with status {settled_status}.");
        assert_eq!(
            member(&refused.body, "message"),
            expected_message,
            "case {label:?}: the refusal names the status the stored ask carries, got {:?}",
            refused.body
        );
        assert_eq!(
            cannot_update_message(settled_status),
            expected_message,
            "case {label:?}: and the service states that one sentence in one place"
        );

        // The refusal wrote nothing: the ask reads back exactly as the decision left it.
        let read = read_back(&dz, &catalog.domain, &id).await;
        assert_eq!(
            member(&read, "requestReason"),
            ORIGINAL_REASON,
            "case {label:?}: the refused revision left the reason alone, got {read:?}"
        );
        assert_eq!(
            read.get("status"),
            settled.get("status"),
            "case {label:?}: the refused revision left the status alone, got {read:?}"
        );
        assert_eq!(
            read.get("updatedAt"),
            settled.get("updatedAt"),
            "case {label:?}: the refused revision did not move updatedAt, got {read:?}"
        );
        assert_eq!(
            read.get("updatedBy"),
            settled.get("updatedBy"),
            "case {label:?}: the refused revision did not record an updater, got {read:?}"
        );
    }
}

#[tokio::test]
async fn the_conflict_of_a_settled_ask_names_only_the_status_the_store_holds() {
    // The refusal's ONE variable part is the status the stored ask carries, so the sentence
    // reads the same whatever the revision asks for. The rows differ along what the CALL
    // carries: the size of the reason (each published bound of `RequestReason`'s @length
    // 1..4096, smithy_query operation="UpdateSubscriptionRequest"), its form, and a reason
    // that itself spells `SubscriptionRequestStatus` members (smithy_query
    // shape="SubscriptionRequestStatus": PENDING | ACCEPTED | REJECTED) — so a message built
    // from the request, or echoing any of it, fails here.
    let reasons: Vec<(&str, String)> = vec![
        ("the shortest reason the model admits", "x".to_string()),
        (
            "an ordinary sentence",
            "please reconsider this ask".to_string(),
        ),
        (
            "a reason that spells other status members",
            format!(
                "make the ask {SUBSCRIPTION_REQUEST_STATUS_PENDING} again, then {SUBSCRIPTION_REQUEST_STATUS_ACCEPTED}"
            ),
        ),
        (
            "a reason carrying punctuation and non-ASCII text",
            "raison d'être : « reconsidérez »".to_string(),
        ),
        (
            "the longest reason the model admits",
            "r".repeat(LONGEST_REASON),
        ),
    ];

    let (dz, engine) = Emulator::with_engine();
    let catalog = catalog(&dz, &engine, "conflict-wording", false).await;
    let id = member(&ask(&dz, &catalog).await, "id");
    let rejected = dz
        .call(
            "PUT",
            &format!(
                "/v2/domains/{}/subscription-requests/{id}/reject",
                catalog.domain
            ),
            None,
        )
        .await;
    assert_eq!(
        rejected.status, 200,
        "settling the ask: expected 200, got {} {:?}",
        rejected.status, rejected.body
    );
    assert_eq!(
        member(&rejected.body, "status"),
        SUBSCRIPTION_REQUEST_STATUS_REJECTED,
        "the fixture's ask must be settled by the decision, got {:?}",
        rejected.body
    );

    // The sentence every row must read, built from the stored status and nothing else.
    let expected_message = cannot_update_message(SUBSCRIPTION_REQUEST_STATUS_REJECTED);
    for (label, reason) in reasons {
        let refused = revise(&dz, &catalog.domain, &id, &reason).await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (409, "ConflictException"),
            "case {label:?}: expected a 409 ConflictException, got {} {:?}",
            refused.status,
            refused.body
        );
        assert_eq!(
            member(&refused.body, "message"),
            expected_message,
            "case {label:?}: the refusal names only the stored status, got {:?}",
            refused.body
        );
    }

    // None of the refused revisions touched the ask: it still carries the reason it was made
    // for and the status the decision left it in.
    let read = read_back(&dz, &catalog.domain, &id).await;
    assert_eq!(
        member(&read, "requestReason"),
        ORIGINAL_REASON,
        "the refused revisions left the reason alone, got {read:?}"
    );
    assert_eq!(
        member(&read, "status"),
        SUBSCRIPTION_REQUEST_STATUS_REJECTED,
        "the refused revisions left the status alone, got {read:?}"
    );
}

#[tokio::test]
async fn a_revision_addressing_nothing_this_store_holds_is_refused() {
    let (dz, engine) = Emulator::with_engine();
    let catalog = catalog(&dz, &engine, "revision-refusals", false).await;
    let open = member(&ask(&dz, &catalog).await, "id");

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
            catalog.domain.clone(),
            "nosuchrequest".to_string(),
            404,
            "ResourceNotFoundException",
        ),
    ];

    for (label, domain, id, status, code) in rows {
        let refused = revise(&dz, &domain, &id, "a revision of nothing").await;
        assert_eq!(
            (refused.status, refused.error_code.as_str()),
            (status, code),
            "case {label:?}: got {} {:?}",
            refused.status,
            refused.body
        );
    }

    // Every refusal left the ask alone: it still carries the reason it was made for, and
    // still takes a revision.
    let read = read_back(&dz, &catalog.domain, &open).await;
    assert_eq!(
        member(&read, "requestReason"),
        ORIGINAL_REASON,
        "the refusals left the ask as it was made, got {read:?}"
    );
    assert_eq!(
        read.get("updatedBy"),
        None,
        "no refused call recorded an updater, got {read:?}"
    );
    let revised = revise(&dz, &catalog.domain, &open, "a revision after the refusals").await;
    assert_eq!(
        revised.status, 200,
        "a revision after the refusals: got {} {:?}",
        revised.status, revised.body
    );
    assert_eq!(
        member(&revised.body, "requestReason"),
        "a revision after the refusals",
        "the revision after the refusals replaced the reason, got {:?}",
        revised.body
    );
}
