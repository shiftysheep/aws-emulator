// SPDX-License-Identifier: CC0-1.0

//! The page size a paginated read of this service falls back to when a request
//! names no `maxResults`, over HTTP through the same `MultiServiceRouter` the
//! emulator serves with.
//!
//! The rule is about ALL SEVEN paginated reads rather than one of them:
//! **`crate::state::DEFAULT_PAGE_SIZE` is a page size every paginated read of
//! this service accepts — it lies inside each operation's own modelled
//! `maxResults` range, whose published bounds are themselves accepted and whose
//! neighbours just outside are refused — and a read that names no `maxResults`
//! serves exactly the page that value names.**
//!
//! So each table below has one row per paginated read, and the rows differ
//! along the modelled maximum (the three distinct ones the model declares), the
//! shape of the read (a whole-catalog list, a sub-resource list taken under a
//! parent, and a list taken under an AWS resource ARN) and the account- or
//! organization-level view it belongs to.
//!
//! The ranges stated in [`PaginatedRead::max_results_max`] are written out by
//! hand; their source is each operation's own `maxResults` member in the
//! model —
//! `smithy_query(query="shape",shape="ListChecksRequest,ListRecommendationsRequest,ListRecommendationResourcesRequest,ListRecommendationsForResourceRequest,ListOrganizationRecommendationsRequest,ListOrganizationRecommendationAccountsRequest,ListOrganizationRecommendationResourcesRequest",model_path="services/service-com-amazonaws-trustedadvisor-trustedadvisor/smithy-model/com-amazonaws-trustedadvisor-trustedadvisor.json")`
//! — which declares `@range(1, 200)` on five of the seven, `@range(1, 600)` on
//! `ListRecommendationsForResource` and `@range(1, 5000)` on
//! `ListRecommendationResources`. Every range starts at 1.
//!
//! Every call is made as an account whose support plan includes the Trusted
//! Advisor API; the gate ahead of every handler is pinned in
//! `tests/all/support_level_gate.rs`.

use std::collections::BTreeMap;

