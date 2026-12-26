// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for the ACCESS a resolved subscription request holds, and for what
//! that access stops a project delete from doing.
//!
//! Three rules, each asserted over a TABLE of inputs rather than one request:
//!
//! 1. A subscription request recorded `ACCEPTED` materialises exactly ONE `APPROVED`
//!    subscription for the principal and the listing revision the ask recorded — whichever
//!    path resolved it: a reviewer's `AcceptSubscriptionRequest` decision, or the ask
//!    resolving itself when the asker already owns the project that published the listing.
//!    That access is what `ListSubscriptions` reports for the request and `GetSubscription`
//!    reads back.
//! 2. A project a subscription still names cannot be deleted: `DeleteProject` answers
//!    400 `ValidationException` with the recorded fixed text while a subscription record
//!    names the project as its subscribed principal or published the listing it is on —
//!    whatever status that record carries, so a producer's revocation does not clear it —
//!    and 204 for a project no record names, for one whose records the SUBSCRIBER has
//!    withdrawn, or when the caller asks to skip the deletion check, which takes the
//!    records it counted with the project.
//! 3. A subscription the subscriber withdrew leaves the domain once the removal that
//!    withdrawal owes falls due, while one the producer revoked stays recorded.
//!
//! The rows differ along what the rules generalise over: which path resolved the request,
//! which arm of the principal union the access is held by, which side of the subscription
//! the deleted project is on, and which way the access was given up. The statuses are the
//! modelled enums (`SubscriptionRequestStatus` PENDING | ACCEPTED | REJECTED and
//! `SubscriptionStatus` APPROVED | CANCELLED | REVOKED — smithy_query
//! operation="CreateSubscriptionRequest,ListSubscriptions,CancelSubscription").
//!
//! Every assertion is made on the HTTP answer. One FIXTURE seam reaches into the store: the
//! DataZone user a producing project belongs to, because a project is attributed to the user
//! that created it and no wire call records one another user owns
//! ([`crate::harness::attribute_project_to`]). Nothing is ASSERTED from a store.

use crate::harness::{attribute_project_to, Answer, Emulator, DESIGNATION_PROJECT_CONTRIBUTOR};
// The listing fixture every subscription suite shares, so nothing here carries a second
// copy of it.
use crate::subscription_request_decisions::publish_asset_listing;
use serde_json::{json, Value};
use service_com_amazonaws_datazone_datazone::state::{
    PROJECT_SUBSCRIPTIONS_FOUND_MESSAGE, SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
    SUBSCRIPTION_REQUEST_STATUS_PENDING, SUBSCRIPTION_STATUS_APPROVED,
    SUBSCRIPTION_STATUS_CANCELLED, SUBSCRIPTION_STATUS_REVOKED,
};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// A `UserProfileId`-shaped id of some OTHER DataZone user (hex groups 8-4-4-4-12,
/// smithy_query shape="UserProfileId"): who a producing project belongs to when the ask has
/// to await a reviewer's decision.
const ANOTHER_USER: &str = "d4e5f6a7-8b9c-4d1e-8f2a-3b4c5d6e7f80";

/// An IAM principal an access can be held by: a role ARN of this account, which is what
/// `IamPrincipalArn`'s modelled pattern admits.
const CONSUMER_ROLE: &str = "arn:aws:iam::000000000000:role/datazone-consumer";

/// A domain holding a producing project with a published listing, a consuming project, and a
/// third project no subscription touches.
struct Catalog {
    domain: String,
    producer: String,
    consumer: String,
    bystander: String,
    listing: String,
}

