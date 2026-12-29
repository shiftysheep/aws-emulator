// SPDX-License-Identifier: CC0-1.0

//! The single construction of the benefit- and allocation-not-found refusals, driven end to
//! end over the wire through one call per former hand-rolled copy.
//!
//! Every assertion goes through the real request path — the shared
//! [`crate::benefit_application_lifecycle::Harness`], i.e. `MultiServiceRouter::dispatch`
//! with `awsJson1_0` bodies, `POST /` and `X-Amz-Target:
//! PartnerCentralBenefitsService.<Operation>` — except the allocation grant, which the API
//! models no operation for (`crate::benefit_allocations::granted` stands in for AWS's own
//! fulfillment workflow); what the grant RECORDED is read over the wire.
//!
//! The rule under test: every operation that resolves a benefit answers a request naming one
//! this service does not hold with the ONE refusal
//! `ComAmazonawsPartnercentralbenefitsPartnercentralbenefitsserviceState::require_benefit`
//! builds, and every operation that resolves an allocation with the ONE refusal
//! `require_allocation` builds — the rule the parent crate already holds for the catalog,
//! the application and the tagging resource — so the wire answer of every such operation
//! moves with that helper and none of them can carry its own resource kind or quote an
//! identifier other than the one the request named.
//!
//! The tables span the class rather than one call: both operations that resolve a benefit —
//! the reporting one (`GetBenefit`) and the writing one (`CreateBenefitApplication`) — and
//! the one that resolves an allocation (`GetBenefitAllocation`), each crossed with
//! identifiers spanning the forms the modelled patterns admit (`^(arn:.+|ben-[0-9a-z]{14})$`
//! and `^(arn:.+|benalloc-[0-9a-z]{14})$`,
//! `smithy_query(query="operation",operation="GetBenefit,GetBenefitAllocation")`) and — on
//! the other side of the rule — with a benefit and an allocation this store does hold.
//!
//! Each expected message is taken from the helper itself, read out of the live store, so a
//! change to what the helper builds changes what every row must answer.

use serde_json::{json, Value};
use service_com_amazonaws_partnercentralbenefits_partnercentralbenefitsservice::state::{
    service_state, ALLOCATION_RESOURCE, BENEFIT_RESOURCE,
};

use crate::benefit_allocations::granted;
use crate::benefit_application_lifecycle::{error_code, text, Harness, CATALOG, REGION};
use crate::resource_tagging::expected_arn;
use crate::service_error_rules::message_of;

/// A bare benefit id the modelled pattern admits and no catalog holds.
const UNMINTED_BENEFIT: &str = "ben-00000000000001";

/// A bare allocation id the modelled pattern admits and no catalog holds.
const UNMINTED_ALLOCATION: &str = "benalloc-00000000000001";

/// The refusal the state helper builds for the BENEFIT `identifier` in this harness's own
/// store: the one construction every benefit-bound row below must answer with, and `None`
/// when the benefit exists.
fn benefit_refusal(harness: &Harness, catalog: &str, identifier: &str) -> Option<String> {
    service_state(&**harness.engine())
        .expect("the in-memory engine carries this service's state")
        .lock()
        .require_benefit(catalog, REGION, identifier)
        .err()
        .map(|refusal| refusal.message)
}

/// The refusal the state helper builds for the ALLOCATION `identifier`: what
/// [`benefit_refusal`] is for a benefit, over the allocation lookup.
fn allocation_refusal(harness: &Harness, catalog: &str, identifier: &str) -> Option<String> {
    service_state(&**harness.engine())
        .expect("the in-memory engine carries this service's state")
        .lock()
        .require_allocation(catalog, REGION, identifier)
        .err()
        .map(|refusal| refusal.message)
}

