// SPDX-License-Identifier: CC0-1.0

//! The segment timeline of a billing view that is not the account's `PRIMARY`
//! one, end to end over the awsJson1_0 wire.
//!
//! RULE under test: `ListBillingViewSegments` answers for every
//! `BillingViewType` its modelled `arn` admits — "PRIMARY", "BILLING_GROUP",
//! "BILLING_TRANSFER" and "BILLING_TRANSFER_SHOWBACK" — reporting the timeline
//! of the view the request resolves to, and refuses exactly one of them:
//! "CUSTOM billing views aren't supported."
//!
//! The timeline of a view that is another service's resource seen from this
//! plane — the `BILLING_GROUP` view of a Billing Conductor billing group — is
//! that group's own, projected off the group record the way the view itself is:
//! the group's pro forma data from the instant the group was created, carrying
//! the group's own primary account, and refined, exactly as a recorded timeline
//! is, by the relationships the services that own them hold.
//!
//! The rows differ along what the rule generalises over: the `BillingViewType`
//! of the view read; where the requested period sits relative to the instant the
//! group was created (entirely before it, around it, the month it falls in, one
//! day well after it); whether the group designates a primary account; the shape
//! of the group's id and name; how many groups the account has; and whether the
//! account itself belongs to an organization or to a billing group of its own.
//!
//! The harness (`call`, `error_code`, `plant_view`,
//! `set_organization_management_account`, `standalone_emulator_with_engine`,
//! `ACCOUNT_ID`, `PRIMARY_ARN`) is the one `billing_views.rs` owns, the segment
//! reading (`reported`, `timeline`, `Reported`) is `billing_view_segments.rs`'s,
//! the billing-group world is `billing_group_billing_views.rs`'s, and the
//! civil-calendar `at` is `credit_allocation_history.rs`'s.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_billing_awsbilling::state::{
    BillingViewSegment, BILLING_DOMAIN_BILLABLE, BILLING_DOMAIN_PRO_FORMA,
};
use service_com_amazonaws_billing_awsbilling::ComAmazonawsBillingAwsbillingState;
use service_com_amazonaws_billingconductor_awsbillingconductor::state as billing_conductor;
use service_com_amazonaws_organizations_awsorganizationsv20161128::ComAmazonawsOrganizationsAwsorganizationsv20161128State;
use smithy_server_runtime::MultiServiceRouter;

use crate::billing_group_billing_views::{
    forget_group, group_view_arn, groups, record_group, Group,
};
use crate::billing_view_segments::{reported, timeline, Reported};
use crate::billing_views::{
    call, error_code, plant_view, set_organization_management_account,
    standalone_emulator_with_engine, ACCOUNT_ID, PRIMARY_ARN,
};
use crate::credit_allocation_history::at;

/// The `BillingViewType` values this suite tells apart
/// (`smithy_query(query="shape", shape="BillingViewType")`); the four the
/// modelled `arn` admits, and the one it excludes
/// (`smithy_query(query="doc", shape="ListBillingViewSegmentsRequest",
/// member="arn")`).
const PRIMARY: &str = "PRIMARY";
const BILLING_GROUP: &str = "BILLING_GROUP";
const BILLING_TRANSFER: &str = "BILLING_TRANSFER";
const BILLING_TRANSFER_SHOWBACK: &str = "BILLING_TRANSFER_SHOWBACK";
const CUSTOM: &str = "CUSTOM";

/// The sentence the one excluded type is refused with — that member's own
/// words.
const UNSUPPORTED_SENTENCE: &str = "CUSTOM billing views aren't supported.";

/// The ARNs of the views this suite writes into the store: the two billing
/// transfer types the emulator mints through no operation of its own, and a
/// `CUSTOM` view, all in the modelled `BillingViewArn` form.
const TRANSFER_ARN: &str = "arn:aws:billing::000000000000:billingview/bill-transfer";
const SHOWBACK_ARN: &str = "arn:aws:billing::000000000000:billingview/bill-transfer-showback";
const CUSTOM_ARN: &str = "arn:aws:billing::000000000000:billingview/custom-read";

/// The bill transfer account the recorded timeline of those two views states —
/// a 12-digit account id that is neither the caller's nor any group's primary
/// account.
const TRANSFER_ACCOUNT_ID: &str = "345678901234";

/// The account that manages the organization the last world puts the caller's
/// account in, and the instant it joined: inside the period every row below
/// asks about, so the change falls in the MIDDLE of a projected timeline.
const MANAGEMENT_ACCOUNT_ID: &str = "123456789012";

