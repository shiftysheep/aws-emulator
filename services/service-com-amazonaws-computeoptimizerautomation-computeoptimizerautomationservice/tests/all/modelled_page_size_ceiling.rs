// SPDX-License-Identifier: CC0-1.0

//! The largest and smallest page each paginated listing of this service admits.
//!
//! The rule: the page sizes a listing accepts are exactly the ones its OWN
//! `maxResults` member's `@range` declares — a request inside that range is
//! served, and one outside it is refused with HTTP 400
//! `InvalidParameterValueException` whose validation report names THAT member's
//! bound. So a bound a sibling listing's member carries binds nothing here: this
//! service declares `range(min: 1, max: 1000)` on three of its listings
//! (`ListAccounts` and the two organization-wide ones) and
//! `range(min: 1, max: 100)` on every other, and the 1,000-item page is served
//! only where the model declares it.
//!
//! Each row's ceiling is READ FROM THE MODEL the crate ships rather than written
//! out here, so a row cannot assert a bound the member does not carry, and the
//! sizes every row is driven at span both published maxima (100 and 1,000), one
//! past each of them, the published minimum (1) and one below it (0).
//!
//! Every case drives the service the way a client does — an awsJson1_0 `POST /`
//! through the same [`MultiServiceRouter`](smithy_server_runtime::MultiServiceRouter)
//! the emulator binary mounts — over the census of paginated listings
//! [`crate::shared_page_walk`] owns, which [`crate::paginated_operation_census`]
//! pins to the model's own `@paginated` operations. How a page is SIZED inside
//! the range is [`crate::page_size_rule`]'s subject; this suite is about which
//! sizes each member admits at all.

use serde_json::{json, Value};
use service_com_amazonaws_computeoptimizerautomation_computeoptimizerautomationservice::state;

use crate::account_association::seed_enrollment;
use crate::automation_rule_lifecycle::{call, call_ok, emulator_with_engine, error_code};
use crate::error_payloads::{constraint_report, error_message};
use crate::gated_operation_census::MODEL;
use crate::shared_page_walk::{emulator_with_a_fixture, items_of, listings, member_account_ids};

/// The page sizes every listing is driven at: one below the minimum every
/// `maxResults` member of this service declares, that minimum, both maxima the
/// service declares, and one past each of them.
const ASKED: [i32; 6] = [0, 1, 100, 101, 1_000, 1_001];

/// The two `@range` maxima this service's `maxResults` members carry, in
/// ascending order — the precondition that keeps the table below from asserting
/// one bound eleven times over.
const DECLARED_CEILINGS: [i64; 2] = [100, 1_000];

/// How many member accounts the second case enrolls: more than the shared
/// default page, so a listing whose member admits a larger page has more than
/// one default page of items to serve on it.
const ACCOUNTS_PAST_THE_SHARED_DEFAULT: usize = 120;

/// This service's model, parsed once per case.
fn parsed_model() -> Value {
    serde_json::from_str(MODEL).expect("this service's model parses as JSON")
}

/// The `@range` minimum and maximum `operation`'s own `maxResults` member
/// carries, read out of the shipped model: the statement of which page sizes the
/// protocol boundary admits for that operation.
fn modelled_max_results_range(model: &Value, operation: &str) -> (i64, i64) {
    let shapes = model["shapes"]
        .as_object()
        .expect("a Smithy model declares shapes");
    let (_, operation_shape) = shapes
        .iter()
        .find(|(id, _)| id.split('#').nth(1) == Some(operation))
        .unwrap_or_else(|| panic!("case {operation:?}: the model declares this operation"));
    let input = operation_shape["input"]["target"]
        .as_str()
        .unwrap_or_else(|| panic!("case {operation:?}: this operation declares an input shape"));
    let range = &shapes[input]["members"]["maxResults"]["traits"]["smithy.api#range"];
    let min = range["min"].as_i64().unwrap_or_else(|| {
        panic!("case {operation:?}: its maxResults member declares a range minimum, got {range}")
    });
    let max = range["max"].as_i64().unwrap_or_else(|| {
        panic!("case {operation:?}: its maxResults member declares a range maximum, got {range}")
    });
    (min, max)
}

/// The validation report the protocol boundary answers a `maxResults` outside
/// its member's range with, worded through the ONE copy of this service's
/// validation wording the suites of this binary assert against
/// ([`constraint_report`]).
fn max_results_report(bound_requirement: &str) -> String {
    constraint_report("maxResults", bound_requirement)
}

