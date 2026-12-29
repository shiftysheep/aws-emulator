// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's `ListInferenceComponents`.
//!
//! Every case goes over the wire (`POST /` with
//! `X-Amz-Target: SageMaker.ListInferenceComponents`, `awsJson1_1`) through the same
//! `MultiServiceRouter` the production router uses, so what these tests exercise is what a
//! real SDK client gets. The harness and the model/endpoint helpers are reused from
//! [`crate::inference_deployment_lifecycle`] and [`crate::inference_component_updates`].
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: every
//! documented `SortBy`/`SortOrder` pair, every filter member, every member of the modelled
//! `InferenceComponentStatus` catalog, and every page size from one entry to past the
//! published `MaxResults` bound.
//!
//! Nothing here sleeps for a transition or for the ordering of two creates: the instant the
//! clock owes a transition and the instants a component reports are SEEDED in the store, so
//! "still creating", "already placed" and "created before" are facts of the case rather than
//! a race on a loaded host.

use std::time::{Duration, SystemTime};

use serde_json::{json, Value};
use service_com_amazonaws_sagemaker_sagemaker::ops::types::INFERENCE_COMPONENT_STATUS_VALUES;
use service_com_amazonaws_sagemaker_sagemaker::state as sm;
use service_com_amazonaws_sagemaker_sagemaker::state::MAX_PAGE_SIZE;

use crate::inference_component_updates::{describe, hold_component, settle_component};
use crate::inference_deployment_lifecycle::{
    error_code, model_specification, primary_container, str_field, Emulator, ACCOUNT,
};

/// `MaxResults`' documented default for this operation ("The maximum number of inference
/// components to return in the response. This value defaults to 10.").
const DOCUMENTED_DEFAULT_MAX_RESULTS: usize = 10;

/// The service's own server-side page ceiling, read from the service rather than restated,
/// so changing it does not fail this test for an unrelated reason.
const PAGE_CEILING: usize = MAX_PAGE_SIZE as usize;

/// How far apart the seeded creation instants of two neighbouring components are: far enough
/// that a bound can sit strictly between them, and in the past so no case depends on how
/// long the test itself takes.
const SEED_SPACING: Duration = Duration::from_secs(60);

/// How far in the past the first seeded creation instant sits.
const SEED_BASE_AGE: Duration = Duration::from_secs(3_600);

/// How long after its creation instant a seeded component was last modified.
const SEED_MODIFIED_AFTER: Duration = Duration::from_secs(1);

/// The component names the sort and filter tables range over, created in this order. Their
/// names are deliberately NOT in creation order, so a `Name` sort and a `CreationTime` sort
/// cannot accidentally agree.
const SEEDED: [&str; 4] = ["alpha-one", "beta-two", "demo-three", "demo-four"];

/// `model -> endpoint config -> endpoint` named after `prefix` and carrying one production
/// variant per entry of `variants`, with the endpoint's clock-owed
/// `Creating` -> `InService` transition already DUE — which is what a component deployed onto
/// it requires of it. Answers `(endpoint, model)`.
async fn in_service_endpoint(
    emulator: &Emulator,
    prefix: &str,
    variants: &[&str],
) -> (String, String) {
    let model = format!("{prefix}-model");
    let config = format!("{prefix}-cfg");
    let endpoint = format!("{prefix}-ep");
    emulator
        .ok(
            "CreateModel",
            &json!({ "ModelName": model, "PrimaryContainer": primary_container("demo:1") }),
        )
        .await;
    let production_variants: Vec<Value> = variants
        .iter()
        .map(|variant| {
            json!({
                "VariantName": variant,
                "ModelName": model,
                "InitialInstanceCount": 1,
                "InstanceType": "ml.m5.large",
            })
        })
        .collect();
    emulator
        .ok(
            "CreateEndpointConfig",
            &json!({
                "EndpointConfigName": config,
                "ProductionVariants": production_variants,
            }),
        )
        .await;
    emulator
        .ok(
            "CreateEndpoint",
            &json!({ "EndpointName": endpoint, "EndpointConfigName": config }),
        )
        .await;
    let state =
        sm::service_state(&*emulator.engine).expect("the SageMaker store is on the shared engine");
    let mut store = state.lock();
    let held = store
        .endpoints
        .get_mut(&endpoint)
        .unwrap_or_else(|| panic!("expected a stored endpoint {endpoint:?}"));
    held.in_service_at = SystemTime::now() - SEED_MODIFIED_AFTER;
    drop(store);
    (endpoint, model)
}

