// SPDX-License-Identifier: CC0-1.0

//! Which operations of this service the pagination rules written once in `state` govern.
//!
//! THE RULE UNDER TEST: the set an operation belongs to is decided by the model, not by a
//! reading of the code — every operation this service's model marks `@paginated` (each
//! with `maxResults` as its `pageSize` and `nextToken` as both its input and its output
//! token) is governed by this service's pagination rules, written once in `state`:
//! `state::PAGINATED_OPERATIONS` is that set written down once, and it is checked here
//! against the shipped model — anything the model pages and the set omits is an operation a
//! change to a shared pagination helper would silently reach.
//!
//! An operation of the set either PAGES, so a request that asks for no `maxResults` is
//! served as many items as the member's `@range` allows and one that asks for a page size is
//! served pages of at most that many items which, walked to the end, report the whole list
//! exactly once and in the same order; or it is one of the few whose modelled pagination is
//! INERT (`state::UNPAGED_OPERATIONS`), which reports its whole list on every call whatever
//! `maxResults` asks for, hands out no `nextToken` and reads none.
//!
//! The same set governs the one wording and code a `nextToken` the service could not have
//! issued is refused with, which the cases below drive from the census too — for the
//! operations that serve pages at all.
//!
//! The cases span the set: every operation the model marks `@paginated`, each over the
//! page sizes 1, 2, its own list's length and the `@range` maximum, with the member each
//! one's pages carry taken from the model's own `@paginated` trait rather than typed in
//! here.
//!
//! Every case drives the emulator through the same `MultiServiceRouter::dispatch` the
//! router serves on a socket, so what these tests observe is what an SDK observes:
//! `awsJson1_0`, `POST /`, `X-Amz-Target: ArcRegionSwitch.<Operation>`.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use serde_json::{json, Value};
use service_com_amazonaws_arcregionswitch_arcregionswitch::state;

use crate::route53_health_checks::{health_check_step, record_sets};
use crate::switch_support::{
    create_plan, plan_request, role_arn, start_execution, unperformable_step, workflow_of,
    Emulator,
};

/// The Smithy model this crate is generated from — the authority on which operations page.
/// Carried into the test binary at compile time, so nothing here reads the host at run
/// time and the suite cannot miss the model it is checking against.
const MODEL: &str =
    include_str!("../../smithy-model/com-amazonaws-arcregionswitch-arcregionswitch.json");

/// The largest page every `maxResults` member of this service allows (`MaxResults` and its
/// per-operation siblings are all `@range(1..100)`).
const MAX_PAGE_SIZE: usize = 100;

/// The two Regions every plan of this suite covers; the first is the Region the requests
/// are scoped to.
const REGIONS: [&str; 2] = ["us-east-1", "us-west-2"];

/// Every operation the shipped model marks `@paginated`, mapped to the output member its
/// pages carry — read out of the model, so the test's idea of what pages is the model's.
fn paginated_in_model() -> BTreeMap<String, String> {
    let model: Value = serde_json::from_str(MODEL).expect("the Smithy model parses");
    let shapes = model["shapes"]
        .as_object()
        .expect("the Smithy model declares shapes");
    let mut paginated = BTreeMap::new();
    for (shape_id, shape) in shapes {
        if shape["type"] != json!("operation") {
            continue;
        }
        let Some(trait_value) = shape["traits"].get("smithy.api#paginated") else {
            continue;
        };
        let operation = shape_id.rsplit('#').next().unwrap_or(shape_id).to_string();
        // The premise both shared helpers rest on: the page size travels in `maxResults`
        // and the position in `nextToken`, in and out.
        for (member, expected) in [
            ("pageSize", "maxResults"),
            ("inputToken", "nextToken"),
            ("outputToken", "nextToken"),
        ] {
            let actual = trait_value[member].as_str().unwrap_or_default();
            assert_eq!(
                actual, expected,
                "case {operation:?}: expected the paginated trait's {member} to be \
                 {expected:?}, got {actual:?}"
            );
        }
        let items = trait_value["items"]
            .as_str()
            .unwrap_or_else(|| panic!("case {operation:?}: the paginated trait names no items"))
            .to_string();
        paginated.insert(operation, items);
    }
    paginated
}

/// The plans and the execution every paginated read of this service needs to reach a list
/// of its own with more than one item on it.
struct Fixture {
    /// The plan the per-plan reads address: two steps nothing can perform, two health
    /// checked records, and an execution role the account does not hold.
    plan_arn: String,
    /// The last of two finished executions of that plan, so the execution listing reports
    /// more than one item and this one's own timeline can be read back.
    execution_id: String,
}