/// One well-formed request per operation that resolves a BENEFIT, each naming `identifier`
/// through whichever member that operation binds it with.
///
/// These are exactly the two operations that resolve a benefit, so the table is the whole
/// class the single construction serves. `token_suffix` keeps every `ClientToken` distinct
/// across rows — a repeated token would make the next row a retry of the previous request
/// rather than a new one — and every token here is admitted by the modelled pattern on one
/// (`^[!-~]{1,64}$`).
fn benefit_bound_requests(identifier: &str, token_suffix: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "GetBenefit",
            json!({ "Catalog": CATALOG, "Identifier": identifier }),
        ),
        (
            "CreateBenefitApplication",
            json!({
                "Catalog": CATALOG,
                "ClientToken": format!("benefit-refusal-create-{token_suffix}"),
                "BenefitIdentifier": identifier,
                "Name": "an application the single-construction rule is asserted on",
            }),
        ),
    ]
}

/// Benefit identifiers no catalog holds, each admitted by the modelled pattern: four bare
/// ids spanning the `[0-9a-z]{14}` body, then five ARN spellings — the one this service
/// would issue for an unminted id, the same in another region and in another catalog, an
/// ARN of another service entirely (`arn:.+` admits it), and an ARN of this service naming
/// another resource TYPE.
fn unknown_benefit_identifiers() -> Vec<(&'static str, String)> {
    vec![
        ("an all-zero id", "ben-00000000000000".to_string()),
        ("digits only", UNMINTED_BENEFIT.to_string()),
        ("letters only", "ben-zzzzzzzzzzzzzz".to_string()),
        ("mixed digits and letters", "ben-9a8b7c6d5e4f3g".to_string()),
        (
            "the ARN this service would issue",
            expected_arn(CATALOG, BENEFIT_RESOURCE, UNMINTED_BENEFIT),
        ),
        (
            "an ARN of another region",
            expected_arn(CATALOG, BENEFIT_RESOURCE, UNMINTED_BENEFIT)
                .replace(REGION, "eu-west-1"),
        ),
        (
            "an ARN of another catalog",
            expected_arn("Sandbox", BENEFIT_RESOURCE, UNMINTED_BENEFIT),
        ),
        (
            "an ARN of another service",
            "arn:aws:s3:::partner-benefits".to_string(),
        ),
        (
            "an allocation ARN of this catalog",
            expected_arn(CATALOG, ALLOCATION_RESOURCE, UNMINTED_ALLOCATION),
        ),
    ]
}

/// Allocation identifiers no catalog holds, spanning the same forms the modelled
/// `BenefitAllocationIdentifier` admits.
fn unknown_allocation_identifiers() -> Vec<(&'static str, String)> {
    vec![
        ("an all-zero id", "benalloc-00000000000000".to_string()),
        ("digits only", UNMINTED_ALLOCATION.to_string()),
        ("letters only", "benalloc-zzzzzzzzzzzzzz".to_string()),
        (
            "mixed digits and letters",
            "benalloc-9a8b7c6d5e4f3g".to_string(),
        ),
        (
            "the ARN this service would issue",
            expected_arn(CATALOG, ALLOCATION_RESOURCE, UNMINTED_ALLOCATION),
        ),
        (
            "an ARN of another region",
            expected_arn(CATALOG, ALLOCATION_RESOURCE, UNMINTED_ALLOCATION)
                .replace(REGION, "eu-west-1"),
        ),
        (
            "an ARN of another catalog",
            expected_arn("Sandbox", ALLOCATION_RESOURCE, UNMINTED_ALLOCATION),
        ),
        (
            "an ARN of another service",
            "arn:aws:s3:::partner-allocations".to_string(),
        ),
        (
            "a benefit ARN of this catalog",
            expected_arn(CATALOG, BENEFIT_RESOURCE, UNMINTED_BENEFIT),
        ),
    ]
}

/// One refused call: the status, the error code, and the message the state helper built.
async fn assert_refused(
    harness: &Harness,
    case: &str,
    operation: &str,
    body: &Value,
    identifier: &str,
    expected: &str,
) {
    let (status, response) = harness.call(operation, body).await;
    assert_eq!(
        status, 404,
        "case {case:?} on {operation}: expected 404, got {status} with {response:?}"
    );
    assert_eq!(
        error_code(&response),
        "ResourceNotFoundException",
        "case {case:?} on {operation}: expected ResourceNotFoundException, got {response:?}"
    );
    let message = message_of(&response).unwrap_or_else(|| {
        panic!("case {case:?} on {operation}: the answer carries no message: {response:?}")
    });
    assert_eq!(
        message, expected,
        "case {case:?} on {operation}: expected the helper's refusal {expected:?}, got \
         {message:?}"
    );
    assert!(
        message.contains(&format!("`{identifier}`")),
        "case {case:?} on {operation}: the message must quote the identifier the request \
         named, got {message:?}"
    );
}