/// Create `name` on `endpoint` (optionally naming `variant`) and leave it with its placement
/// NOT yet due, so it is still `Creating` until a case makes it due.
async fn create_component(
    emulator: &Emulator,
    endpoint: &str,
    model: &str,
    name: &str,
    variant: Option<&str>,
) {
    let mut body = json!({
        "InferenceComponentName": name,
        "EndpointName": endpoint,
        "Specification": model_specification(model, "ml.m5.large"),
        "RuntimeConfig": { "CopyCount": 1 },
    });
    if let Some(variant) = variant {
        body["VariantName"] = json!(variant);
    }
    emulator.ok("CreateInferenceComponent", &body).await;
    hold_component(emulator, name);
}

/// Seed the instants `component` reports, so a sort or a bound over them is a fact of the
/// case. Called on a component that is already `InService`, whose transitions are all
/// materialised, so nothing moves these instants afterwards.
fn seed_instants(emulator: &Emulator, component: &str, created: SystemTime) {
    let state =
        sm::service_state(&*emulator.engine).expect("the SageMaker store is on the shared engine");
    let mut store = state.lock();
    let held = store
        .inference_components
        .get_mut(component)
        .unwrap_or_else(|| panic!("expected a stored inference component {component:?}"));
    held.creation_time = created;
    held.last_modified_time = created + SEED_MODIFIED_AFTER;
    drop(store);
}

/// Create `name` on `endpoint`, place its copies, and seed the instants it reports.
/// Answers the `(CreationTime, LastModifiedTime)` pair a reader reports for it.
async fn placed_component(
    emulator: &Emulator,
    endpoint: &str,
    model: &str,
    name: &str,
    variant: Option<&str>,
    created: SystemTime,
) -> (f64, f64) {
    create_component(emulator, endpoint, model, name, variant).await;
    // Make the placement due and materialise it through the reader, so the component is
    // `InService` before its instants are seeded.
    settle_component(emulator, name);
    describe(emulator, name).await;
    seed_instants(emulator, name, created);
    let described = describe(emulator, name).await;
    let number = |member: &str| {
        described
            .get(member)
            .and_then(Value::as_f64)
            .unwrap_or_else(|| panic!("expected a numeric {member} in {described}"))
    };
    (number("CreationTime"), number("LastModifiedTime"))
}

/// Seed [`SEEDED`] on one single-variant endpoint, spaced along the seeded creation
/// instants, every component placed. Answers the endpoint, the model and each component's
/// `(name, CreationTime, LastModifiedTime)` in creation order.
async fn seed_placed_components(
    emulator: &Emulator,
    prefix: &str,
) -> (String, String, Vec<(String, f64, f64)>) {
    let (endpoint, model) = in_service_endpoint(emulator, prefix, &["AllTraffic"]).await;
    let base = SystemTime::now() - SEED_BASE_AGE;
    let mut seeded = Vec::new();
    for (index, name) in SEEDED.iter().enumerate() {
        let created = base + SEED_SPACING * index as u32;
        let (created_at, modified_at) =
            placed_component(emulator, &endpoint, &model, name, None, created).await;
        seeded.push(((*name).to_string(), created_at, modified_at));
    }
    (endpoint, model, seeded)
}

/// The `InferenceComponentName`s a `ListInferenceComponents` response lists, in response
/// order.
fn listed_names(body: &Value) -> Vec<String> {
    body.get("InferenceComponents")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an InferenceComponents list in {body}"))
        .iter()
        .map(|component| str_field(component, "InferenceComponentName"))
        .collect()
}