/// Every paginated listing admits exactly the page sizes its own member's
/// `@range` declares, and refuses every other naming that member's bound —
/// never a bound another listing's member carries.
#[tokio::test]
async fn every_listing_admits_the_page_sizes_its_own_member_declares() {
    let (router, event_id) = emulator_with_a_fixture().await;
    let model = parsed_model();
    let mut ceilings: Vec<i64> = Vec::new();

    for listing in listings(&event_id) {
        let operation = listing.operation;
        let (min, max) = modelled_max_results_range(&model, operation);
        ceilings.push(max);

        for asked in ASKED {
            let case = format!("{operation}/maxResults={asked}");
            let mut request = listing.request.clone();
            request["maxResults"] = json!(asked);
            let (status, body) = call(&router, operation, &request).await;
            let asked_wide = i64::from(asked);

            if asked_wide < min || asked_wide > max {
                let expected = max_results_report(&if asked_wide < min {
                    format!("Member must have value greater than or equal to {min}")
                } else {
                    format!("Member must have value less than or equal to {max}")
                });
                assert_eq!(
                    status, 400,
                    "case {case:?}: a page size outside this member's range of {min}-{max} is \
                     refused, got {status} and {body}"
                );
                assert_eq!(
                    error_code(&body),
                    "InvalidParameterValueException",
                    "case {case:?}: expected error code InvalidParameterValueException, got {body}"
                );
                assert_eq!(
                    error_message(&body),
                    expected,
                    "case {case:?}: the report names this member's own bound, got {:?}",
                    error_message(&body)
                );
            } else {
                assert_eq!(
                    status, 200,
                    "case {case:?}: a page size inside this member's range of {min}-{max} is \
                     served, got {status} and {body}"
                );
                let served = items_of(&body, listing.items).len();
                let admitted =
                    usize::try_from(asked).expect("an admitted page size is a positive count");
                assert!(
                    served <= admitted,
                    "case {case:?}: a page holds at most maxResults items, got {served}"
                );
            }
        }
    }

    ceilings.sort_unstable();
    ceilings.dedup();
    assert_eq!(
        ceilings,
        DECLARED_CEILINGS.to_vec(),
        "case \"ceilings\": the model must declare both of this service's maxResults maxima, so \
         the cases above are not one bound asserted eleven times, got {ceilings:?}"
    );
}

/// The larger ceiling is carried by members, not by the service: where the model
/// declares `range(min: 1, max: 1000)` the listing really serves more items on
/// one page than the shared default holds, and where it declares a maximum of
/// 100 the very same request is refused naming 100.
#[tokio::test]
async fn a_thousand_item_page_is_served_only_where_a_member_carries_that_ceiling() {
    let (router, engine) = emulator_with_engine();
    let members = member_account_ids(ACCOUNTS_PAST_THE_SHARED_DEFAULT);
    for account_id in &members {
        seed_enrollment(
            &engine,
            account_id,
            state::ENROLLED_STATUS,
            None,
            Some(state::ORGANIZATION_RULE_MODE_ANY_ALLOWED),
        );
    }
    let shared_default = usize::try_from(state::DEFAULT_MAX_RESULTS)
        .expect("the shared default page size is a positive count");

    // `ListAccountsRequest$maxResults` carries the larger maximum, so the whole
    // enrollment — more than one default page of it — is served at once.
    let case = "ListAccounts";
    let page = call_ok(&router, case, &json!({"maxResults": 1_000}), case).await;
    let served = items_of(&page, "accounts").len();
    assert!(
        served >= members.len() && served > shared_default,
        "case {case:?}: a listing whose member admits 1000 serves every enrolled account on one \
         page, expected at least {} and more than {shared_default}, got {served}",
        members.len()
    );
    assert!(
        page.get("nextToken").and_then(Value::as_str).is_none(),
        "case {case:?}: nothing remains after a page that served every account, got {page}"
    );

    // The same size against a member carrying the smaller maximum is refused by
    // THAT member's bound.
    let case = "ListRecommendedActions";
    let (status, body) = call(&router, case, &json!({"maxResults": 1_000})).await;
    assert_eq!(
        status, 400,
        "case {case:?}: a member bounded at 100 refuses a page of 1000, got {status} and {body}"
    );
    assert_eq!(
        error_message(&body),
        max_results_report("Member must have value less than or equal to 100"),
        "case {case:?}: the report names the bound this member carries, got {:?}",
        error_message(&body)
    );
}