/// A `ListBillingViewSegments` request for the billing view `arn` over the
/// half-open period `[begin, end)`.
fn segments_of(arn: &str, begin: i64, end: i64) -> Value {
    json!({
        "arn": arn,
        "timeRange": { "beginDateInclusive": begin, "endDateExclusive": end },
    })
}

/// One expected segment: the domain reported over `[begin, end)`, with no
/// account relationship. A row that expects one fills the members its world
/// holds.
fn segment(domain: &str, begin: i64, end: i64) -> Reported {
    Reported {
        domain: Some(domain.to_string()),
        begin: Some(begin as f64),
        end: Some(end as f64),
        management_account_id: None,
        billing_group_primary_account_id: None,
        billing_transfer_account_id: None,
    }
}

/// The segments the billing view of `group` must report over `[begin, end)`:
/// the group's pro forma data from the instant the group was created, clipped
/// to the requested period and carrying the group's own primary account — and
/// nothing at all over a period that ends before the group existed.
fn group_segments(group: &Group, begin: i64, end: i64) -> Vec<Reported> {
    if group.created_secs >= end {
        return Vec::new();
    }
    vec![Reported {
        billing_group_primary_account_id: group.primary_account_id.map(str::to_string),
        ..segment(BILLING_DOMAIN_PRO_FORMA, begin.max(group.created_secs), end)
    }]
}

/// The segments `request` reports, asserted to have been answered on one page.
async fn segments(router: &MultiServiceRouter, case: &str, request: &Value) -> Vec<Reported> {
    let (status, body) = call(router, "ListBillingViewSegments", request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from ListBillingViewSegments, got {status} {body:?}"
    );
    assert!(
        body["nextToken"].is_null(),
        "case {case:?}: one page holds this timeline, got {body:?}"
    );
    reported(&body)
}