/// RULE: the listing returns the stored inference components filtered by `NameContains` and
/// ordered by `SortBy`/`SortOrder`, defaulting to `CreationTime` / `Descending` as both
/// members' model docs state, with the component name as the tie-break so equal sort keys
/// keep one order whichever way the page is sorted.
#[tokio::test]
async fn list_inference_components_honours_every_documented_sort_and_filter() {
    let emulator = Emulator::new();
    seed_placed_components(&emulator, "lics").await;

    // Rows differ along sort field (each member of `InferenceComponentSortKey`), sort order
    // (each member of `OrderKey`), and the name filter's selectivity.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "documented-defaults",
            json!({}),
            vec!["demo-four", "demo-three", "beta-two", "alpha-one"],
        ),
        (
            "name-ascending",
            json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
            vec!["alpha-one", "beta-two", "demo-four", "demo-three"],
        ),
        (
            "name-descending",
            json!({ "SortBy": "Name", "SortOrder": "Descending" }),
            vec!["demo-three", "demo-four", "beta-two", "alpha-one"],
        ),
        (
            "creation-time-ascending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
            vec!["alpha-one", "beta-two", "demo-three", "demo-four"],
        ),
        (
            "creation-time-descending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Descending" }),
            vec!["demo-four", "demo-three", "beta-two", "alpha-one"],
        ),
        // Every component is placed, so the status key is equal across the result and the
        // name tie-break decides the order — the same both ways round.
        (
            "status-ascending-falls-back-to-the-name-tie-break",
            json!({ "SortBy": "Status", "SortOrder": "Ascending" }),
            vec!["alpha-one", "beta-two", "demo-four", "demo-three"],
        ),
        (
            "status-descending-falls-back-to-the-name-tie-break",
            json!({ "SortBy": "Status", "SortOrder": "Descending" }),
            vec!["alpha-one", "beta-two", "demo-four", "demo-three"],
        ),
        (
            "name-contains-two-matches",
            json!({ "NameContains": "demo", "SortBy": "Name", "SortOrder": "Ascending" }),
            vec!["demo-four", "demo-three"],
        ),
        (
            "name-contains-one-match",
            json!({ "NameContains": "alpha", "SortBy": "Name", "SortOrder": "Ascending" }),
            vec!["alpha-one"],
        ),
        (
            "name-contains-no-match",
            json!({ "NameContains": "nothing-here" }),
            vec![],
        ),
    ];

    for (case, body, expected) in cases {
        let listed = emulator.ok("ListInferenceComponents", &body).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: ListInferenceComponents order, got {listed:?}"
        );
        assert!(
            listed.get("NextToken").is_none(),
            "case {case}: a complete page must carry no NextToken, got {listed:?}"
        );
    }
}