/// Build the fixture: a settled domain, three projects and a listing publishing an asset of
/// the producer's own custom type.
///
/// `reviewed` hands the producing project to [`ANOTHER_USER`], so an ask made here awaits a
/// decision instead of resolving itself.
async fn catalog(
    dz: &Emulator,
    engine: &Arc<engine::InMemoryEngine>,
    name: &str,
    asset_type: &str,
    reviewed: bool,
) -> Catalog {
    let domain = dz.available_domain(name).await;
    let producer = dz.project(&domain, "producer").await;
    let consumer = dz.project(&domain, "consumer").await;
    let bystander = dz.project(&domain, "bystander").await;
    let (_, listing) = publish_asset_listing(dz, &domain, &producer, asset_type).await;
    if reviewed {
        attribute_project_to(engine, &domain, &producer, ANOTHER_USER);
        // The caller still holds a non-owner MEMBERSHIP in the producing project, which is
        // who a decision over what that project publishes is taken by.
        dz.add_member(
            &domain,
            &producer,
            service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID,
            DESIGNATION_PROJECT_CONTRIBUTOR,
        )
        .await;
    }
    Catalog {
        domain,
        producer,
        consumer,
        bystander,
        listing,
    }
}

/// A member of a response body as a string, or `"<absent>"` so a message says which member
/// was missing.
fn member(body: &Value, name: &str) -> String {
    body.get(name)
        .and_then(Value::as_str)
        .unwrap_or("<absent>")
        .to_string()
}

