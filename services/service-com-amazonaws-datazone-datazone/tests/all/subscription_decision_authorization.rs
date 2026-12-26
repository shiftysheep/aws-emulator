// SPDX-License-Identifier: CC0-1.0

//! End-to-end HTTP tests for WHO may DECIDE a DataZone subscription request: the
//! authorization `AcceptSubscriptionRequest` and `RejectSubscriptionRequest` take before
//! they write anything.
//!
//! The rule under test, asserted over a TABLE of inputs rather than one request: a
//! subscription request is an ask made by one side and decided by the PUBLISHING side, so a
//! decision is admitted only from a member of the project that published the subscribed
//! listing — the project whose own data the access is over — and every other caller, the
//! principal that made the ask included, is refused 403 `AccessDeniedException` with the
//! operation-scoped denial ([`not_permitted_message`]) and the stored request is left
//! exactly as it stood: still awaiting its decision, with no reviewer, no decision comment
//! and no access materialised. The IAM policy in force on the refused caller allows the
//! action, so the refusal is the SERVICE's.
//!
//! The rows differ along what the rule generalises over: which decision is asked for
//! (accept or reject), which relation the deciding identity has to the publishing project
//! (it created it, it holds a non-owner membership in it, it made the ask, it is a third
//! party), and which spelling a membership names that identity by (its `UserProfileId` or
//! its IAM principal's ARN).
//!
//! Every assertion is made on the HTTP answer only. Two FIXTURE seams reach into a store,
//! both shared with [`crate::subscription_request_owner_asks`]: the account's IAM records for
//! the identities a case calls as, because an access key is minted by `iam:CreateAccessKey`
//! over a protocol this harness does not speak, and the domain execution role every create
//! here names. Nothing is ASSERTED from a store.

use crate::harness::{Emulator, DEFAULT_ACCESS_KEY_ID, DESIGNATION_PROJECT_CONTRIBUTOR};
// The listing fixture every subscription suite shares, and the IAM seams the suite about
// what an asker OWNS already carries, so nothing here is a second copy of either.
use crate::subscription_request_decisions::publish_asset_listing;
use crate::subscription_request_owner_asks::{
    seed_domain_execution_role, seed_iam_user, user_profile,
};
use serde_json::{json, Value};
// The messages and enum members as the service states them, so a drift between these and
// what goes on the wire fails here.
use service_com_amazonaws_datazone_datazone::state::{
    not_permitted_message, SUBSCRIPTION_REQUEST_STATUS_ACCEPTED,
    SUBSCRIPTION_REQUEST_STATUS_PENDING, SUBSCRIPTION_REQUEST_STATUS_REJECTED,
};
use std::sync::Arc;

/// The DataZone user this emulator authenticates a caller presenting the account's own
/// credential as — the identity that creates each fixture's publishing project, and so the
/// one member it holds from the instant it exists.
const CALLER: &str = service_com_amazonaws_datazone_datazone::state::CALLER_USER_PROFILE_ID;

/// The access key ids the two further identities present: key ids of the form
/// `accessKeyIdType` admits (`^[\w]+$`, length 16..128, smithy_query shape="accessKeyIdType"
/// of the IAM model), each held by an IAM user of this account.
const ASKER_ACCESS_KEY_ID: &str = "AKIAASKEREXAMPLEKEY";
const BYSTANDER_ACCESS_KEY_ID: &str = "AKIABYSTANDEREXAMPLE";

/// A domain holding a publishing project with a listing, a consuming project, and an ask
/// against that listing made by an identity of its own.
struct Catalog {
    domain: String,
    producer: String,
    /// The id of the ask, which awaits a decision.
    request: String,
    /// The `UserProfileId` the domain holds for the third identity, and that identity's IAM
    /// principal ARN — the two spellings a membership may name it by.
    bystander: String,
    bystander_arn: String,
}