/// RULE: every `InferenceComponentSummary` replays the stored component — its name, its
/// minted ARN, the endpoint and production variant hosting it, the creation and
/// last-modified instants the service recorded and its current status, each the same value
/// `DescribeInferenceComponent` reports — and a component removed from state stops being
/// listed.
#[tokio::test]
async fn list_inference_component_summaries_replay_the_stored_component() {
    let emulator = Emulator::new();
    let (endpoint, _, seeded) = seed_placed_components(&emulator, "licr").await;

    let listed = emulator
        .ok(
            "ListInferenceComponents",
            &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
        )
        .await;
    let summaries = listed
        .get("InferenceComponents")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an InferenceComponents list in {listed}"));
    assert_eq!(
        summaries.len(),
        seeded.len(),
        "every stored component must be listed, got {listed:?}"
    );

    for (index, (name, created_at, modified_at)) in seeded.iter().enumerate() {
        let summary = &summaries[index];
        let described = describe(&emulator, name).await;
        assert_eq!(
            str_field(summary, "InferenceComponentName"),
            *name,
            "case {name}: InferenceComponentName in the summary, got {summary:?}"
        );
        assert_eq!(
            str_field(summary, "InferenceComponentArn"),
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:inference-component/{name}"),
            "case {name}: InferenceComponentArn in the summary, got {summary:?}"
        );
        assert_eq!(
            str_field(summary, "EndpointName"),
            endpoint,
            "case {name}: EndpointName in the summary, got {summary:?}"
        );
        assert_eq!(
            str_field(summary, "EndpointArn"),
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:endpoint/{endpoint}"),
            "case {name}: EndpointArn in the summary, got {summary:?}"
        );
        // The component named no variant, so the one variant its fleet carries is the one
        // hosting it.
        assert_eq!(
            str_field(summary, "VariantName"),
            "AllTraffic",
            "case {name}: VariantName in the summary, got {summary:?}"
        );
        assert_eq!(
            str_field(summary, "InferenceComponentStatus"),
            str_field(&described, "InferenceComponentStatus"),
            "case {name}: the summary reports the status the reader does, got {summary:?}"
        );
        assert_eq!(
            summary.get("CreationTime").and_then(Value::as_f64),
            Some(*created_at),
            "case {name}: CreationTime must be the stored one, got {summary:?}"
        );
        assert_eq!(
            summary.get("LastModifiedTime").and_then(Value::as_f64),
            Some(*modified_at),
            "case {name}: LastModifiedTime must be the stored one, got {summary:?}"
        );
    }

    // A removed component stops being listed, and only that one.
    emulator
        .ok(
            "DeleteInferenceComponent",
            &json!({ "InferenceComponentName": SEEDED[0] }),
        )
        .await;
    let listed = emulator
        .ok(
            "ListInferenceComponents",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&listed),
        vec![
            "beta-two".to_string(),
            "demo-four".to_string(),
            "demo-three".to_string(),
        ],
        "case delete-one: a deleted component must not be listed, got {listed:?}"
    );
}