/// The `billingViewType` `GetBillingView` reports for `arn`, so a row is shown
/// to name a view of the type it says it does.
async fn view_type(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let (status, body) = call(router, "GetBillingView", &json!({ "arn": arn })).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200 from GetBillingView({arn}), got {status} {body:?}"
    );
    body["billingView"]["billingViewType"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Write a billing view of `view_type` into the store under `arn`, with one
/// open-ended `BILLABLE` record of its own stating a bill transfer account.
///
/// No operation of this service mints a view of a billing transfer type — the
/// account is made one outside this API — so the record is written the way the
/// service holds one, which is what `plant_view` is for.
fn plant_view_with_timeline(engine: &Arc<engine::InMemoryEngine>, arn: &str, view_type: &str) {
    plant_view(engine, arn, |view| {
        view.billing_view_type = view_type.to_string();
        view.description = None;
        view.source_views.clear();
        view.tags.clear();
    });
    let state = engine.state::<ComAmazonawsBillingAwsbillingState>();
    let mut state = state.lock();
    assert!(
        state.record_billing_view_segment(BillingViewSegment {
            billing_transfer_account_id: Some(TRANSFER_ACCOUNT_ID.to_string()),
            ..BillingViewSegment::in_effect(arn, BILLING_DOMAIN_BILLABLE)
        }),
        "setup: the recorded timeline of {arn:?} must fit in the store"
    );
}

/// Record, in the AWS Organizations store this engine holds, that the caller's
/// account is a member of an organization managed by `management_account` which
/// it joined at `joined` — the organization exactly as that service's own
/// `CreateOrganization` records one, with its record of when the account joined
/// placed at the instant this world wants.
fn join_organization(
    engine: &Arc<engine::InMemoryEngine>,
    management_account: &str,
    joined: i64,
) {
    set_organization_management_account(engine, Some(management_account));
    let organizations = engine.state::<ComAmazonawsOrganizationsAwsorganizationsv20161128State>();
    let mut organizations = organizations.lock();
    let account = organizations
        .accounts
        .get_mut(ACCOUNT_ID)
        .expect("creating an organization records the account that joined it");
    account.joined_timestamp = aws_smithy_types::DateTime::from_secs(joined);
}

/// Record, in the Billing Conductor store this engine holds, that the caller's
/// own account is a member of the billing group `group_id` from the billing
/// period `from` onwards — the membership that service's `AssociateAccounts`
/// writes, held per billing period.
fn associate_account(engine: &Arc<engine::InMemoryEngine>, group_id: &str, from: &str) {
    let state =
        engine.state::<billing_conductor::ComAmazonawsBillingconductorAwsbillingconductorState>();
    let mut state = state.lock();
    state
        .account_associations
        .entry(ACCOUNT_ID.to_string())
        .or_default()
        .push(billing_conductor::AccountAssociationRecord {
            billing_group_arn: billing_conductor::billing_group_arn(group_id),
            inclusive_start_billing_period: from.to_string(),
            exclusive_end_billing_period: None,
        });
}

#[tokio::test]
async fn every_admitted_view_type_reports_its_own_timeline_and_only_custom_is_refused() {
    let (router, engine) = standalone_emulator_with_engine();
    let held = groups();
    for group in &held {
        record_group(&engine, group);
    }
    plant_view_with_timeline(&engine, TRANSFER_ARN, BILLING_TRANSFER);
    plant_view_with_timeline(&engine, SHOWBACK_ARN, BILLING_TRANSFER_SHOWBACK);
    plant_view(&engine, CUSTOM_ARN, |view| {
        view.billing_view_type = CUSTOM.to_string();
        view.description = None;
        view.source_views.clear();
        view.tags.clear();
    });

    let begin = at(2025, 1, 1, 0);
    let end = at(2025, 4, 1, 0);
    // The timeline a recorded open-ended record reports over the whole period,
    // stating the bill transfer account the record itself carries.
    let recorded = vec![Reported {
        billing_transfer_account_id: Some(TRANSFER_ACCOUNT_ID.to_string()),
        ..segment(BILLING_DOMAIN_BILLABLE, begin, end)
    }];

    // (case, the view's ARN, the `BillingViewType` it carries, the segments it
    // must report over [begin, end))
    let rows: Vec<(&str, String, &str, Vec<Reported>)> = vec![
        (
            "the account's PRIMARY view",
            PRIMARY_ARN.to_string(),
            PRIMARY,
            vec![segment(BILLING_DOMAIN_BILLABLE, begin, end)],
        ),
        (
            "the view of a group created at the start of the period",
            group_view_arn(held[0].id),
            BILLING_GROUP,
            group_segments(&held[0], begin, end),
        ),
        (
            "the view of a group created inside the period that designates no primary account",
            group_view_arn(held[1].id),
            BILLING_GROUP,
            group_segments(&held[1], begin, end),
        ),
        (
            "the view of the youngest group",
            group_view_arn(held[2].id),
            BILLING_GROUP,
            group_segments(&held[2], begin, end),
        ),
        (
            "a bill transfer view",
            TRANSFER_ARN.to_string(),
            BILLING_TRANSFER,
            recorded.clone(),
        ),
        (
            "a bill transfer showback view",
            SHOWBACK_ARN.to_string(),
            BILLING_TRANSFER_SHOWBACK,
            recorded.clone(),
        ),
    ];

    for (case, arn, want_type, want) in rows {
        let got_type = view_type(&router, case, &arn).await;
        assert_eq!(
            got_type, want_type,
            "case {case:?}: the row must name a {want_type} view, got {got_type:?}"
        );
        let got = segments(&router, case, &segments_of(&arn, begin, end)).await;
        assert_eq!(
            got, want,
            "case {case:?}: expected {want:?}, got {got:?}"
        );
    }

    // The one type the member excludes, refused in that member's own words.
    let case = "a CUSTOM view";
    let (status, body) = call(
        &router,
        "ListBillingViewSegments",
        &segments_of(CUSTOM_ARN, begin, end),
    )
    .await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (400, "ValidationException"),
        "case {case:?}: expected 400 ValidationException, got {status} {body:?}"
    );
    assert_eq!(
        body["message"].as_str(),
        Some(UNSUPPORTED_SENTENCE),
        "case {case:?}: expected the modelled sentence, got {body:?}"
    );
    assert_eq!(
        body["fieldList"][0]["name"].as_str(),
        Some("arn"),
        "case {case:?}: expected the fieldList to name arn, got {body:?}"
    );
}

#[tokio::test]
async fn a_group_view_reports_its_group_s_timeline_over_every_requested_period() {
    let (router, engine) = standalone_emulator_with_engine();
    let held = groups();
    for group in &held {
        record_group(&engine, group);
    }
    let before = timeline(&engine);

    // (case, the requested period) — the groups were created at the start of
    // January, inside February and at the start of March.
    let periods: Vec<(&str, i64, i64)> = vec![
        (
            "the month before the oldest group existed",
            at(2024, 12, 1, 0),
            at(2025, 1, 1, 0),
        ),
        (
            "the whole quarter the groups were created in",
            at(2025, 1, 1, 0),
            at(2025, 4, 1, 0),
        ),
        (
            "the month the second group was created in",
            at(2025, 2, 1, 0),
            at(2025, 3, 1, 0),
        ),
        (
            "one day after every group existed",
            at(2025, 3, 15, 0),
            at(2025, 3, 16, 0),
        ),
    ];

    for (period, begin, end) in periods {
        for group in &held {
            let case = format!("{period}, the view of group {}", group.id);
            let want = group_segments(group, begin, end);
            let got = segments(
                &router,
                &case,
                &segments_of(&group_view_arn(group.id), begin, end),
            )
            .await;
            assert_eq!(
                got, want,
                "case {case:?}: expected {want:?}, got {got:?}"
            );
        }
    }

    // A projected timeline is read, never written: nothing of it lands in this
    // service's own store.
    let after = timeline(&engine);
    assert_eq!(
        after, before,
        "case \"after every read\": the stored timeline must be untouched, got {after:?}"
    );
}