/// Create two plans, run two executions of the first of them to their end, and answer what
/// the requests below address.
///
/// The plan's execution role is never created, so the account cannot act as it: that is
/// what gives the quota-warning listing and the plan evaluation warnings to report.
async fn fixture(emulator: &Emulator) -> Fixture {
    let role = role_arn("ArcRegionSwitchRole");
    let plan_arn = create_plan(
        emulator,
        "the addressed plan",
        &plan_request(
            "census-addressed",
            REGIONS,
            &role,
            json!([
                // Two steps that drive a routing control this emulator does not run: the
                // execution they are planned for ends on its own, freeing the plan for the
                // next one, and each of them configures only one of the plan's Regions,
                // which is what the plan evaluation warns about.
                workflow_of(
                    "activate",
                    vec![unperformable_step("shift"), unperformable_step("confirm")],
                ),
                // Two health-checked records in each of the plan's two Regions.
                workflow_of(
                    "deactivate",
                    vec![
                        health_check_step(
                            "health-alpha",
                            "Zalpha",
                            "alpha.example.com",
                            record_sets(&REGIONS),
                        ),
                        health_check_step(
                            "health-beta",
                            "Zbeta",
                            "beta.example.com",
                            record_sets(&REGIONS),
                        ),
                    ],
                ),
            ]),
        ),
    )
    .await;
    // A second plan, so the account-wide listings report more than one of them.
    create_plan(
        emulator,
        "a second plan",
        &plan_request(
            "census-second",
            REGIONS,
            &role,
            json!([workflow_of("activate", vec![unperformable_step("shift")])]),
        ),
    )
    .await;

    let mut execution_id = String::new();
    for round in ["the first execution", "the second execution"] {
        execution_id = start_execution(emulator, round, &plan_arn, "us-west-2").await;
        // The step cannot be performed, so the clock ends this execution — which is what
        // frees the plan for the next one. `settle_ahead` applies what the clock WOULD owe
        // at a later instant, so nothing here waits for a duration to pass.
        emulator.settle_ahead(state::EXECUTION_START_SPAN + Duration::from_secs(1));
    }

    Fixture {
        plan_arn,
        execution_id,
    }
}

/// The request each operation of the census is driven with, and the members of its items
/// that every read of the SAME state answers differently.
///
/// Only the request is written per operation — what the response carries comes from the
/// model. `ListServiceQuotaWarnings` performs its checks as the read runs, so the instants
/// a warning reports are the reading call's own and are left out of the comparison between
/// one walk and another.
fn requests(fixture: &Fixture) -> BTreeMap<&'static str, (Value, &'static [&'static str])> {
    let plan_arn = &fixture.plan_arn;
    let execution_id = &fixture.execution_id;
    BTreeMap::from([
        ("ListPlans", (json!({}), &[][..])),
        ("ListPlansInRegion", (json!({}), &[][..])),
        (
            "ListPlanExecutions",
            (json!({"planArn": plan_arn}), &[][..]),
        ),
        (
            "ListPlanExecutionEvents",
            (
                json!({"planArn": plan_arn, "executionId": execution_id}),
                &[][..],
            ),
        ),
        (
            "GetPlanExecution",
            (
                json!({"planArn": plan_arn, "executionId": execution_id}),
                &[][..],
            ),
        ),
        (
            "GetPlanEvaluationStatus",
            (json!({"planArn": plan_arn}), &[][..]),
        ),
        (
            "ListServiceQuotaWarnings",
            (json!({}), &["lastCheckedAt", "warningCreatedAt"][..]),
        ),
        ("ListRoute53HealthChecks", (json!({"arn": plan_arn}), &[][..])),
        (
            "ListRoute53HealthChecksInRegion",
            (json!({"arn": plan_arn}), &[][..]),
        ),
    ])
}

/// One item without the members a later read of the same state answers differently, so two
/// walks over one list can be compared item by item.
fn stable(item: &Value, volatile: &[&str]) -> Value {
    let mut item = item.clone();
    if let Some(members) = item.as_object_mut() {
        for name in volatile {
            members.remove(*name);
        }
    }
    item
}