/// RULE: `StatusEquals` returns exactly the components whose current status equals it, and
/// the listing reports the same status the reader does — including the transition the clock
/// already owes, which the listing materialises rather than reporting a status the component
/// has already left. The catalog it ranges over is the generated
/// `INFERENCE_COMPONENT_STATUS_VALUES`, i.e. the modelled `InferenceComponentStatus`
/// members.
#[tokio::test]
async fn list_inference_components_filters_on_status_and_reports_the_status_the_clock_owes() {
    let emulator = Emulator::new();
    let (endpoint, model) = in_service_endpoint(&emulator, "lict", &["AllTraffic"]).await;
    let names = ["lict-one", "lict-two", "lict-three"];
    for name in names {
        create_component(&emulator, &endpoint, &model, name, None).await;
    }
    let sorted: Vec<String> = {
        let mut sorted: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
        sorted.sort();
        sorted
    };

    // Before any placement is due every component is still `Creating`, and `Creating` is
    // what both the listing and the reader report.
    let listed = emulator
        .ok(
            "ListInferenceComponents",
            &json!({ "StatusEquals": "Creating", "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&listed),
        sorted,
        "case before-due: every component whose placement is still owed is Creating, \
         got {listed:?}"
    );

    // Past the owed placement every component is `InService`, and `Creating` now selects
    // none of them.
    for name in names {
        settle_component(&emulator, name);
    }
    for status in INFERENCE_COMPONENT_STATUS_VALUES {
        let listed = emulator
            .ok(
                "ListInferenceComponents",
                &json!({ "StatusEquals": status, "SortBy": "Name", "SortOrder": "Ascending" }),
            )
            .await;
        let expected = if *status == "InService" {
            sorted.clone()
        } else {
            Vec::new()
        };
        assert_eq!(
            listed_names(&listed),
            expected,
            "case past-due StatusEquals={status}: selection, got {listed:?}"
        );
    }

    // A deployment in flight is reported as such, so the filter selects on the status the
    // component is in NOW rather than on the one it was created in.
    emulator
        .ok(
            "UpdateInferenceComponentRuntimeConfig",
            &json!({
                "InferenceComponentName": names[0],
                "DesiredRuntimeConfig": { "CopyCount": 3 },
            }),
        )
        .await;
    hold_component(&emulator, names[0]);
    let listed = emulator
        .ok(
            "ListInferenceComponents",
            &json!({ "StatusEquals": "Updating", "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&listed),
        vec![names[0].to_string()],
        "case deployment-in-flight: only the component being deployed is Updating, \
         got {listed:?}"
    );

    // The listing and the reader agree on each component's status.
    for name in names {
        let described = describe(&emulator, name).await;
        let listed = emulator
            .ok(
                "ListInferenceComponents",
                &json!({ "NameContains": name }),
            )
            .await;
        let summaries = listed
            .get("InferenceComponents")
            .and_then(Value::as_array)
            .unwrap_or_else(|| panic!("expected an InferenceComponents list in {listed}"));
        assert_eq!(
            summaries.len(),
            1,
            "case {name}: exactly that component is listed, got {listed:?}"
        );
        assert_eq!(
            str_field(&summaries[0], "InferenceComponentStatus"),
            str_field(&described, "InferenceComponentStatus"),
            "case {name}: DescribeInferenceComponent must agree with the listing, \
             got {described:?} and {listed:?}"
        );
    }
}

/// RULE: each of the four time bounds selects exactly the components on its side of the
/// instant — every bound inclusive — and the bounds compose with each other and with
/// `NameContains`.
#[tokio::test]
async fn list_inference_components_filters_on_the_creation_and_last_modified_time_bounds() {
    let emulator = Emulator::new();
    let (_, _, seeded) = seed_placed_components(&emulator, "licb").await;
    // Bounds strictly between two neighbours, so each split is unambiguous.
    let created_split = (seeded[1].1 + seeded[2].1) / 2.0;
    let created_split_upper = (seeded[2].1 + seeded[3].1) / 2.0;
    let modified_split = (seeded[1].2 + seeded[2].2) / 2.0;

    // Rows differ along which bound is used, which side it selects, how many bounds compose,
    // and whether a bound sits exactly on a stored instant.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "creation-time-before-the-split",
            json!({
                "CreationTimeBefore": created_split,
                "SortBy": "CreationTime",
                "SortOrder": "Ascending",
            }),
            vec!["alpha-one", "beta-two"],
        ),
        (
            "creation-time-after-the-split",
            json!({
                "CreationTimeAfter": created_split,
                "SortBy": "CreationTime",
                "SortOrder": "Ascending",
            }),
            vec!["demo-three", "demo-four"],
        ),
        (
            "creation-time-both-bounds-around-one-component",
            json!({
                "CreationTimeAfter": created_split,
                "CreationTimeBefore": created_split_upper,
                "SortBy": "CreationTime",
                "SortOrder": "Ascending",
            }),
            vec!["demo-three"],
        ),
        // Both bounds are inclusive, so one landing exactly on a stored instant still
        // selects the component carrying it.
        (
            "creation-time-bound-exactly-on-the-first-instant",
            json!({
                "CreationTimeBefore": seeded[0].1,
                "SortBy": "CreationTime",
                "SortOrder": "Ascending",
            }),
            vec!["alpha-one"],
        ),
        (
            "creation-time-bound-exactly-on-the-last-instant",
            json!({
                "CreationTimeAfter": seeded[3].1,
                "SortBy": "CreationTime",
                "SortOrder": "Ascending",
            }),
            vec!["demo-four"],
        ),
        (
            "creation-time-bound-that-excludes-everything",
            json!({ "CreationTimeAfter": seeded[3].1 + 3600.0 }),
            vec![],
        ),
        (
            "last-modified-time-before-the-split",
            json!({
                "LastModifiedTimeBefore": modified_split,
                "SortBy": "CreationTime",
                "SortOrder": "Ascending",
            }),
            vec!["alpha-one", "beta-two"],
        ),
        (
            "last-modified-time-after-the-split",
            json!({
                "LastModifiedTimeAfter": modified_split,
                "SortBy": "CreationTime",
                "SortOrder": "Ascending",
            }),
            vec!["demo-three", "demo-four"],
        ),
        (
            "last-modified-time-bound-just-before-the-first-instant-selects-nothing",
            json!({
                "LastModifiedTimeBefore": seeded[0].2 - 0.001,
                "SortBy": "CreationTime",
                "SortOrder": "Ascending",
            }),
            vec![],
        ),
        (
            "creation-and-last-modified-bounds-compose",
            json!({
                "CreationTimeAfter": created_split,
                "LastModifiedTimeBefore": (seeded[2].2 + seeded[3].2) / 2.0,
                "SortBy": "CreationTime",
                "SortOrder": "Ascending",
            }),
            vec!["demo-three"],
        ),
        (
            "bound-combined-with-a-name-filter",
            json!({
                "CreationTimeAfter": created_split,
                "NameContains": "demo",
                "SortBy": "Name",
                "SortOrder": "Ascending",
            }),
            vec!["demo-four", "demo-three"],
        ),
    ];

    for (case, body, expected) in cases {
        let listed = emulator.ok("ListInferenceComponents", &body).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: ListInferenceComponents selection, got {listed:?}"
        );
    }
}

/// RULE: `EndpointNameEquals` and `VariantNameEquals` select the components hosted at
/// exactly that endpoint and exactly that production variant — matching in full rather than
/// as a substring — and the variant each summary reports is the one the component named, or
/// the only variant of its fleet where it named none.
#[tokio::test]
async fn list_inference_components_filters_on_the_hosting_endpoint_and_variant() {
    let emulator = Emulator::new();
    let (one_variant, one_model) = in_service_endpoint(&emulator, "lice", &["AllTraffic"]).await;
    let (two_variants, two_model) =
        in_service_endpoint(&emulator, "lice2", &["AllTraffic", "Shadow"]).await;

    // Rows differ along the fleet the component is hosted on, whether it names a variant at
    // all, and which variant it names.
    let components: Vec<(&str, &str, &str, Option<&str>, &str)> = vec![
        (
            "unnamed-variant-on-a-single-variant-fleet",
            "lice-unnamed",
            &one_variant,
            None,
            "AllTraffic",
        ),
        (
            "named-variant-on-a-single-variant-fleet",
            "lice-named",
            &one_variant,
            Some("AllTraffic"),
            "AllTraffic",
        ),
        (
            "first-variant-of-a-two-variant-fleet",
            "lice-first",
            &two_variants,
            Some("AllTraffic"),
            "AllTraffic",
        ),
        (
            "second-variant-of-a-two-variant-fleet",
            "lice-second",
            &two_variants,
            Some("Shadow"),
            "Shadow",
        ),
        // A component that names no variant is placed by SageMaker onto the fleet it was
        // deployed to, whose modelled `ProductionVariantList` is `@length 1..10`, so there is
        // always a production variant to name as the one hosting it.
        (
            "unnamed-variant-on-a-two-variant-fleet",
            "lice-unnamed-two",
            &two_variants,
            None,
            "AllTraffic",
        ),
    ];
    for (_, name, endpoint, variant, _) in &components {
        let model = if *endpoint == one_variant {
            &one_model
        } else {
            &two_model
        };
        create_component(&emulator, endpoint, model, name, *variant).await;
        settle_component(&emulator, name);
    }

    // The variant each summary reports.
    let listed = emulator
        .ok(
            "ListInferenceComponents",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    let summaries = listed
        .get("InferenceComponents")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected an InferenceComponents list in {listed}"));
    for (case, name, _, _, expected_variant) in &components {
        let summary = summaries
            .iter()
            .find(|summary| str_field(summary, "InferenceComponentName") == *name)
            .unwrap_or_else(|| panic!("case {case}: {name} must be listed in {listed}"));
        assert_eq!(
            str_field(summary, "VariantName"),
            *expected_variant,
            "case {case}: the summary names the variant hosting the component, \
             got {summary:?}"
        );
    }

    // Rows: each filter alone, the two composed, a variant that exists on another fleet, and
    // a value that is a strict prefix of a stored one (which selects nothing, because both
    // filters match in full).
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "endpoint-name-equals-the-single-variant-fleet",
            json!({ "EndpointNameEquals": one_variant }),
            vec!["lice-named", "lice-unnamed"],
        ),
        (
            "endpoint-name-equals-the-two-variant-fleet",
            json!({ "EndpointNameEquals": two_variants }),
            vec!["lice-first", "lice-second", "lice-unnamed-two"],
        ),
        (
            "variant-name-equals-selects-across-fleets",
            json!({ "VariantNameEquals": "AllTraffic" }),
            vec!["lice-first", "lice-named", "lice-unnamed", "lice-unnamed-two"],
        ),
        (
            "variant-name-equals-the-second-variant",
            json!({ "VariantNameEquals": "Shadow" }),
            vec!["lice-second"],
        ),
        (
            "both-filters-compose",
            json!({
                "EndpointNameEquals": two_variants,
                "VariantNameEquals": "AllTraffic",
            }),
            vec!["lice-first", "lice-unnamed-two"],
        ),
        (
            "endpoint-name-that-is-a-prefix-of-a-stored-one-selects-nothing",
            json!({ "EndpointNameEquals": "lice" }),
            vec![],
        ),
        (
            "variant-name-no-component-is-hosted-at",
            json!({ "VariantNameEquals": "NoSuchVariant" }),
            vec![],
        ),
    ];

    for (case, mut body, expected) in cases {
        body["SortBy"] = json!("Name");
        body["SortOrder"] = json!("Ascending");
        let listed = emulator.ok("ListInferenceComponents", &body).await;
        assert_eq!(
            listed_names(&listed),
            expected,
            "case {case}: ListInferenceComponents selection, got {listed:?}"
        );
    }
}

