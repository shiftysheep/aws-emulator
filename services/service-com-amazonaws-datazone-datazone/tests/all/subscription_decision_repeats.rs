// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for a DataZone subscription-request decision asked for AGAIN.
//!
//! The rule under test: a decision on a subscription request is TAKEN once, so a request
//! that no longer awaits one takes no further decision — and both decision operations REFUSE
//! such a call with the `ValidationException` they model, each in the service's own wording:
//! `AcceptSubscriptionRequest` answers the one fixed sentence it refuses a decided ask with,
//! and `RejectSubscriptionRequest` names the status the record carries now. How the request
//! reached its status, and whatever became of the access an acceptance materialised, do not
//! enter into it. Neither refusal writes anything: no further reviewer, no comment, no later
//! `updatedAt` and no further access.
//!
//! The rows differ along what the rule generalises over: which decision the request carries,
//! HOW it reached that status (a decision call took it, or the ask itself resolved it because
//! the asker owns the producing project), what became of the access afterwards (nothing, a
//! producer's revoke, a subscriber's cancel), and whether the first call and the repeat carry
//! a `decisionComment` — including a repeat whose comment differs from the one the record
//! holds, which the repeat must not record.
//!
//! Every assertion is made on the HTTP answer only — a handler that answered from a
//! hardcoded value instead of from the store fails here. One FIXTURE seam reaches into the
//! store, the DataZone user a producing project belongs to
//! ([`crate::harness::attribute_project_to`]): a project is attributed to the user that
//! created it and this emulator authenticates every caller as one user, so no wire call
//! records a project somebody else owns. Nothing is ASSERTED from a store. The stored record
//! is read back through the reader every subscription suite shares
//! ([`crate::subscription_request_decisions::read_back`]), and the access it granted through
//! theirs ([`crate::subscription_request_served_answers::accesses_of`]).

use crate::harness::{attribute_project_to, Emulator, DESIGNATION_PROJECT_CONTRIBUTOR};
// The listing fixture and the two readers the subscription suites share, so nothing here
// carries a second copy of any of them: the stored record as
// `GetSubscriptionRequestDetails` reports it, and the accesses `ListSubscriptions` reports
// for one request.
use crate::subscription_request_decisions::{publish_asset_listing, read_back as record};
use crate::subscription_request_served_answers::accesses_of as accesses;
use serde_json::{json, Value};
// The messages and enum members as the service states them, so a drift between these and what
// goes on the wire fails here.
use service_com_amazonaws_datazone_datazone::state::{
    cannot_reject_message, SUBSCRIPTION_ALREADY_DECIDED_MESSAGE,
    SUBSCRIPTION_REQUEST_STATUS_ACCEPTED, SUBSCRIPTION_REQUEST_STATUS_REJECTED,
};

/// A `UserProfileId`-shaped id (hex groups 8-4-4-4-12, smithy_query shape="UserProfileId") of
/// some OTHER DataZone user: who a producing project the caller does not own belongs to, so
/// an ask against its listing awaits a decision.
const ANOTHER_OWNER: &str = "c21d4b73-9e8f-4a05-b6c7-1d2e3f4a5b6c";

/// The DataZone user every call here is made as, read from the service's own constant.
const CALLER: &str = service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID;

/// One row: a request driven to the status it carries, what became of the access it granted,
/// then both decisions asked for on it — the one it already carries and the opposite one.
struct Repeat {
    label: &'static str,
    /// Whether the ask is made against the listing of a project the CALLER owns, which is
    /// what resolves the ask when it is made (so no decision call takes it).
    resolved_by_the_ask: bool,
    /// `accept` or `reject`: the decision the request carries.
    decision: &'static str,
    /// The comment the first decision call carried, when a call took the decision at all.
    first_comment: Option<&'static str>,
    /// The comment the later calls carry, which the record must not gain.
    repeat_comment: Option<&'static str>,
    /// The `SubscriptionRequestStatus` the record carries throughout.
    status: &'static str,
    /// How the access the acceptance materialised was given up before the decisions are asked
    /// for again: `revoke` (the producer takes it away), `cancel` (the subscriber withdraws
    /// it), or nothing at all, which leaves the access standing.
    gave_the_access_up: Option<&'static str>,
    /// How many accesses the request still HOLDS when the decisions are asked for again, as
    /// the listing of its accesses reports them: an accepted ask granted one, which a revoke
    /// or a cancel takes away again; a rejected ask granted none. The refusal does not turn
    /// on it, and nothing further may be granted by the refused call.
    held_accesses: usize,
}

