// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `DisassociateNetworkingFlexCostAllocationPolicy`, driven over the wire
//! the service actually speaks: `ec2Query` — an `application/x-www-form-urlencoded` POST whose
//! body carries `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire
//! protocol").
//!
//! The rule under test: the call is a BATCH over association ids. It answers 200 and, for each
//! id in the order the request listed them, either REMOVES the association the account holds
//! under that id — reporting the id among `fcaPolicyDisassociations` and leaving no association
//! under it for any later call — or reports a batch ITEM in
//! `fcaPolicyDisassociationFailures` carrying that id, the `InvalidResource` code and the
//! sentence AWS words for an association that does not exist or was already removed. One id the
//! account holds no association under does not refuse the call or touch the associations it
//! does hold.
//!
//! The rows span what the rule generalises over: how many ids the request names (one, a few,
//! and the 100 the list's own `@length` admits at most), whether each names an association the
//! account holds or none at all, how the two are ORDERED among each other, whether one id is
//! named twice in the one request, and which mode the associations were made in (`direct` and
//! `scope`, the two words
//! `FlexCostAllocationPolicyAssociationDescription$AssociationMode` publishes).
//!
//! Two further rules sit beside it: the removal PERSISTS — a second call naming an id the first
//! removed reports it as a failure rather than removing it twice — and `DryRun` is answered with
//! `DryRunOperation` while every association stays where it was, and a request naming more ids
//! than the member's own `@length` admits is refused with EC2's own code and the sentence it
//! states that limit in, with nothing removed.

use std::time::SystemTime;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use ec2::state::{
    ComAmazonawsEc2Amazonec2State as Ec2State, DRY_RUN_OPERATION, DRY_RUN_OPERATION_MESSAGE,
    DRY_RUN_OPERATION_STATUS, FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT,
    FLEX_COST_ALLOCATION_ASSOCIATION_MODE_SCOPE, FLEX_COST_ALLOCATION_FAILURE_INVALID_RESOURCE,
    FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_PREFIX, INVALID_PARAMETER_VALUE,
};

use super::ec2_query::{error_code, error_message, indexed};
use super::wire::{Param, child, child_text, document, is_hex_id, param, set_items};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The number of hexadecimal digits an association id carries, from
/// `FlexCostAllocationPolicyAssociationId`'s own pattern `^fcapassoc-[a-f0-9]{17}$`
/// (`smithy_query(query="shape",shape="FlexCostAllocationPolicyAssociationId")`).
const ASSOCIATION_ID_DIGITS: usize = 17;

/// The most association ids one call may name: "you can specify up to 100 association IDs"
/// (`DisassociateNetworkingFlexCostAllocationPolicyRequest$FcaPolicyAssociationIds`), which is
/// the member's own `@length` maximum as well.
const MAX_ASSOCIATION_IDS: usize = 100;

/// One `DisassociateNetworkingFlexCostAllocationPolicy` call, as its HTTP status and XML body.
async fn disassociate(router: &MultiServiceRouter, ids: &[String]) -> (u16, String) {
    let borrowed: Vec<&str> = ids.iter().map(String::as_str).collect();
    let params = indexed("FcaPolicyAssociationIds", &borrowed);
    super::ec2_query::call(
        router,
        REGION,
        "DisassociateNetworkingFlexCostAllocationPolicy",
        &params,
    )
    .await
}

/// One policy of the account, as its `FcaPolicyId`: the resource every association seeded below
/// is made TO, created through the operation that mints one rather than written into the store.
///
/// The document is the smallest one a `natgw` policy takes — one reporting granularity and one
/// of the dimensions that resource type publishes — because nothing here reads the document.
async fn create_policy(router: &MultiServiceRouter) -> String {
    let params: Vec<Param> = vec![
        param("NetworkResourceType", "natgw"),
        param("NatFcaPolicyDocument.ReportingGranularity.1", "vpc"),
        param("NatFcaPolicyDocument.Dimensions.1", "data-transfer"),
    ];
    let (status, body) = super::ec2_query::call(
        router,
        REGION,
        "CreateNetworkingFlexCostAllocationPolicy",
        &params,
    )
    .await;
    assert_eq!(
        status, 200,
        "CreateNetworkingFlexCostAllocationPolicy must succeed, got {status} with body {body}"
    );
    super::ec2_query::element(&body, "fcaPolicyId").unwrap_or_else(|| {
        panic!("CreateNetworkingFlexCostAllocationPolicy must answer the policy id: {body}")
    })
}