/// Every operation that resolves a benefit answers an identifier this store does not hold
/// with exactly the refusal the state helper builds — the two former inline copies included.
#[tokio::test]
async fn every_benefit_lookup_answers_the_refusal_the_one_helper_builds() {
    let harness = Harness::new();
    for (index, (case, identifier)) in unknown_benefit_identifiers().into_iter().enumerate() {
        let expected = benefit_refusal(&harness, CATALOG, &identifier).unwrap_or_else(|| {
            panic!("case {case:?}: the helper must refuse the unknown identifier {identifier:?}")
        });
        for (operation, body) in &benefit_bound_requests(&identifier, &index.to_string()) {
            assert_refused(&harness, case, operation, body, &identifier, &expected).await;
        }
    }
}

/// The allocation side of the same rule: `GetBenefitAllocation` answers an identifier this
/// store does not hold with exactly the refusal the state helper builds.
#[tokio::test]
async fn the_allocation_lookup_answers_the_refusal_the_one_helper_builds() {
    let harness = Harness::new();
    for (case, identifier) in unknown_allocation_identifiers() {
        let expected = allocation_refusal(&harness, CATALOG, &identifier).unwrap_or_else(|| {
            panic!("case {case:?}: the helper must refuse the unknown identifier {identifier:?}")
        });
        let body = json!({ "Catalog": CATALOG, "Identifier": identifier });
        assert_refused(
            &harness,
            case,
            "GetBenefitAllocation",
            &body,
            &identifier,
            &expected,
        )
        .await;
    }
}

/// The other side of the rule: for a benefit and an allocation this store HOLDS the helpers
/// build no refusal, and every operation in the tables gets past the lookup and answers 200
/// — in both identifier forms the modelled patterns admit.
#[tokio::test]
async fn a_record_the_store_holds_is_refused_by_no_operation() {
    let harness = Harness::new();
    let benefit = harness.active_benefit_of(CATALOG).await;
    let benefit_id = text("seed", &benefit, "Id");
    let allocation_id = granted(
        &harness,
        CATALOG,
        &benefit_id,
        None,
        "an allocation the single-construction rule is asserted on",
    );

    let benefit_forms = [
        ("the stored benefit by its bare id", benefit_id.clone()),
        (
            "the stored benefit by its ARN",
            expected_arn(CATALOG, BENEFIT_RESOURCE, &benefit_id),
        ),
    ];
    for (index, (case, identifier)) in benefit_forms.into_iter().enumerate() {
        let refusal = benefit_refusal(&harness, CATALOG, &identifier);
        assert!(
            refusal.is_none(),
            "case {case:?}: the helper must not refuse a benefit this store holds, got \
             {refusal:?}"
        );
        for (operation, body) in &benefit_bound_requests(&identifier, &format!("held-{index}")) {
            let (status, response) = harness.call(operation, body).await;
            assert_eq!(
                status, 200,
                "case {case:?} on {operation}: expected 200, got {status} with {response:?}"
            );
        }
    }

    let allocation_forms = [
        ("the stored allocation by its bare id", allocation_id.clone()),
        (
            "the stored allocation by its ARN",
            expected_arn(CATALOG, ALLOCATION_RESOURCE, &allocation_id),
        ),
    ];
    for (case, identifier) in allocation_forms {
        let refusal = allocation_refusal(&harness, CATALOG, &identifier);
        assert!(
            refusal.is_none(),
            "case {case:?}: the helper must not refuse an allocation this store holds, got \
             {refusal:?}"
        );
        let (status, response) = harness
            .call(
                "GetBenefitAllocation",
                &json!({ "Catalog": CATALOG, "Identifier": identifier }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected 200, got {status} with {response:?}"
        );
    }
}