#[tokio::test]
async fn a_group_view_s_timeline_follows_the_group_it_projects() {
    let (router, engine) = standalone_emulator_with_engine();
    let held = groups();
    let group = &held[1];
    let arn = group_view_arn(group.id);
    let begin = at(2025, 2, 1, 0);
    let end = at(2025, 4, 1, 0);
    let request = segments_of(&arn, begin, end);

    // Before the other service holds the group, no view of this account answers
    // to the ARN at all.
    assert_unresolved(&router, "before the group is held", &request).await;

    record_group(&engine, group);
    let case = "while the group is held";
    let got = segments(&router, case, &request).await;
    assert_eq!(
        got,
        group_segments(group, begin, end),
        "case {case:?}: expected the group's own timeline, got {got:?}"
    );

    // And the moment that service stops holding the group, the view is gone
    // with it — a projection cannot outlive the resource it projects.
    forget_group(&engine, group);
    assert_unresolved(&router, "after the group is gone", &request).await;
}

/// Assert that `request` is answered as a read of an ARN no view of this account
/// answers to: the modelled `ResourceNotFoundException` (404).
async fn assert_unresolved(router: &MultiServiceRouter, case: &str, request: &Value) {
    let (status, body) = call(router, "ListBillingViewSegments", request).await;
    assert_eq!(
        (status, error_code(&body).as_str()),
        (404, "ResourceNotFoundException"),
        "case {case:?}: expected 404 ResourceNotFoundException, got {status} {body:?}"
    );
}

#[tokio::test]
async fn a_projected_timeline_is_refined_by_the_relationships_the_owning_services_hold() {
    let (router, engine) = standalone_emulator_with_engine();
    let held = groups();
    for group in &held {
        record_group(&engine, group);
    }
    let begin = at(2025, 1, 1, 0);
    let end = at(2025, 4, 1, 0);
    // The account joins an organization in the middle of the period, and is
    // itself a member of the FIRST group — the one that designates a primary
    // account the second group does not.
    let joined = at(2025, 2, 20, 12);
    join_organization(&engine, MANAGEMENT_ACCOUNT_ID, joined);
    associate_account(&engine, held[0].id, "2025-01");

    let first_primary = held[0]
        .primary_account_id
        .expect("the first group designates a primary account");
    let youngest_primary = held[2]
        .primary_account_id
        .expect("the youngest group designates a primary account");

    // (case, the view's ARN, the segments it must report over [begin, end))
    let rows: Vec<(&str, String, Vec<Reported>)> = vec![
        (
            "the view of the group the account is itself a member of",
            group_view_arn(held[0].id),
            vec![
                Reported {
                    billing_group_primary_account_id: Some(first_primary.to_string()),
                    ..segment(BILLING_DOMAIN_PRO_FORMA, begin, joined)
                },
                Reported {
                    billing_group_primary_account_id: Some(first_primary.to_string()),
                    management_account_id: Some(MANAGEMENT_ACCOUNT_ID.to_string()),
                    ..segment(BILLING_DOMAIN_PRO_FORMA, joined, end)
                },
            ],
        ),
        (
            "the view of a group that designates no primary account",
            group_view_arn(held[1].id),
            vec![
                segment(BILLING_DOMAIN_PRO_FORMA, held[1].created_secs, joined),
                Reported {
                    management_account_id: Some(MANAGEMENT_ACCOUNT_ID.to_string()),
                    ..segment(BILLING_DOMAIN_PRO_FORMA, joined, end)
                },
            ],
        ),
        (
            "the view of a group created after the account joined",
            group_view_arn(held[2].id),
            vec![Reported {
                billing_group_primary_account_id: Some(youngest_primary.to_string()),
                management_account_id: Some(MANAGEMENT_ACCOUNT_ID.to_string()),
                ..segment(BILLING_DOMAIN_PRO_FORMA, held[2].created_secs, end)
            }],
        ),
    ];

    for (case, arn, want) in rows {
        let got = segments(&router, case, &segments_of(&arn, begin, end)).await;
        assert_eq!(
            got, want,
            "case {case:?}: expected {want:?}, got {got:?}"
        );
    }
}