/// Seed one association between `fca_policy_id` and `network_resource_id`, made in
/// `association_mode`, and answer the id the store minted for it.
///
/// Written through the store's own writer, the one every operation of this feature shares, so
/// the association a call here acts on is the association a reader of the store reports.
fn seed_association(
    engine: &engine::InMemoryEngine,
    fca_policy_id: &str,
    network_resource_id: &str,
    association_mode: &str,
) -> String {
    engine
        .state::<Ec2State>()
        .lock()
        .insert_flex_cost_allocation_policy_association(
            fca_policy_id,
            network_resource_id,
            association_mode,
            SystemTime::now(),
        )
}

/// Every association id the account holds, in the store's own order.
fn held_associations(engine: &engine::InMemoryEngine) -> Vec<String> {
    engine
        .state::<Ec2State>()
        .lock()
        .flex_cost_allocation_policy_associations
        .keys()
        .cloned()
        .collect()
}

/// A well-formed association id the account holds NO association under: the published form with
/// `ordinal` written into its digits, so a row can name one the store never minted.
fn absent_id(ordinal: usize) -> String {
    format!("{FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_PREFIX}-{ordinal:0width$x}", width = ASSOCIATION_ID_DIGITS)
}

/// The ids a response reports among `fcaPolicyDisassociations`, in the order it reported them.
fn reported_disassociations(case: &str, body: &str) -> Vec<String> {
    let parsed = document(case, body);
    let root = parsed.root_element();
    assert!(
        child(root, "fcaPolicyDisassociations").is_some(),
        "case {case:?}: the answer must report <fcaPolicyDisassociations>, got {body}"
    );
    set_items(root, "fcaPolicyDisassociations")
        .into_iter()
        .map(|item| item.text().unwrap_or_default().to_string())
        .collect()
}

/// The `(resourceId, failureCode, failureReason)` of every reported batch item, in order.
fn reported_failures(case: &str, body: &str) -> Vec<(String, String, String)> {
    let parsed = document(case, body);
    let root = parsed.root_element();
    assert!(
        child(root, "fcaPolicyDisassociationFailures").is_some(),
        "case {case:?}: the answer must report <fcaPolicyDisassociationFailures>, got {body}"
    );
    set_items(root, "fcaPolicyDisassociationFailures")
        .into_iter()
        .map(|item| {
            (
                child_text(item, "resourceId").unwrap_or_default(),
                child_text(item, "failureCode").unwrap_or_default(),
                child_text(item, "failureReason").unwrap_or_default(),
            )
        })
        .collect()
}

/// The batch item one id the account holds no association under must be reported as.
fn expected_failure(id: &str) -> (String, String, String) {
    (
        id.to_string(),
        FLEX_COST_ALLOCATION_FAILURE_INVALID_RESOURCE.to_string(),
        format!("The association {id} does not exist or is not accessible to the caller."),
    )
}

/// One id a row's request names: an association the row seeded, or none the account holds.
#[derive(Debug, Clone, Copy)]
enum Id {
    /// The association the row seeded at this position of [`Row::seeded`].
    Held(usize),
    /// A well-formed id the account holds no association under, at this ordinal.
    Absent(usize),
}

/// One row of the table: the associations to seed, the ids the call names, and what it must
/// report for each.
#[derive(Debug, Clone, Copy)]
struct Row {
    case: &'static str,
    /// The `AssociationMode` of each association to seed, one entry per association.
    seeded: &'static [&'static str],
    /// The ids the request names, in order.
    request: &'static [Id],
    /// The ids the answer must report as removed, in order.
    removed: &'static [Id],
    /// The ids the answer must report a batch item for, in order.
    failed: &'static [Id],
}

/// The table: one request each, spanning the counts, the mixes and the orderings the rule
/// generalises over.
const ROWS: &[Row] = &[
    Row {
        case: "one id naming the one association the account holds",
        seeded: &[FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT],
        request: &[Id::Held(0)],
        removed: &[Id::Held(0)],
        failed: &[],
    },
    Row {
        case: "every held association at once, in both association modes",
        seeded: &[
            FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT,
            FLEX_COST_ALLOCATION_ASSOCIATION_MODE_SCOPE,
            FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT,
        ],
        request: &[Id::Held(0), Id::Held(1), Id::Held(2)],
        removed: &[Id::Held(0), Id::Held(1), Id::Held(2)],
        failed: &[],
    },
    Row {
        case: "an id the account holds none under between two it holds",
        seeded: &[
            FLEX_COST_ALLOCATION_ASSOCIATION_MODE_SCOPE,
            FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT,
            FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT,
        ],
        // The third seeded association is named by no id here, so the row also says a call
        // leaves what it was not asked about alone.
        request: &[Id::Held(0), Id::Absent(1), Id::Held(1)],
        removed: &[Id::Held(0), Id::Held(1)],
        failed: &[Id::Absent(1)],
    },
    Row {
        case: "one held id named twice in the one request",
        seeded: &[FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT],
        request: &[Id::Held(0), Id::Held(0)],
        removed: &[Id::Held(0)],
        failed: &[Id::Held(0)],
    },
    Row {
        case: "an id the account holds none under, named first",
        seeded: &[FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT],
        request: &[Id::Absent(7), Id::Held(0)],
        removed: &[Id::Held(0)],
        failed: &[Id::Absent(7)],
    },
];