/// Call one operation and answer the items of the page it served, beside the `nextToken`
/// it handed out.
async fn page(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    member: &str,
    request: &Value,
    volatile: &[&str],
) -> (Vec<Value>, Option<String>) {
    let (status, body) = emulator.call(operation, request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected 200, got {status} with {body}"
    );
    let items = body[member]
        .as_array()
        .map(|items| items.iter().map(|item| stable(item, volatile)).collect())
        .unwrap_or_else(|| panic!("case {case:?}: expected the member {member:?} in {body}"));
    (items, body["nextToken"].as_str().map(str::to_string))
}

/// RULE: the set the shared pagination rules govern is the set the model marks
/// `@paginated`, and `state::PAGINATED_OPERATIONS` is that set — no operation the model
/// pages is left out of it, and nothing it names is an operation that does not page.
#[test]
fn the_census_names_every_operation_the_model_pages() {
    let model = paginated_in_model();
    let in_model: BTreeSet<&str> = model.keys().map(String::as_str).collect();
    let census: BTreeSet<&str> = state::PAGINATED_OPERATIONS.iter().copied().collect();
    assert_eq!(
        census, in_model,
        "case \"the census against the model\": expected the operations the model marks \
         @paginated {in_model:?}, got the census {census:?}"
    );
    // The operations whose modelled pagination is inert are drawn FROM that set: one of them
    // the census did not name would be an operation no rule here governs.
    let unpaged: BTreeSet<&str> = state::UNPAGED_OPERATIONS.iter().copied().collect();
    assert!(
        unpaged.is_subset(&census),
        "case \"the unpaged operations\": expected every one of {unpaged:?} among the census \
         {census:?}"
    );
}

/// The operations of the census that serve PAGES, which is the census less the ones whose
/// modelled pagination is inert.
fn paged_operations() -> BTreeSet<&'static str> {
    state::PAGINATED_OPERATIONS
        .iter()
        .copied()
        .filter(|operation| !state::UNPAGED_OPERATIONS.contains(operation))
        .collect()
}

/// RULE: every operation of that set which serves pages also renders this service's one
/// refusal for a `nextToken` it could not have issued — the second rule the set governs,
/// reached from the same census rather than from a list of handlers.
#[tokio::test]
async fn every_operation_the_census_names_refuses_an_unissued_token_in_one_wording() {
    let emulator = Emulator::with_identity();
    let fixture = fixture(&emulator).await;
    let paged = paged_operations();

    for (operation, (request, _)) in &requests(&fixture) {
        if !paged.contains(operation) {
            continue;
        }
        // Two values no page of any of these lists handed out: one of another form
        // entirely, and a position past the end of every list the fixture holds.
        for token in ["forged-page-token-never-issued", "99999"] {
            let case = format!("{operation} with the token {token:?}");
            let mut refused = request.clone();
            refused["nextToken"] = json!(token);
            let (status, body) = emulator.call(operation, &refused).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected 400, got {status} with {body}"
            );
            let code = body["__type"]
                .as_str()
                .unwrap_or_default()
                .rsplit('#')
                .next()
                .unwrap_or_default()
                .to_string();
            assert_eq!(
                code, "ValidationException",
                "case {case:?}: expected the code a page marker nothing can be resumed from \
                 is refused under, got {body}"
            );
            // The wording is written here as a literal, so the test pins it rather than
            // reading it back out of the code under test.
            let expected = format!("Failed to decrypt or deserialize the token: {token}");
            let message = body["message"].as_str().unwrap_or_default();
            assert_eq!(
                message, expected,
                "case {case:?}: expected the message {expected:?}, got {message:?}"
            );
        }
    }
}