/// Build the fixture: a settled domain, a publishing project with a published listing and a
/// consuming project — both created by the account's own identity — plus a DataZone user for
/// each of the two further identities, and the ask one of them makes for the consuming
/// project.
async fn catalog(dz: &Emulator, engine: &Arc<engine::InMemoryEngine>, name: &str) -> Catalog {
    let asker_arn = seed_iam_user(engine, &format!("{name}-asker"), ASKER_ACCESS_KEY_ID);
    let bystander_arn = seed_iam_user(engine, &format!("{name}-bystander"), BYSTANDER_ACCESS_KEY_ID);
    let domain = dz.available_domain(name).await;
    let producer = dz.project(&domain, "producer").await;
    let consumer = dz.project(&domain, "consumer").await;
    let (_, listing) = publish_asset_listing(dz, &domain, &producer, "DecidedByTheProducer").await;
    let asker = user_profile(dz, &domain, &asker_arn).await;
    let bystander = user_profile(dz, &domain, &bystander_arn).await;
    // The two further identities are DataZone users of their OWN, which is what makes "a
    // caller other than the publishing project's members" more than one value here.
    assert_ne!(
        asker, CALLER,
        "the asking identity must be a DataZone user of its own, got {asker:?}"
    );
    assert_ne!(
        bystander, CALLER,
        "the third identity must be a DataZone user of its own, got {bystander:?}"
    );

    // The ASK, made by an identity that publishes nothing: it awaits the decision the cases
    // below ask for.
    let created = dz
        .call_as(
            ASKER_ACCESS_KEY_ID,
            "POST",
            &format!("/v2/domains/{domain}/subscription-requests"),
            Some(json!({
                "subscribedPrincipals": [{ "project": { "identifier": consumer } }],
                "subscribedListings": [{ "identifier": listing }],
                "requestReason": "the quarterly report needs this data",
            })),
        )
        .await;
    assert_eq!(
        created.status, 201,
        "the fixture's ask: expected 201, got {} {:?}",
        created.status, created.body
    );
    assert_eq!(
        created.s("status"),
        SUBSCRIPTION_REQUEST_STATUS_PENDING,
        "the fixture's ask must await a decision, got {:?}",
        created.body
    );
    Catalog {
        domain,
        producer,
        request: created.s("id"),
        bystander,
        bystander_arn,
    }
}

/// The stored request as `GetSubscriptionRequestDetails` reports it.
async fn read_back(dz: &Emulator, catalog: &Catalog) -> crate::harness::Answer {
    let read = dz
        .call(
            "GET",
            &format!(
                "/v2/domains/{}/subscription-requests/{}",
                catalog.domain, catalog.request
            ),
            None,
        )
        .await;
    assert_eq!(
        read.status, 200,
        "reading the ask back: expected 200, got {} {:?}",
        read.status, read.body
    );
    read
}