/// Rule: every id is answered for, held ones are removed and the rest are reported as items.
#[tokio::test]
async fn a_batch_removes_the_associations_it_holds_and_reports_the_rest() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = super::ec2_query::emulator();
        let fca_policy_id = create_policy(&router).await;

        // One association per entry, each to its own network resource, so no two entries of a
        // row are the same association.
        let seeded: Vec<String> = row
            .seeded
            .iter()
            .enumerate()
            .map(|(position, mode)| {
                let id = seed_association(
                    &engine,
                    &fca_policy_id,
                    &format!("nat-{:017x}", position + 1),
                    mode,
                );
                assert!(
                    is_hex_id(
                        FLEX_COST_ALLOCATION_POLICY_ASSOCIATION_ID_PREFIX,
                        &id,
                        ASSOCIATION_ID_DIGITS
                    ),
                    "case {case:?}: a minted association id must carry the published form, got \
                     {id:?}"
                );
                id
            })
            .collect();

        let resolve = |id: &Id| match *id {
            Id::Held(position) => seeded[position].clone(),
            Id::Absent(ordinal) => absent_id(ordinal),
        };
        let requested: Vec<String> = row.request.iter().map(resolve).collect();

        // The ids a row calls absent really are: the store holds no association under one.
        for id in &requested {
            let held = held_associations(&engine);
            if !seeded.contains(id) {
                assert!(
                    !held.contains(id),
                    "case {case:?}: {id:?} must name no association of the account, held {held:?}"
                );
            }
        }

        let (status, body) = disassociate(&router, &requested).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a batch is served whatever its ids, got {status} with body {body}"
        );

        let expected_removed: Vec<String> = row.removed.iter().map(resolve).collect();
        let reported = reported_disassociations(case, &body);
        assert_eq!(
            reported, expected_removed,
            "case {case:?}: expected the removed ids {expected_removed:?}, got {reported:?} in \
             {body}"
        );

        let expected_failures: Vec<(String, String, String)> = row
            .failed
            .iter()
            .map(|id| expected_failure(&resolve(id)))
            .collect();
        let failures = reported_failures(case, &body);
        assert_eq!(
            failures, expected_failures,
            "case {case:?}: expected the batch items {expected_failures:?}, got {failures:?} in \
             {body}"
        );

        // What the store holds after the call: every seeded association the answer did not
        // report as removed, and nothing else.
        let kept: Vec<String> = seeded
            .iter()
            .filter(|id| !expected_removed.contains(id))
            .cloned()
            .collect();
        let held = held_associations(&engine);
        assert_eq!(
            held, kept,
            "case {case:?}: expected the account to still hold {kept:?}, got {held:?}"
        );
    }
}

/// Rule: the removal persists, so a later call naming a removed id reports it as an item.
///
/// This is the row the recorded wire carries at its widest: a request naming the 100 ids the
/// list admits at most, none of which names an association of the account any more.
#[tokio::test]
async fn an_already_removed_association_is_reported_as_an_item_by_every_later_call() {
    let (router, engine) = super::ec2_query::emulator();
    let fca_policy_id = create_policy(&router).await;

    let seeded: Vec<String> = (0..MAX_ASSOCIATION_IDS)
        .map(|position| {
            seed_association(
                &engine,
                &fca_policy_id,
                &format!("nat-{:017x}", position + 1),
                FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT,
            )
        })
        .collect();

    let (status, body) = disassociate(&router, &seeded).await;
    assert_eq!(
        status, 200,
        "the first call must be served, got {status} with body {body}"
    );
    let reported = reported_disassociations("the first call", &body);
    assert_eq!(
        reported, seeded,
        "the first call must report every id it removed, got {reported:?} in {body}"
    );
    assert!(
        reported_failures("the first call", &body).is_empty(),
        "the first call must report no batch item: {body}"
    );
    let held = held_associations(&engine);
    assert!(
        held.is_empty(),
        "the first call must leave no association held, got {held:?}"
    );

    // The same 100 ids again: each was already removed, so each is an item and nothing is
    // removed twice.
    let (status, body) = disassociate(&router, &seeded).await;
    assert_eq!(
        status, 200,
        "the second call must be served, got {status} with body {body}"
    );
    let reported = reported_disassociations("the second call", &body);
    assert!(
        reported.is_empty(),
        "the second call must remove nothing, got {reported:?} in {body}"
    );
    let failures = reported_failures("the second call", &body);
    let expected: Vec<(String, String, String)> =
        seeded.iter().map(|id| expected_failure(id)).collect();
    assert_eq!(
        failures, expected,
        "the second call must report every id as an already-removed association, got \
         {failures:?} in {body}"
    );
}