/// A `decisionComment` body, or no body at all when the call carries no comment.
fn comment_body(comment: Option<&str>) -> Option<Value> {
    comment.map(|comment| json!({ "decisionComment": comment }))
}

/// Give the access `access` of `domain` up the way `how` names — `revoke` by the producer, or
/// `cancel` by the subscriber — through the wire call that does it.
async fn give_the_access_up(dz: &Emulator, domain: &str, access: &str, how: &str) {
    let answered = dz
        .call(
            "PUT",
            &format!("/v2/domains/{domain}/subscriptions/{access}/{how}"),
            None,
        )
        .await;
    assert_eq!(
        answered.status, 200,
        "the fixture's {how} of access {access}: expected 200, got {} {:?}",
        answered.status, answered.body
    );
}

#[tokio::test]
async fn a_decided_request_takes_no_further_decision_however_it_was_decided() {
    let rows = [
        Repeat {
            label: "an accept a decision call took, asked for again with another comment",
            resolved_by_the_ask: false,
            decision: "accept",
            first_comment: Some("the access is granted"),
            repeat_comment: Some("a second opinion"),
            status: SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
            gave_the_access_up: None,
            held_accesses: 1,
        },
        Repeat {
            label: "an accept taken with no comment, asked for again with none either",
            resolved_by_the_ask: false,
            decision: "accept",
            first_comment: None,
            repeat_comment: None,
            status: SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
            gave_the_access_up: None,
            held_accesses: 1,
        },
        Repeat {
            label: "the accept the ask itself resolved, asked for with a comment",
            resolved_by_the_ask: true,
            decision: "accept",
            first_comment: None,
            repeat_comment: Some("the owner asks again"),
            status: SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
            gave_the_access_up: None,
            held_accesses: 1,
        },
        Repeat {
            label: "the accept the ask itself resolved, asked for with no comment at all",
            resolved_by_the_ask: true,
            decision: "accept",
            first_comment: None,
            repeat_comment: None,
            status: SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
            gave_the_access_up: None,
            held_accesses: 1,
        },
        Repeat {
            label: "an accept whose access the PRODUCER revoked",
            resolved_by_the_ask: false,
            decision: "accept",
            first_comment: Some("the access is granted"),
            repeat_comment: Some("grant it again"),
            status: SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
            gave_the_access_up: Some("revoke"),
            held_accesses: 0,
        },
        Repeat {
            label: "the ask's own accept, whose access the SUBSCRIBER withdrew",
            resolved_by_the_ask: true,
            decision: "accept",
            first_comment: None,
            repeat_comment: None,
            status: SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
            gave_the_access_up: Some("cancel"),
            held_accesses: 0,
        },
        Repeat {
            label: "a reject a decision call took, asked for again with no comment",
            resolved_by_the_ask: false,
            decision: "reject",
            first_comment: Some("the access is refused"),
            repeat_comment: None,
            status: SUBSCRIPTION_REQUEST_STATUS_REJECTED,
            gave_the_access_up: None,
            held_accesses: 0,
        },
    ];

    // One emulator and one settled domain for every row: each row publishes its own asset
    // type, asset and listing, and makes its own ask, so no row is answered out of what
    // another left behind.
    let (dz, engine) = Emulator::with_engine();
    let domain = dz.available_domain("decision-repeats").await;
    let consumer = dz.project(&domain, "consumer").await;
    // Two producing projects: one the caller does NOT own, whose listings are asked for with
    // an ask that awaits a decision, and one it does, whose listings the ask itself resolves.
    let other_producer = dz.project(&domain, "producer of another owner").await;
    let own_producer = dz.project(&domain, "producer of the caller").await;

    for (index, row) in rows.iter().enumerate() {
        let producer = if row.resolved_by_the_ask {
            &own_producer
        } else {
            &other_producer
        };
        let (_asset, listing) =
            publish_asset_listing(&dz, &domain, producer, &format!("RepeatType{index}")).await;
        // The ask awaits a decision only while the asker does not own the producing project,
        // so that project is handed over after its listing is published and before any ask is
        // made against it.
        if !row.resolved_by_the_ask {
            attribute_project_to(&engine, &domain, producer, ANOTHER_OWNER);
            // The caller still holds a non-owner MEMBERSHIP in it, which is who a decision
            // over what that project publishes is taken by.
            dz.add_member(&domain, producer, CALLER, DESIGNATION_PROJECT_CONTRIBUTOR)
                .await;
        }

        let created = dz
            .call(
                "POST",
                &format!("/v2/domains/{domain}/subscription-requests"),
                Some(json!({
                    "subscribedPrincipals": [{ "project": { "identifier": consumer } }],
                    "subscribedListings": [{ "identifier": listing }],
                    "requestReason": row.label,
                })),
            )
            .await;
        assert_eq!(
            created.status, 201,
            "case {:?}: the fixture's ask: expected 201, got {} {:?}",
            row.label, created.status, created.body
        );
        let id = created.s("id");

        // The decision the request carries: taken by a decision call, or by the create
        // itself for an ask the asker's own ownership resolved.
        let taken = if row.resolved_by_the_ask {
            created.body.clone()
        } else {
            let decided = dz
                .call(
                    "PUT",
                    &format!(
                        "/v2/domains/{domain}/subscription-requests/{id}/{}",
                        row.decision
                    ),
                    comment_body(row.first_comment),
                )
                .await;
            assert_eq!(
                decided.status, 200,
                "case {:?}: the first {}: expected 200, got {} {:?}",
                row.label, row.decision, decided.status, decided.body
            );
            decided.body
        };
        assert_eq!(
            taken.get("status").and_then(Value::as_str),
            Some(row.status),
            "case {:?}: the fixture's request must carry {}, got {taken:?}",
            row.label,
            row.status
        );

        // What became of the access, before either decision is asked for again.
        if let Some(how) = row.gave_the_access_up {
            let held = accesses(&dz, &domain, &id).await;
            let access = held
                .first()
                .and_then(|access| access.get("id"))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            give_the_access_up(&dz, &domain, &access, how).await;
        }
        let stored = record(&dz, &domain, &id).await;
        let granted = accesses(&dz, &domain, &id).await;
        assert_eq!(
            granted.len(),
            row.held_accesses,
            "case {:?}: the accesses the request still holds, got {granted:?}",
            row.label
        );
        // Whether the access still stands, which the refusal does not turn on.
        let still_held = row.held_accesses > 0;

        // Both decisions asked for on the resolved request — the one it already carries and
        // the opposite one. Neither has a decision left to take, so each is refused in its
        // own wording. None of them writes anything, whatever comment it carries.
        for asked_for in ["accept", "reject"] {
            let answered = dz
                .call(
                    "PUT",
                    &format!("/v2/domains/{domain}/subscription-requests/{id}/{asked_for}"),
                    comment_body(row.repeat_comment),
                )
                .await;
            let expected = if asked_for == "accept" {
                SUBSCRIPTION_ALREADY_DECIDED_MESSAGE.to_string()
            } else {
                cannot_reject_message(row.status)
            };
            assert_eq!(
                (
                    answered.status,
                    answered.error_code.as_str(),
                    answered.body.get("message").and_then(Value::as_str)
                ),
                (400, "ValidationException", Some(expected.as_str())),
                "case {:?}: the {asked_for} on a request carrying {} whose access is \
                 {}: expected 400 ValidationException {expected:?}, got {} {:?}",
                row.label,
                row.status,
                if still_held { "held" } else { "gone" },
                answered.status,
                answered.body
            );
            assert_eq!(
                record(&dz, &domain, &id).await,
                stored,
                "case {:?}: the refused {asked_for} wrote nothing",
                row.label
            );
            assert_eq!(
                accesses(&dz, &domain, &id).await,
                granted,
                "case {:?}: the refused {asked_for} granted nothing further",
                row.label
            );
        }
    }
}