/// RULE: an operation of the census whose modelled pagination is inert reports its WHOLE
/// list on every call — whatever `maxResults` asks for, and whatever `nextToken` a request
/// carries — and hands out no token of its own.
#[tokio::test]
async fn an_operation_whose_pagination_is_inert_reports_its_whole_list() {
    let model = paginated_in_model();
    let emulator = Emulator::with_identity();
    let fixture = fixture(&emulator).await;
    let addressed = requests(&fixture);

    for operation in state::UNPAGED_OPERATIONS {
        let (request, volatile) = addressed
            .get(operation)
            .unwrap_or_else(|| panic!("case {operation:?}: the census drives this operation"));
        let member = model
            .get(operation)
            .unwrap_or_else(|| panic!("case {operation:?}: the model pages this operation"));
        let case = format!("{operation} with no maxResults");
        let (whole, token) = page(&emulator, &case, operation, member, request, volatile).await;
        assert!(
            token.is_none(),
            "case {case:?}: expected no token from an operation that serves no page, got \
             {token:?}"
        );
        assert!(
            whole.len() > 1,
            "case {case:?}: expected the fixture to give this operation more than one item, \
             got {whole:?}"
        );

        // Every page size the member's range allows, and a marker no page of anything ever
        // handed out: each answers the same whole list and no token.
        for page_size in [1, 2, whole.len(), MAX_PAGE_SIZE] {
            let case = format!("{operation} with maxResults {page_size}");
            let mut asked = request.clone();
            asked["maxResults"] = json!(page_size);
            let (items, token) = page(&emulator, &case, operation, member, &asked, volatile).await;
            assert_eq!(
                items, whole,
                "case {case:?}: expected the whole list, got {items:?}"
            );
            assert!(
                token.is_none(),
                "case {case:?}: expected no token, got {token:?}"
            );
        }
        let case = format!("{operation} with a token nothing issued");
        let mut asked = request.clone();
        asked["nextToken"] = json!("forged-page-token-never-issued");
        let (items, token) = page(&emulator, &case, operation, member, &asked, volatile).await;
        assert_eq!(
            items, whole,
            "case {case:?}: expected the same whole list as the call with no token, got \
             {items:?}"
        );
        assert!(
            token.is_none(),
            "case {case:?}: expected no token, got {token:?}"
        );
    }
}

/// RULE: every operation of that set serves this service's one page-size rule — an absent
/// `maxResults` asks for as many items as the member's `@range` allows, and any page size
/// the range allows walks the whole list exactly once, in the same order, a page of at most
/// that many items at a time.
#[tokio::test]
async fn every_operation_the_census_names_pages_by_the_shared_rule() {
    let model = paginated_in_model();
    let emulator = Emulator::with_identity();
    let fixture = fixture(&emulator).await;
    let addressed = requests(&fixture);

    // Every operation of the census is driven here, and nothing else is: a case keyed to
    // an operation the census does not name would prove nothing about the rule.
    let census: BTreeSet<&str> = state::PAGINATED_OPERATIONS.iter().copied().collect();
    let driven: BTreeSet<&str> = addressed.keys().copied().collect();
    assert_eq!(
        driven, census,
        "case \"the operations driven\": expected a request for every operation of the \
         census {census:?}, got {driven:?}"
    );

    for (operation, (request, volatile)) in &addressed {
        if !paged_operations().contains(operation) {
            continue;
        }
        let member = model
            .get(*operation)
            .unwrap_or_else(|| panic!("case {operation:?}: the model pages this operation"));

        // An absent `maxResults` asks for as many as the range allows, so the whole list
        // arrives on one page and no token is handed out.
        let case = format!("{operation} with no maxResults");
        let (whole, token) = page(&emulator, &case, operation, member, request, volatile).await;
        assert!(
            token.is_none(),
            "case {case:?}: expected no token when the whole list fits on one page, got \
             {token:?}"
        );
        // Every list the fixture builds holds more than one item, so a one-item page is a
        // page of the list rather than the list itself.
        assert!(
            whole.len() > 1 && whole.len() <= MAX_PAGE_SIZE,
            "case {case:?}: expected the fixture to give this operation 2..={MAX_PAGE_SIZE} \
             items to page over, got {whole:?}"
        );

        for page_size in [1, 2, whole.len(), MAX_PAGE_SIZE] {
            let case = format!("{operation} with maxResults {page_size}");
            let mut walked: Vec<Value> = Vec::new();
            let mut token: Option<String> = None;
            let mut pages = 0_usize;
            loop {
                let mut paged = request.clone();
                paged["maxResults"] = json!(page_size);
                if let Some(token) = &token {
                    paged["nextToken"] = json!(token);
                }
                let (items, next) =
                    page(&emulator, &case, operation, member, &paged, volatile).await;
                assert!(
                    !items.is_empty() && items.len() <= page_size,
                    "case {case:?}: expected 1..={page_size} items on a page, got {items:?}"
                );
                walked.extend(items);
                pages += 1;
                token = next;
                if token.is_none() {
                    break;
                }
                assert!(
                    pages <= whole.len(),
                    "case {case:?}: paging did not end after {pages} pages, it is still \
                     handing out {token:?}"
                );
            }
            assert_eq!(
                walked, whole,
                "case {case:?}: expected the walk to report the whole list in order, got \
                 {walked:?}"
            );
            assert_eq!(
                pages,
                whole.len().div_ceil(page_size),
                "case {case:?}: expected {} pages for {} items, got {pages}",
                whole.len().div_ceil(page_size),
                whole.len()
            );
        }
    }
}