/// The statuses of the accesses the domain holds for `catalog`'s request.
async fn accesses(dz: &Emulator, catalog: &Catalog) -> Vec<String> {
    let listed = dz
        .call(
            "GET",
            &format!(
                "/v2/domains/{}/subscriptions?subscriptionRequestIdentifier={}",
                catalog.domain, catalog.request
            ),
            None,
        )
        .await;
    assert_eq!(
        listed.status, 200,
        "listing the accesses of the ask: expected 200, got {} {:?}",
        listed.status, listed.body
    );
    listed
        .body
        .get("items")
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| {
                    item.get("status")
                        .and_then(Value::as_str)
                        .unwrap_or("<absent>")
                        .to_string()
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The decisions the model binds, each with the operation name its denial states.
const DECISIONS: [(&str, &str); 2] = [
    ("accept", "AcceptSubscriptionRequest"),
    ("reject", "RejectSubscriptionRequest"),
];

#[tokio::test]
async fn a_decision_is_refused_from_every_caller_outside_the_publishing_project() {
    let (dz, engine) = Emulator::with_iam();
    seed_domain_execution_role(&engine);
    let catalog = catalog(&dz, &engine, "decision-outsiders").await;

    // The rows span the callers the rule refuses: the principal that MADE the ask, which is
    // the consuming side of the two-party control, and a third identity that neither asked
    // nor publishes. Both hold an IAM policy allowing every action of this service, so a
    // refusal here is the service's own.
    let callers: [(&str, &str); 2] = [
        ("the identity that made the ask", ASKER_ACCESS_KEY_ID),
        ("a third identity of the account", BYSTANDER_ACCESS_KEY_ID),
    ];

    for (who, access_key_id) in callers {
        for (decision, operation) in DECISIONS {
            let answered = dz
                .call_as(
                    access_key_id,
                    "PUT",
                    &format!(
                        "/v2/domains/{}/subscription-requests/{}/{decision}",
                        catalog.domain, catalog.request
                    ),
                    Some(json!({ "decisionComment": "not needed after all" })),
                )
                .await;
            let expected = not_permitted_message(operation);
            assert_eq!(
                (
                    answered.status,
                    answered.error_code.as_str(),
                    answered.s("message")
                ),
                (403, "AccessDeniedException", expected.clone()),
                "case {who:?} taking the {decision}: expected 403 AccessDeniedException \
                 {expected:?}, got {} {:?}",
                answered.status,
                answered.body
            );

            // Nothing was written: the ask still awaits its decision, names no reviewer and
            // carries no comment, and no access was materialised for it.
            let read = read_back(&dz, &catalog).await;
            assert_eq!(
                read.s("status"),
                SUBSCRIPTION_REQUEST_STATUS_PENDING,
                "case {who:?} taking the {decision}: the refused call must leave the ask \
                 awaiting a decision, got {:?}",
                read.body
            );
            assert_eq!(
                (read.body.get("reviewerId"), read.body.get("decisionComment")),
                (None, None),
                "case {who:?} taking the {decision}: the refused call must write no \
                 decision, got {:?}",
                read.body
            );
            assert_eq!(
                accesses(&dz, &catalog).await,
                Vec::<String>::new(),
                "case {who:?} taking the {decision}: the refused call must grant no access"
            );
        }
    }

    // The same reject, from the identity that CREATED the publishing project, is served: the
    // refusals above are about who asked, not about the call.
    let decided = dz
        .call(
            "PUT",
            &format!(
                "/v2/domains/{}/subscription-requests/{}/reject",
                catalog.domain, catalog.request
            ),
            Some(json!({ "decisionComment": "not needed after all" })),
        )
        .await;
    assert_eq!(
        (decided.status, decided.s("status"), decided.s("decisionComment")),
        (
            200,
            SUBSCRIPTION_REQUEST_STATUS_REJECTED.to_string(),
            "not needed after all".to_string()
        ),
        "the publishing project's own reject: expected 200 REJECTED, got {} {:?}",
        decided.status,
        decided.body
    );
}

/// How a membership in the publishing project names the identity that then decides: the two
/// spellings `UserIdentifier` admits for an IAM principal (smithy_query
/// shape="UserIdentifier").
#[derive(Clone, Copy)]
enum Spelling {
    UserProfileId,
    PrincipalArn,
}

#[tokio::test]
async fn a_decision_is_served_to_the_members_of_the_publishing_project() {
    // The rows span the relations the rule admits a decision from — the identity that
    // created the publishing project, and one holding a non-owner membership in it under
    // each spelling a membership may name it by — crossed with both decisions, so neither
    // operation is the only one the rule is asserted on.
    let rows: Vec<(&str, Option<Spelling>)> = vec![
        ("the identity that created the publishing project", None),
        (
            "a non-owner member named by its user profile id",
            Some(Spelling::UserProfileId),
        ),
        (
            "a non-owner member named by its principal ARN",
            Some(Spelling::PrincipalArn),
        ),
    ];

    for (index, (who, spelling)) in rows.into_iter().enumerate() {
        for (decision, _) in DECISIONS {
            let (dz, engine) = Emulator::with_iam();
            seed_domain_execution_role(&engine);
            let catalog = catalog(&dz, &engine, &format!("decision-member-{index}-{decision}")).await;
            // Which credential takes the decision, and — for the rows about a member — the
            // membership that makes it one.
            let access_key_id = match spelling {
                None => DEFAULT_ACCESS_KEY_ID,
                Some(spelling) => {
                    let named = match spelling {
                        Spelling::UserProfileId => catalog.bystander.clone(),
                        Spelling::PrincipalArn => catalog.bystander_arn.clone(),
                    };
                    dz.add_member(
                        &catalog.domain,
                        &catalog.producer,
                        &named,
                        DESIGNATION_PROJECT_CONTRIBUTOR,
                    )
                    .await;
                    BYSTANDER_ACCESS_KEY_ID
                }
            };

            let comment = format!("{decision}ed by {who}");
            let answered = dz
                .call_as(
                    access_key_id,
                    "PUT",
                    &format!(
                        "/v2/domains/{}/subscription-requests/{}/{decision}",
                        catalog.domain, catalog.request
                    ),
                    Some(json!({ "decisionComment": comment })),
                )
                .await;
            let expected_status = if decision == "accept" {
                SUBSCRIPTION_REQUEST_STATUS_ACCEPTED
            } else {
                SUBSCRIPTION_REQUEST_STATUS_REJECTED
            };
            assert_eq!(
                (answered.status, answered.s("status")),
                (200, expected_status.to_string()),
                "case {who:?} taking the {decision}: expected 200 {expected_status}, got {} \
                 {:?}",
                answered.status,
                answered.body
            );

            // The decision was PERSISTED: the reader reports the terminal status and the
            // comment the call carried, and an accept — and only an accept — materialised
            // the access it granted.
            let read = read_back(&dz, &catalog).await;
            assert_eq!(
                (read.s("status"), read.s("decisionComment")),
                (expected_status.to_string(), comment.clone()),
                "case {who:?} taking the {decision}: the reader reports the stored decision, \
                 got {:?}",
                read.body
            );
            let expected_accesses = if decision == "accept" {
                vec!["APPROVED".to_string()]
            } else {
                Vec::new()
            };
            assert_eq!(
                accesses(&dz, &catalog).await,
                expected_accesses,
                "case {who:?} taking the {decision}: the access it granted, or did not"
            );
        }
    }
}