use serde_json::Value;
use service_com_amazonaws_trustedadvisor_trustedadvisor::state::{
    service_state, ResourceEntry, SupportPlan, DEFAULT_PAGE_SIZE, EXCLUSION_INCLUDED,
    RESOURCE_STATUS_ERROR,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::organization_recommendation_lifecycle::organization_recommendation_arn;
use crate::recommendation_loop::{
    call, emulator_on_plan, error_code, field_of_each, label, recommendation_arn, resource_arn,
};

/// A seeded check whose recommendation is prioritized, so the organization
/// reads report it too, and which carries resources of its own. Source: the
/// `SEED` table in `src/state.rs`.
const CHECK: &str = "low-utilization-ec2-instances";

/// The seeded recommendation-resource ids of [`CHECK`] (the ids its resource
/// ARNs end in, not the AWS resource ids they flag). Source: the `SEED` table in
/// `src/state.rs`.
const SEEDED_RESOURCE_IDS: &[&str] = &["res-ec2-0001", "res-ec2-0002", "res-ec2-0003"];

/// One seeded AWS resource of [`CHECK`], as `ListRecommendationsForResource`
/// addresses it. Source: the `SEED` table in `src/state.rs` and the
/// per-resource-type ARN forms in `state::aws_resource_arn`.
fn aws_resource_arn() -> String {
    format!(
        "arn:aws:ec2:us-east-1:{}:instance/i-0abc1de23f4567890",
        engine::EMULATOR_ACCOUNT_ID
    )
}

/// One paginated read of this service: its operation name, its modelled URI
/// over the seeded store, the response list it reports, and the inclusive
/// maximum its `maxResults` models (every range's minimum is 1).
struct PaginatedRead {
    operation: &'static str,
    path: String,
    list: &'static str,
    max_results_max: i64,
}

/// Every paginated read of this service — the seven handlers that take
/// `DEFAULT_PAGE_SIZE` when a request names no `maxResults`.
fn paginated_reads() -> Vec<PaginatedRead> {
    let recommendation = label(&recommendation_arn(CHECK));
    let organization_recommendation = label(&organization_recommendation_arn(CHECK));
    vec![
        PaginatedRead {
            operation: "ListChecks",
            path: "/v1/checks".to_string(),
            list: "checkSummaries",
            max_results_max: 200,
        },
        PaginatedRead {
            operation: "ListRecommendations",
            path: "/v1/recommendations".to_string(),
            list: "recommendationSummaries",
            max_results_max: 200,
        },
        PaginatedRead {
            operation: "ListRecommendationResources",
            path: format!("/v1/recommendations/{recommendation}/resources"),
            list: "recommendationResourceSummaries",
            max_results_max: 5000,
        },
        PaginatedRead {
            operation: "ListRecommendationsForResource",
            path: format!(
                "/v1/recommendations-for-resource/{}",
                label(&aws_resource_arn())
            ),
            list: "recommendationForResourceSummaries",
            max_results_max: 600,
        },
        PaginatedRead {
            operation: "ListOrganizationRecommendations",
            path: "/v1/organization-recommendations".to_string(),
            list: "organizationRecommendationSummaries",
            max_results_max: 200,
        },
        PaginatedRead {
            operation: "ListOrganizationRecommendationAccounts",
            path: format!("/v1/organization-recommendations/{organization_recommendation}/accounts"),
            list: "accountRecommendationLifecycleSummaries",
            max_results_max: 200,
        },
        PaginatedRead {
            operation: "ListOrganizationRecommendationResources",
            path: format!(
                "/v1/organization-recommendations/{organization_recommendation}/resources"
            ),
            list: "organizationRecommendationResourceSummaries",
            max_results_max: 200,
        },
    ]
}

/// The body one read answers, asserting 200 and the presence of `list` first.
async fn page(router: &MultiServiceRouter, case: &str, path: &str, list: &str) -> Value {
    let (status, body) = call(router, "GET", path, None).await;
    assert_eq!(
        status, 200,
        "case {case}: expected 200, got {status} with {body}"
    );
    assert!(
        body[list].is_array(),
        "case {case}: expected the list {list}, got {body}"
    );
    body
}

/// Assert two sequences of ARNs are the same one, reporting the first entry
/// they disagree on rather than both sequences in full.
fn assert_same_arns(case: &str, actual: &[String], expected: &[String]) {
    assert_eq!(
        actual.len(),
        expected.len(),
        "case {case}: expected {} entries, got {}",
        expected.len(),
        actual.len()
    );
    let divergence = actual
        .iter()
        .zip(expected.iter())
        .position(|(got, want)| got != want);
    assert!(
        divergence.is_none(),
        "case {case}: expected {:?} at index {:?}, got {:?}",
        divergence.map(|index| &expected[index]),
        divergence,
        divergence.map(|index| &actual[index])
    );
}

/// `DEFAULT_PAGE_SIZE` as the wire's `maxResults` is — a modelled `Integer`.
fn default_page_size() -> i64 {
    i64::try_from(DEFAULT_PAGE_SIZE).expect("the default page size is a modelled Integer")
}

#[tokio::test]
async fn the_default_page_size_is_inside_every_modelled_max_results_range() {
    let (router, _engine) = emulator_on_plan(SupportPlan::Business);
    let default = default_page_size();

    for read in paginated_reads() {
        let case = read.operation;
        // The stated bound, as the model declares it.
        assert!(
            (1..=read.max_results_max).contains(&default),
            "case {case}: expected the default page size to be inside 1..={}, got {default}",
            read.max_results_max
        );
        // And the same bound, as the read itself enforces it: the published
        // minimum, the default and the published maximum are accepted, the
        // values just outside the range are refused.
        for accepted in [1, default, read.max_results_max] {
            let path = format!("{}?maxResults={accepted}", read.path);
            let (status, body) = call(&router, "GET", &path, None).await;
            assert_eq!(
                status, 200,
                "case {case} at maxResults={accepted}: expected 200, got {status} with {body}"
            );
        }
        for refused in [0, read.max_results_max + 1] {
            let path = format!("{}?maxResults={refused}", read.path);
            let (status, body) = call(&router, "GET", &path, None).await;
            assert_eq!(
                status, 400,
                "case {case} at maxResults={refused}: expected 400, got {status} with {body}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case} at maxResults={refused}: expected ValidationException, got {body}"
            );
        }
    }
}

#[tokio::test]
async fn a_read_naming_no_max_results_answers_as_one_naming_the_default() {
    let (router, _engine) = emulator_on_plan(SupportPlan::Business);
    let default = default_page_size();

    for read in paginated_reads() {
        let case = read.operation;
        let implicit = page(&router, case, &read.path, read.list).await;
        let count = implicit[read.list]
            .as_array()
            .expect("the read's list")
            .len();
        assert!(
            count > 0,
            "case {case}: expected the seeded store to answer at least one entry, got {implicit}"
        );
        let explicit = page(
            &router,
            case,
            &format!("{}?maxResults={default}", read.path),
            read.list,
        )
        .await;
        assert_eq!(
            implicit, explicit,
            "case {case}: expected the read naming no maxResults to answer as one naming \
             {default}, got {implicit} and {explicit}"
        );
        assert!(
            implicit.get("nextToken").is_none(),
            "case {case}: expected no nextToken for {count} entries under a page size of \
             {default}, got {implicit}"
        );
    }
}

#[tokio::test]
async fn a_read_naming_no_max_results_cuts_its_page_at_the_default() {
    let (router, engine) = emulator_on_plan(SupportPlan::Business);
    let default = DEFAULT_PAGE_SIZE;

    // A sequence longer than the default, so the page the default cuts is
    // observable: the seeded resources of one recommendation plus enough more
    // of them to spill onto a second page. Added to the store directly, the way
    // something outside this API would — no modelled operation creates a
    // recommendation resource.
    let overflow = 7;
    let extra: Vec<String> = (0..default + overflow - SEEDED_RESOURCE_IDS.len())
        .map(|index| format!("r-{index:04}"))
        .collect();
    {
        let state = service_state(&*engine).expect("this service's state");
        let mut state = state.lock();
        for id in &extra {
            let arn = resource_arn(CHECK, id);
            state.recommendation_resources.insert(
                arn.clone(),
                ResourceEntry {
                    id: id.clone(),
                    arn,
                    recommendation_arn: recommendation_arn(CHECK),
                    aws_resource_id: id.clone(),
                    region_code: "us-east-1".to_string(),
                    status: RESOURCE_STATUS_ERROR.to_string(),
                    metadata: BTreeMap::from([("0".to_string(), "us-east-1".to_string())]),
                    last_updated_at_millis: 1_735_689_600_000,
                    exclusion_status: EXCLUSION_INCLUDED.to_string(),
                    estimated_monthly_spend: None,
                },
            );
        }
    }

    // Every resource ARN of that recommendation, in the key order the read
    // reports them in.
    let mut expected: Vec<String> = SEEDED_RESOURCE_IDS
        .iter()
        .map(|id| resource_arn(CHECK, id))
        .chain(extra.iter().map(|id| resource_arn(CHECK, id)))
        .collect();
    expected.sort();
    assert_eq!(
        expected.len(),
        default + overflow,
        "case the seeded sequence: expected {} resources, got {}",
        default + overflow,
        expected.len()
    );

    let path = format!(
        "/v1/recommendations/{}/resources",
        label(&recommendation_arn(CHECK))
    );
    let case = "ListRecommendationResources naming no maxResults";
    let list = "recommendationResourceSummaries";
    let first = page(&router, case, &path, list).await;
    let listed = field_of_each(&first, list, "arn");
    assert_same_arns(case, &listed, &expected[..default]);

    // The remainder is reached by following the token this page carries, so the
    // default cuts the sequence without losing an entry.
    let token = first["nextToken"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case}: expected a nextToken, got {first}"));
    let second = page(
        &router,
        case,
        &format!("{path}?nextToken={}", label(token)),
        list,
    )
    .await;
    let rest = field_of_each(&second, list, "arn");
    assert_same_arns(case, &rest, &expected[default..]);
    assert!(
        second.get("nextToken").is_none(),
        "case {case}: expected no nextToken past the last entry, got {second}"
    );

    // And the same cut as the request that names the default outright.
    let explicit = page(
        &router,
        case,
        &format!("{path}?maxResults={}", default_page_size()),
        list,
    )
    .await;
    assert_eq!(
        explicit, first,
        "case {case}: expected the same page as maxResults={}, got {explicit} and {first}",
        default_page_size()
    );
}