/// RULE: paging walks the whole ordered result exactly once — each page holds at most the
/// effective page size, a `NextToken` is present only while more remain, and feeding it back
/// resumes immediately after the previous page. The effective size is `MaxResults` where the
/// caller sends one (capped by the service's own ceiling) and this operation's documented
/// default of 10 where it does not.
#[tokio::test]
async fn list_inference_components_paging_walks_the_whole_result_exactly_once() {
    let emulator = Emulator::new();
    let (endpoint, model) = in_service_endpoint(&emulator, "licp", &["AllTraffic"]).await;
    // More components than the documented default page, so a defaulted page and an
    // explicitly sized one are distinguishable.
    let names: Vec<String> = (0..12).map(|index| format!("licp-{index:02}")).collect();
    for name in &names {
        create_component(&emulator, &endpoint, &model, name, None).await;
    }

    // Rows: every page size from one entry up to past the end of the result set, plus both
    // published bounds of `MaxResults` (`range 1..100`, from
    // smithy_query(query="operation",operation="ListInferenceComponents")).
    for page_size in [1_usize, 2, 5, 11, 12, 13, 100] {
        let case = format!("MaxResults={page_size}");
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut body = json!({
                "MaxResults": page_size,
                "SortBy": "Name",
                "SortOrder": "Ascending",
            });
            if let Some(ref value) = token {
                body["NextToken"] = Value::String(value.clone());
            }
            let listed = emulator.ok("ListInferenceComponents", &body).await;
            let page = listed_names(&listed);
            let cap = page_size.min(PAGE_CEILING);
            assert!(
                page.len() <= cap,
                "case {case}: a page must hold at most {cap} entries, got {page:?}"
            );
            seen.extend(page);
            token = listed
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            pages += 1;
            assert!(
                pages <= names.len() + 1,
                "case {case}: paging must terminate, got {seen:?}"
            );
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen, names,
            "case {case}: paging must walk the whole ordered result exactly once"
        );
    }

    // No `MaxResults`: the page is this operation's documented default of 10, and the token
    // still walks the rest.
    let first = emulator
        .ok(
            "ListInferenceComponents",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&first).len(),
        DOCUMENTED_DEFAULT_MAX_RESULTS,
        "case documented-default: the page size must default to 10, got {first:?}"
    );
    let token = str_field(&first, "NextToken");
    let second = emulator
        .ok(
            "ListInferenceComponents",
            &json!({ "NextToken": token, "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&second),
        names[DOCUMENTED_DEFAULT_MAX_RESULTS..].to_vec(),
        "case documented-default: the token must resume after the first page, got {second:?}"
    );
    assert!(
        second.get("NextToken").is_none(),
        "case documented-default: the last page must carry no NextToken, got {second:?}"
    );
}

/// RULE: the page is capped server-side, so no single call serialises the whole store
/// however large `MaxResults` is — and the resume token still walks the full set.
#[tokio::test]
async fn the_inference_component_page_is_capped_server_side_even_when_the_caller_asks_for_more() {
    let emulator = Emulator::new();
    let (endpoint, model) = in_service_endpoint(&emulator, "licc", &["AllTraffic"]).await;
    // Seeded past the ceiling so a capped page and an uncapped one are distinguishable.
    let names: Vec<String> = (0..PAGE_CEILING + 3)
        .map(|index| format!("licc-{index:03}"))
        .collect();
    for name in &names {
        create_component(&emulator, &endpoint, &model, name, None).await;
    }

    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = json!({
            "MaxResults": 100,
            "SortBy": "Name",
            "SortOrder": "Ascending",
        });
        if let Some(ref value) = token {
            body["NextToken"] = Value::String(value.clone());
        }
        let listed = emulator.ok("ListInferenceComponents", &body).await;
        let page = listed_names(&listed);
        assert!(
            page.len() <= PAGE_CEILING,
            "case ceiling: a page must hold at most {PAGE_CEILING} entries, got {}",
            page.len()
        );
        seen.extend(page);
        token = listed
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        if token.is_none() {
            break;
        }
    }
    assert_eq!(
        seen, names,
        "case ceiling: the resume token must still walk the whole result"
    );
}