/// Rule: `DryRun` is answered with `DryRunOperation` and removes nothing.
#[tokio::test]
async fn a_dry_run_removes_no_association() {
    let (router, engine) = super::ec2_query::emulator();
    let fca_policy_id = create_policy(&router).await;
    let held = seed_association(
        &engine,
        &fca_policy_id,
        "nat-00000000000000001",
        FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT,
    );

    // Beside an id the account holds none under, so the flag is answered whatever the ids name.
    let mut params = indexed(
        "FcaPolicyAssociationIds",
        &[held.as_str(), absent_id(3).as_str()],
    );
    params.push(param("DryRun", "true"));
    let (status, body) = super::ec2_query::call(
        &router,
        REGION,
        "DisassociateNetworkingFlexCostAllocationPolicy",
        &params,
    )
    .await;
    assert_eq!(
        status, DRY_RUN_OPERATION_STATUS,
        "a dry run is refused with its own status, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        DRY_RUN_OPERATION,
        "a dry run carries its own code: {body}"
    );
    assert_eq!(
        error_message(&body),
        DRY_RUN_OPERATION_MESSAGE,
        "a dry run carries its own sentence: {body}"
    );

    let still_held = held_associations(&engine);
    assert_eq!(
        still_held,
        vec![held.clone()],
        "a dry run must leave the association in place, got {still_held:?}"
    );

    // And the association really is still removable, so the dry run refused nothing else.
    let (status, body) = disassociate(&router, std::slice::from_ref(&held)).await;
    assert_eq!(
        status, 200,
        "the call after the dry run must be served, got {status} with body {body}"
    );
    let reported = reported_disassociations("after the dry run", &body);
    assert_eq!(
        reported,
        vec![held],
        "the call after the dry run must remove the association, got {reported:?} in {body}"
    );
}

/// Rule: a request naming more ids than the member's `@length` admits is refused with EC2's own
/// code and the sentence that states that limit, and nothing is removed.
///
/// The bound's other side is covered by the call above that names exactly
/// [`MAX_ASSOCIATION_IDS`] ids and is served.
#[tokio::test]
async fn more_ids_than_the_published_count_are_refused_with_that_limit() {
    let (router, engine) = super::ec2_query::emulator();
    let fca_policy_id = create_policy(&router).await;
    let held = seed_association(
        &engine,
        &fca_policy_id,
        "nat-00000000000000001",
        FLEX_COST_ALLOCATION_ASSOCIATION_MODE_DIRECT,
    );

    // One id past the maximum, with the association the account really holds among them: the
    // COUNT is what is refused, whatever the ids name, so nothing of the batch runs.
    let mut ids: Vec<String> = vec![held.clone()];
    ids.extend((1..=MAX_ASSOCIATION_IDS).map(absent_id));
    assert_eq!(
        ids.len(),
        MAX_ASSOCIATION_IDS + 1,
        "the case must name one id past the published maximum, got {}",
        ids.len()
    );

    let (status, body) = disassociate(&router, &ids).await;
    assert_eq!(
        status, 400,
        "a list past its published count is refused, got {status} with body {body}"
    );
    assert_eq!(
        error_code(&body),
        INVALID_PARAMETER_VALUE,
        "the refusal carries EC2's own parameter code: {body}"
    );
    assert_eq!(
        error_message(&body),
        format!(
            "Value (list exceeds limit. Max limit: {MAX_ASSOCIATION_IDS}.) for parameter \
             FcaPolicyAssociationIds is invalid."
        ),
        "the refusal must state the limit and the parameter: {body}"
    );

    let still_held = held_associations(&engine);
    assert_eq!(
        still_held,
        vec![held],
        "a refused request must remove nothing, got {still_held:?}"
    );
}