/// The `items` of a listing answer.
fn items(body: &Value) -> Vec<Value> {
    body.get("items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

/// Ask for access to `catalog`'s listing for `principal`, and answer the created request.
async fn ask(dz: &Emulator, catalog: &Catalog, principal: Value) -> Value {
    let created = dz
        .call(
            "POST",
            &format!("/v2/domains/{}/subscription-requests", catalog.domain),
            Some(json!({
                "subscribedPrincipals": [principal],
                "subscribedListings": [{ "identifier": catalog.listing }],
                "requestReason": "the consumer asks for the published asset",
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

/// `ListSubscriptions` filtered by the request `request`.
async fn subscriptions_of(dz: &Emulator, domain: &str, request: &str) -> Answer {
    let listed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/subscriptions?subscriptionRequestIdentifier={request}"),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the subscriptions of {request}: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
}

/// Ask for access, resolve the request, and answer `(request id, subscription id)`.
///
/// `reviewed` says which path resolves it: a reviewer's accept decision when the producing
/// project belongs to somebody else, or the ask itself otherwise.
async fn granted(
    dz: &Emulator,
    catalog: &Catalog,
    principal: Value,
    reviewed: bool,
) -> (String, String) {
    let created = ask(dz, catalog, principal).await;
    let request = member(&created, "id");
    let expected_create_status = if reviewed {
        SUBSCRIPTION_REQUEST_STATUS_PENDING
    } else {
        SUBSCRIPTION_REQUEST_STATUS_ACCEPTED
    };
    assert_eq!(
        member(&created, "status"),
        expected_create_status,
        "the created request expected {expected_create_status}, got {created:?}"
    );
    if reviewed {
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
            (decided.status, member(&decided.body, "status")),
            (200, SUBSCRIPTION_REQUEST_STATUS_ACCEPTED.to_string()),
            "the awaited decision expected 200 ACCEPTED, got {} {:?}",
            decided.status,
            decided.body
        );
    }
    let listed = subscriptions_of(dz, &catalog.domain, &request).await;
    let found = items(&listed.body);
    assert_eq!(
        found.len(),
        1,
        "the resolved request expected exactly one access, got {:?}",
        listed.body
    );
    (request, member(&found[0], "id"))
}

#[tokio::test]
async fn a_request_resolved_accepted_holds_exactly_one_approved_access() {
    // The rows differ along what the rule generalises over: which path resolved the request
    // (a reviewer's decision, or the ask itself), and which arm of the principal union the
    // access is held by.
    let rows: Vec<(&str, bool, bool)> = vec![
        ("the ask resolved itself, held by a project", false, false),
        ("a reviewer's decision, held by a project", true, false),
        ("the ask resolved itself, held by an IAM principal", false, true),
        ("a reviewer's decision, held by an IAM principal", true, true),
    ];

    for (index, (label, reviewed, iam)) in rows.into_iter().enumerate() {
        let (dz, engine) = Emulator::with_engine();
        let catalog = catalog(
            &dz,
            &engine,
            &format!("granted-access-{index}"),
            "GrantedType",
            reviewed,
        )
        .await;
        let principal = if iam {
            json!({ "iam": { "identifier": CONSUMER_ROLE } })
        } else {
            json!({ "project": { "identifier": catalog.consumer } })
        };
        let (request, subscription) = granted(&dz, &catalog, principal, reviewed).await;

        // The listing reports the access as GRANTED, for the request it came from.
        let listed = subscriptions_of(&dz, &catalog.domain, &request).await;
        let found = items(&listed.body);
        assert_eq!(
            (
                found.len(),
                member(&found[0], "status"),
                member(&found[0], "subscriptionRequestId"),
                member(&found[0], "domainId"),
            ),
            (
                1,
                SUBSCRIPTION_STATUS_APPROVED.to_string(),
                request.clone(),
                catalog.domain.clone(),
            ),
            "case {label:?}: expected one APPROVED access of request {request}, got {:?}",
            listed.body
        );
        // The access is on the listing the ask named, held by the principal it named.
        let held_by = found[0].get("subscribedPrincipal").cloned();
        let expected_principal = if iam {
            json!({ "iam": { "principalArn": CONSUMER_ROLE } })
        } else {
            json!({ "project": { "id": catalog.consumer, "name": "consumer" } })
        };
        assert_eq!(
            held_by,
            Some(expected_principal.clone()),
            "case {label:?}: expected the access held by {expected_principal:?}, got {:?}",
            found[0]
        );
        assert_eq!(
            found[0]
                .get("subscribedListing")
                .and_then(|listing| listing.get("id"))
                .and_then(Value::as_str),
            Some(catalog.listing.as_str()),
            "case {label:?}: expected the access on listing {}, got {:?}",
            catalog.listing,
            found[0]
        );

        // The reader that did not write it reports the same access.
        let read = dz
            .call(
                "GET",
                &format!(
                    "/v2/domains/{}/subscriptions/{subscription}",
                    catalog.domain
                ),
                None,
            )
            .await;
        assert_eq!(
            (
                read.status,
                read.s("id"),
                read.s("status"),
                read.s("subscriptionRequestId")
            ),
            (
                200,
                subscription.clone(),
                SUBSCRIPTION_STATUS_APPROVED.to_string(),
                request.clone()
            ),
            "case {label:?}: reading {subscription}: expected 200 APPROVED, got {} {:?}",
            read.status,
            read.body
        );

        // Exactly ONE access: a second listing of the whole domain reports no other.
        let all = dz
            .call(
                "GET",
                &format!("/v2/domains/{}/subscriptions", catalog.domain),
                None,
            )
            .await;
        assert_eq!(
            items(&all.body)
                .iter()
                .map(|item| member(item, "id"))
                .collect::<Vec<_>>(),
            vec![subscription.clone()],
            "case {label:?}: expected only {subscription} granted, got {:?}",
            all.body
        );
    }
}

/// Which side of a subscription the project a case deletes is on.
#[derive(Debug, Clone, Copy)]
enum Role {
    /// The project the access was granted TO.
    Principal,
    /// The project that published the listing the access is on.
    Publisher,
    /// A project the subscription does not name at all.
    Bystander,
}

/// How a case gives the access up before deleting the project, if at all.
#[derive(Debug, Clone, Copy)]
enum GiveUp {
    /// Nobody gave it up: the access still stands.
    None,
    /// The producer took it away.
    Revoke,
    /// The subscriber gave it up.
    Cancel,
}

#[tokio::test]
async fn a_project_a_subscription_names_is_refused_until_the_record_is_cleared() {
    // The rows differ along what the rule generalises over: which side of the subscription
    // the deleted project is on, how the access was given up (not at all, by the producer,
    // by the subscriber), and whether the delete asks to skip the deletion check.
    let rows: Vec<(&str, Role, GiveUp, bool, u16)> = vec![
        (
            "the project the access is held by, still granted",
            Role::Principal,
            GiveUp::None,
            false,
            400,
        ),
        (
            "the project that published what the access is on, still granted",
            Role::Publisher,
            GiveUp::None,
            false,
            400,
        ),
        (
            "a project the subscription does not name, still granted",
            Role::Bystander,
            GiveUp::None,
            false,
            204,
        ),
        // A revocation is the PRODUCER taking the access away: the subscription stays
        // recorded for both sides to read, so the record the check counts is still there.
        (
            "the project the access was held by, after the producer revoked it",
            Role::Principal,
            GiveUp::Revoke,
            false,
            400,
        ),
        (
            "the project that published it, after the producer revoked it",
            Role::Publisher,
            GiveUp::Revoke,
            false,
            400,
        ),
        // A cancellation is the SUBSCRIBER withdrawing its own subscription: the domain
        // already owes that record's removal, so nothing is held through either project.
        (
            "the project the access was held by, after the subscriber cancelled it",
            Role::Principal,
            GiveUp::Cancel,
            false,
            204,
        ),
        (
            "the project that published it, after the subscriber cancelled it",
            Role::Publisher,
            GiveUp::Cancel,
            false,
            204,
        ),
        // `skipDeletionCheck` is what a caller skips that check with — the member is the
        // model's own statement that there IS one (smithy_query operation="DeleteProject")
        // — and it deletes "all child entities within the project" (smithy_query
        // query="doc" shape="DeleteProjectInput" member="skipDeletionCheck"), so the
        // records it counted go with the project rather than being left behind.
        (
            "the project the access is held by, asking to skip the deletion check",
            Role::Principal,
            GiveUp::None,
            true,
            204,
        ),
        (
            "the project that published it, asking to skip the deletion check",
            Role::Publisher,
            GiveUp::None,
            true,
            204,
        ),
        (
            "the project the access was revoked from, asking to skip the deletion check",
            Role::Principal,
            GiveUp::Revoke,
            true,
            204,
        ),
    ];

    for (index, (label, role, give_up, skip_deletion_check, expected)) in
        rows.into_iter().enumerate()
    {
        let (dz, engine) = Emulator::with_engine();
        let catalog = catalog(
            &dz,
            &engine,
            &format!("delete-guard-{index}"),
            "GuardedType",
            false,
        )
        .await;
        let principal = json!({ "project": { "identifier": catalog.consumer } });
        let (_, subscription) = granted(&dz, &catalog, principal, false).await;

        let given_up = match give_up {
            GiveUp::None => None,
            GiveUp::Revoke => Some(("revoke", SUBSCRIPTION_STATUS_REVOKED)),
            GiveUp::Cancel => Some(("cancel", SUBSCRIPTION_STATUS_CANCELLED)),
        };
        if let Some((call, status)) = given_up {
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
                "case {label:?}: giving the access up with {call}: expected 200 {status}, got \
                 {} {:?}",
                answer.status,
                answer.body
            );
        }

        let project = match role {
            Role::Principal => &catalog.consumer,
            Role::Publisher => &catalog.producer,
            Role::Bystander => &catalog.bystander,
        };
        let query = if skip_deletion_check {
            "?skipDeletionCheck=true"
        } else {
            ""
        };
        let deleted = dz
            .call(
                "DELETE",
                &format!("/v2/domains/{}/projects/{project}{query}", catalog.domain),
                None,
            )
            .await;
        assert_eq!(
            deleted.status, expected,
            "case {label:?}: deleting project {project}: expected {expected}, got {} {:?}",
            deleted.status, deleted.body
        );
        if expected == 400 {
            assert_eq!(
                (
                    deleted.error_code.as_str(),
                    member(&deleted.body, "message").as_str()
                ),
                ("ValidationException", PROJECT_SUBSCRIPTIONS_FOUND_MESSAGE),
                "case {label:?}: expected a ValidationException naming the subscriptions \
                 found, got {} {:?}",
                deleted.status,
                deleted.body
            );
            // A refused delete wrote nothing: the project is still there to read.
            let read = dz
                .call(
                    "GET",
                    &format!("/v2/domains/{}/projects/{project}", catalog.domain),
                    None,
                )
                .await;
            assert_eq!(
                read.status, 200,
                "case {label:?}: the refused delete must leave project {project} stored, got \
                 {} {:?}",
                read.status, read.body
            );
        } else {
            // The delete that was served removed the project, so its own read is a miss.
            let read = dz
                .call(
                    "GET",
                    &format!("/v2/domains/{}/projects/{project}", catalog.domain),
                    None,
                )
                .await;
            assert_eq!(
                read.status, 404,
                "case {label:?}: project {project} expected gone, got {} {:?}",
                read.status, read.body
            );
            // What the delete took with it: a subscription the removed project is named on
            // is gone too, so nothing is left naming a project this domain no longer holds;
            // a subscription that never named it is untouched.
            let names_the_project = !matches!(role, Role::Bystander);
            let subscription_read = dz
                .call(
                    "GET",
                    &format!(
                        "/v2/domains/{}/subscriptions/{subscription}",
                        catalog.domain
                    ),
                    None,
                )
                .await;
            let expected_read = if names_the_project { 404 } else { 200 };
            assert_eq!(
                subscription_read.status, expected_read,
                "case {label:?}: reading subscription {subscription} after the delete: \
                 expected {expected_read}, got {} {:?}",
                subscription_read.status, subscription_read.body
            );
        }
    }
}

#[tokio::test]
async fn a_cancelled_access_is_reported_cancelled_and_a_repeat_reports_the_same_record() {
    let (dz, engine) = Emulator::with_engine();
    let catalog = catalog(&dz, &engine, "cancelled-access", "CancelledType", false).await;
    let principal = json!({ "project": { "identifier": catalog.consumer } });
    let (request, subscription) = granted(&dz, &catalog, principal, false).await;

    let cancel = format!(
        "/v2/domains/{}/subscriptions/{subscription}/cancel",
        catalog.domain
    );
    let cancelled = dz.call("PUT", &cancel, None).await;
    assert_eq!(
        (cancelled.status, cancelled.s("status"), cancelled.s("id")),
        (
            200,
            SUBSCRIPTION_STATUS_CANCELLED.to_string(),
            subscription.clone()
        ),
        "cancelling {subscription}: expected 200 CANCELLED, got {} {:?}",
        cancelled.status,
        cancelled.body
    );

    // Both readers report the cancellation from that call on, and the default listing —
    // which reports only APPROVED accesses — no longer reports it.
    let read = dz
        .call(
            "GET",
            &format!(
                "/v2/domains/{}/subscriptions/{subscription}",
                catalog.domain
            ),
            None,
        )
        .await;
    assert_eq!(
        (read.status, read.s("status")),
        (200, SUBSCRIPTION_STATUS_CANCELLED.to_string()),
        "reading {subscription}: expected 200 CANCELLED, got {} {:?}",
        read.status,
        read.body
    );
    let approved = subscriptions_of(&dz, &catalog.domain, &request).await;
    assert_eq!(
        items(&approved.body),
        Vec::<Value>::new(),
        "the default listing reports only granted accesses, got {:?}",
        approved.body
    );
    let listed = dz
        .call(
            "GET",
            &format!(
                "/v2/domains/{}/subscriptions?status={}",
                catalog.domain, SUBSCRIPTION_STATUS_CANCELLED
            ),
            None,
        )
        .await;
    assert_eq!(
        items(&listed.body)
            .iter()
            .map(|item| member(item, "id"))
            .collect::<Vec<_>>(),
        vec![subscription.clone()],
        "the CANCELLED listing reports exactly the access this flow gave up, got {:?}",
        listed.body
    );

    // A repeat asks for nothing that is not already so, so it reports the record the first
    // cancellation left — the same instant and the same caller.
    let repeated = dz.call("PUT", &cancel, None).await;
    assert_eq!(
        (repeated.status, repeated.body.clone()),
        (200, cancelled.body.clone()),
        "a repeated cancellation expected the stored record, got {} {:?}",
        repeated.status,
        repeated.body
    );

    // An access this domain does not hold is a miss, not a cancellation.
    let absent = dz
        .call(
            "PUT",
            &format!("/v2/domains/{}/subscriptions/absent/cancel", catalog.domain),
            None,
        )
        .await;
    assert_eq!(
        (absent.status, absent.error_code.as_str()),
        (404, "ResourceNotFoundException"),
        "cancelling an access nothing created: expected 404, got {} {:?}",
        absent.status,
        absent.body
    );
}

/// A GENEROUS deadline for the removal a withdrawal owes
/// (`crate::state::SUBSCRIPTION_RETIREMENT_MS`), so a loaded host still reaches it. The
/// wait below is for the CONDITION; this only bounds how long it is looked for.
const RETIREMENT_DEADLINE: Duration = Duration::from_secs(30);

/// How long to wait between two looks at a condition the clock owes.
const RETIREMENT_POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The ids `ListSubscriptions` reports for `status` in `domain`.
async fn listed_with_status(dz: &Emulator, domain: &str, status: &str) -> Vec<String> {
    let listed = dz
        .call(
            "GET",
            &format!("/v2/domains/{domain}/subscriptions?status={status}"),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the {status} subscriptions: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    items(&listed.body)
        .iter()
        .map(|item| member(item, "id"))
        .collect()
}

#[tokio::test]
async fn a_withdrawn_subscription_is_retired_while_a_revoked_one_stays_recorded() {
    // Two accesses on ONE published listing, given up two different ways — which is what the
    // rule generalises over: the SUBSCRIBER withdrawing its own subscription, and the
    // PRODUCER revoking the access it granted.
    let (dz, engine) = Emulator::with_engine();
    let catalog = catalog(&dz, &engine, "retired-access", "RetiredType", false).await;
    let (_, withdrawn) = granted(
        &dz,
        &catalog,
        json!({ "project": { "identifier": catalog.consumer } }),
        false,
    )
    .await;
    let (_, revoked) = granted(
        &dz,
        &catalog,
        json!({ "project": { "identifier": catalog.bystander } }),
        false,
    )
    .await;

    for (call, subscription, status) in [
        ("cancel", &withdrawn, SUBSCRIPTION_STATUS_CANCELLED),
        ("revoke", &revoked, SUBSCRIPTION_STATUS_REVOKED),
    ] {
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
            "giving the access up with {call}: expected 200 {status}, got {} {:?}",
            answer.status,
            answer.body
        );
    }

    // Look again until the withdrawal's removal has landed, never for a fixed time: the
    // listing of withdrawn subscriptions drains, and the record's own read becomes a miss.
    let started = Instant::now();
    loop {
        let cancelled = listed_with_status(&dz, &catalog.domain, SUBSCRIPTION_STATUS_CANCELLED).await;
        let read = dz
            .call(
                "GET",
                &format!("/v2/domains/{}/subscriptions/{withdrawn}", catalog.domain),
                None,
            )
            .await;
        if cancelled.is_empty() && read.status == 404 {
            break;
        }
        assert!(
            started.elapsed() < RETIREMENT_DEADLINE,
            "the withdrawn subscription {withdrawn} was never retired: the {} listing still \
             reports {cancelled:?} and its read answers {} {:?}",
            SUBSCRIPTION_STATUS_CANCELLED,
            read.status,
            read.body
        );
        tokio::time::sleep(RETIREMENT_POLL_INTERVAL).await;
    }

    // The revocation left a record, so it is still reported at the very instant the
    // withdrawal's record has gone: a producer's revocation is not a withdrawal.
    assert_eq!(
        listed_with_status(&dz, &catalog.domain, SUBSCRIPTION_STATUS_REVOKED).await,
        vec![revoked.clone()],
        "the revoked access must stay recorded once the withdrawn one has been retired"
    );
    let read = dz
        .call(
            "GET",
            &format!("/v2/domains/{}/subscriptions/{revoked}", catalog.domain),
            None,
        )
        .await;
    assert_eq!(
        (read.status, read.s("status")),
        (200, SUBSCRIPTION_STATUS_REVOKED.to_string()),
        "reading the revoked access {revoked}: expected 200 {}, got {} {:?}",
        SUBSCRIPTION_STATUS_REVOKED,
        read.status,
        read.body
    );

    // And the project the retired record named deletes without asking to skip the check,
    // because no record names it any more.
    let deleted = dz
        .call(
            "DELETE",
            &format!(
                "/v2/domains/{}/projects/{}",
                catalog.domain, catalog.consumer
            ),
            None,
        )
        .await;
    assert_eq!(
        deleted.status, 204,
        "deleting the project of the retired access: expected 204, got {} {:?}",
        deleted.status, deleted.body
    );
}