/// RULE: an input outside a documented value set is refused with HTTP 400
/// `ValidationException` rather than silently ignored, and the refusal writes nothing.
#[tokio::test]
async fn list_inference_components_refuses_inputs_outside_the_documented_value_sets() {
    let emulator = Emulator::new();
    seed_placed_components(&emulator, "licv").await;

    // Rows: one outside each documented value set — `InferenceComponentSortKey`, `OrderKey`,
    // `InferenceComponentStatus`, a `NextToken` this service never issued and one naming a
    // boundary the result set does not hold, `MaxResults` one past each published bound
    // (`range 1..100`), and `NameContains` outside `^[a-zA-Z0-9-]+$`/len 0..63.
    let too_long = "a".repeat(64);
    let cases: Vec<(&str, Value)> = vec![
        ("sort-by-outside-the-enum", json!({ "SortBy": "Nope" })),
        (
            "sort-order-outside-the-enum",
            json!({ "SortOrder": "Sideways" }),
        ),
        (
            "status-equals-outside-the-enum",
            json!({ "StatusEquals": "Nope" }),
        ),
        (
            "next-token-that-names-no-boundary",
            json!({ "NextToken": "not-a-token" }),
        ),
        (
            "next-token-naming-a-boundary-the-set-does-not-hold",
            json!({ "NextToken": sm::encode_page_token("no-such-component") }),
        ),
        ("max-results-below-1", json!({ "MaxResults": 0 })),
        ("max-results-above-100", json!({ "MaxResults": 101 })),
        (
            "name-contains-with-an-illegal-character",
            json!({ "NameContains": "bad name" }),
        ),
        (
            "name-contains-past-63",
            json!({ "NameContains": too_long.clone() }),
        ),
    ];

    for (case, body) in cases {
        let (status, parsed) = emulator.call("ListInferenceComponents", &body).await;
        assert_eq!(
            status, 400,
            "case {case}: ListInferenceComponents must be refused, got {status} {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: refusal code, got {parsed}"
        );
    }

    // Nothing above reached state: the seeded components are all still listed.
    let listed = emulator
        .ok(
            "ListInferenceComponents",
            &json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
        )
        .await;
    assert_eq!(
        listed_names(&listed).len(),
        SEEDED.len(),
        "a refused request must write nothing, got {listed:?}"
    );
}
