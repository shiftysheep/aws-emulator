// SPDX-License-Identifier: CC0-1.0

//! WHICH parameter this service names when it refuses how many entries a LIST-typed input
//! member carries, driven end to end through the front door a client calls.
//!
//! The rule under test: the `@length` bound on a list-typed input member bounds how many
//! entries THAT MEMBER may carry, so the refusal names the member by the wire name the
//! request spelled — never the list SHAPE the member targets, which is no parameter of this
//! API and which several members of several operations share — and states the bound as the
//! member requirement `Member must have length <greater|less> than or equal to <bound>`,
//! with `<bound>` the modelled minimum or maximum. One exception is the service's own, is
//! recorded, and is driven by its own suite: the entry COUNT of the repository-name list,
//! which this service polices in its own code and publishes under the list's name in sentences
//! of its own (`ENTRY_COUNTS_PUBLISHED_AS` in [`super`]) — a bare `Must have length …` past
//! the ceiling, and `Must not be empty` for a list that carries nothing.
//!
//! The rows below span what the rule generalises over: every length-constrained list member
//! this model declares, each bound it declares (the floor and the ceiling), each operation
//! that carries the member — including two operations sharing one list shape, which is where
//! attributing by shape name is structurally wrong — and lists of strings, of structures and
//! of tags alike. The last test drives the other half: a list INSIDE its bounds is read, so
//! naming the member cannot be bought by refusing valid input.
//!
//! A unit test rather than a suite under `tests/`, so this crate's one integration-test
//! target keeps its hand-declared layout untouched; the front door it drives is the same
//! `MultiServiceRouter` those suites dispatch through.

use std::sync::Arc;

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

/// The `X-Amz-Target` prefix every call of this service carries (the crate's
/// `OPERATIONS.md`, "Wire protocol").
const TARGET_PREFIX: &str = "SpencerFrontendService";

/// A resource of this registry, as a request addresses one for tagging.
const PROBE_ARN: &str = "arn:aws:ecr-public::000000000000:repository/probe";

/// The `@length` bounds this model declares on its list shapes, written out rather than read
/// back from the service so that a later edit to a bound fails this module instead of
/// passing it. Source: `smithy_query(query="shape", shape="ImageIdentifierList,TagList,\
/// MarketplaceProductIdList,TagKeyList,BatchedOperationLayerDigestList")`.
const IMAGE_IDS_MIN: usize = 1;
const IMAGE_IDS_MAX: usize = 100;
const TAGS_MAX: usize = 200;
const TAG_KEYS_MAX: usize = 200;
const MARKETPLACE_PRODUCTS_MIN: usize = 1;
const MARKETPLACE_PRODUCTS_MAX: usize = 5;
const LAYER_DIGESTS_MIN: usize = 1;
const LAYER_DIGESTS_MAX: usize = 100;

/// This service's clause for one refused parameter: the member at fault and the requirement
/// it did not satisfy ([`super::stated`] is the implementation of the same template).
fn clause(member: &str, requirement: &str) -> String {
    format!("Invalid parameter at '{member}' failed to satisfy constraint: '{requirement}'")
}

/// The requirement a clause states for how many entries a collection may carry: a MEMBER
/// rule, the way every other modelled bound of a member is stated.
fn entry_count_rule(bound: &str, limit: usize) -> String {
    format!("Member must have length {bound} than or equal to {limit}")
}

/// A router with just this service mounted on a fresh engine.
fn front_door() -> MultiServiceRouter {
    let engine = Arc::new(::engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not what these cases are about; the credential scope below still
    // routes the request to `ecr-public`.
    router.set_request_authentication(false);
    router.register_service(super::EmulatedService::new(engine));
    router
}

/// One `awsJson1_1` call, returning the HTTP status and the body as it was serialized.
async fn answered(router: &MultiServiceRouter, operation: &str, body: Value) -> (u16, String) {
    let region = crate::state::API_REGION;
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{TARGET_PREFIX}.{operation}"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDECRPUBLIC/20260101/{region}\
                 /ecr-public/aws4_request, SignedHeaders=host;x-amz-target, Signature=00"
            ),
        )
        .body(::bytes::Bytes::from(
            serde_json::to_vec(&body).expect("the request body serializes"),
        ))
        .expect("a well-formed request");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let payload = response.into_body();
    (status, String::from_utf8_lossy(&payload).into_owned())
}

/// The `$.message` of a call that must be refused 400 `InvalidParameterException` — the one
/// client-input error every operation of this model declares.
async fn refusal_message(
    router: &MultiServiceRouter,
    operation: &str,
    body: Value,
    case: &str,
) -> String {
    let (status, payload) = answered(router, operation, body).await;
    assert_eq!(
        status, 400,
        "case {case:?}: expected {operation} to answer 400, got {status} with {payload:?}"
    );
    let parsed: Value = serde_json::from_str(&payload).unwrap_or_else(|error| {
        panic!("case {case:?}: {operation} answered a body that is not JSON ({error}): {payload:?}")
    });
    let wire_type = parsed["__type"].as_str().unwrap_or_default().to_string();
    assert!(
        wire_type.contains("InvalidParameterException"),
        "case {case:?}: expected InvalidParameterException from {operation}, got \
         {wire_type:?} in {parsed}"
    );
    parsed["message"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: {operation} stated no message in {parsed}"))
        .to_string()
}

/// `count` product ids the modelled `MarketplaceProductId` expression admits.
fn products(count: usize) -> Vec<Value> {
    (0..count).map(|at| json!(format!("prod-{at}"))).collect()
}

/// `count` image identifiers, each naming an image by a well-formed tag.
fn image_ids(count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| json!({"imageTag": format!("v{at}")}))
        .collect()
}

/// `count` tags, each a key inside the modelled key length with a value.
fn tags(count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| json!({"Key": format!("k{at}"), "Value": "v"}))
        .collect()
}

/// `count` tag keys inside the modelled key length.
fn tag_keys(count: usize) -> Vec<Value> {
    (0..count).map(|at| json!(format!("k{at}"))).collect()
}

/// `count` layer digests of the form a batched availability check carries.
fn layer_digests(count: usize) -> Vec<Value> {
    (0..count)
        .map(|at| json!(format!("sha256:{at:064x}")))
        .collect()
}

/// RULE: a bound on how many entries a list-typed input member carries is a requirement of
/// that MEMBER, so the refusal names the member by its wire name and states the modelled
/// bound as `Member must have length …`.
#[tokio::test]
async fn a_list_entry_count_bound_is_stated_at_the_member_the_request_carried_it_at() {
    let router = front_door();

    // (case, operation, the request, the member the clause names, the requirement it states)
    let rows: Vec<(&str, &str, Value, &str, String)> = vec![
        (
            "an empty product list on the premium create",
            "CreatePremiumRepository",
            json!({"repositoryName": "probe-premium", "marketplaceProducts": []}),
            "marketplaceProducts",
            entry_count_rule("greater", MARKETPLACE_PRODUCTS_MIN),
        ),
        (
            // The SAME list shape on another operation: a clause naming the shape could not
            // tell these two apart, and neither names a parameter the request spelled.
            "an empty product list on the products write",
            "PutPremiumRepositoryProducts",
            json!({"repositoryName": "probe-premium", "marketplaceProducts": []}),
            "marketplaceProducts",
            entry_count_rule("greater", MARKETPLACE_PRODUCTS_MIN),
        ),
        (
            "one product past the ceiling on the premium create",
            "CreatePremiumRepository",
            json!({
                "repositoryName": "probe-premium",
                "marketplaceProducts": products(MARKETPLACE_PRODUCTS_MAX + 1),
            }),
            "marketplaceProducts",
            entry_count_rule("less", MARKETPLACE_PRODUCTS_MAX),
        ),
        (
            "far past the ceiling on the products write",
            "PutPremiumRepositoryProducts",
            json!({
                "repositoryName": "probe-premium",
                "marketplaceProducts": products(MARKETPLACE_PRODUCTS_MAX * 3),
            }),
            "marketplaceProducts",
            entry_count_rule("less", MARKETPLACE_PRODUCTS_MAX),
        ),
        (
            "one identifier past the ceiling on the entitled reader",
            "DescribeEntitledImages",
            json!({
                "repositoryName": "probe",
                "registryAlias": "probealias",
                "imageIds": image_ids(IMAGE_IDS_MAX + 1),
            }),
            "imageIds",
            entry_count_rule("less", IMAGE_IDS_MAX),
        ),
        (
            "an empty identifier list on the entitled reader",
            "DescribeEntitledImages",
            json!({
                "repositoryName": "probe",
                "registryAlias": "probealias",
                "imageIds": [],
            }),
            "imageIds",
            entry_count_rule("greater", IMAGE_IDS_MIN),
        ),
        (
            "one tag past the ceiling on the free create",
            "CreateRepository",
            json!({"repositoryName": "probe-tags", "tags": tags(TAGS_MAX + 1)}),
            "tags",
            entry_count_rule("less", TAGS_MAX),
        ),
        (
            // The same member beside a product list the request got right, so the one
            // clause states the one member at fault.
            "one tag past the ceiling on the premium create",
            "CreatePremiumRepository",
            json!({
                "repositoryName": "probe-premium",
                "marketplaceProducts": products(MARKETPLACE_PRODUCTS_MIN),
                "tags": tags(TAGS_MAX + 1),
            }),
            "tags",
            entry_count_rule("less", TAGS_MAX),
        ),
        (
            "one key past the ceiling on the untagging write",
            "UntagResource",
            json!({"resourceArn": PROBE_ARN, "tagKeys": tag_keys(TAG_KEYS_MAX + 1)}),
            "tagKeys",
            entry_count_rule("less", TAG_KEYS_MAX),
        ),
        (
            "one digest past the ceiling on the availability batch",
            "BatchCheckLayerAvailability",
            json!({
                "repositoryName": "probe",
                "layerDigests": layer_digests(LAYER_DIGESTS_MAX + 1),
            }),
            "layerDigests",
            entry_count_rule("less", LAYER_DIGESTS_MAX),
        ),
        (
            "an empty digest list on the availability batch",
            "BatchCheckLayerAvailability",
            json!({"repositoryName": "probe", "layerDigests": []}),
            "layerDigests",
            entry_count_rule("greater", LAYER_DIGESTS_MIN),
        ),
    ];

    for (case, operation, request, member, requirement) in rows {
        let actual = refusal_message(&router, operation, request, case).await;
        let expected = clause(member, &requirement);
        assert_eq!(
            actual, expected,
            "case {case:?}: expected {expected:?}, got {actual:?}"
        );
    }
}

/// RULE, the other half: a list INSIDE the bounds its member declares is READ, so no answer
/// to it states an entry-count requirement at all — a list of exactly the ceiling, of
/// exactly the floor, and the member left out entirely.
///
/// What each call answers beyond that is its own operation's business (a reader of a
/// repository this registry does not hold, an operation still scaffolded), so what is
/// asserted here is only that none of them was refused for how many entries it carried.
#[tokio::test]
async fn a_list_inside_its_bounds_is_never_refused_for_its_entry_count() {
    let router = front_door();

    // (case, operation, the request)
    let rows: Vec<(&str, &str, Value)> = vec![
        (
            "a product list of exactly the ceiling",
            "CreatePremiumRepository",
            json!({
                "repositoryName": "probe-premium",
                "marketplaceProducts": products(MARKETPLACE_PRODUCTS_MAX),
            }),
        ),
        (
            "a product list of exactly the floor",
            "PutPremiumRepositoryProducts",
            json!({
                "repositoryName": "probe-premium",
                "marketplaceProducts": products(MARKETPLACE_PRODUCTS_MIN),
            }),
        ),
        (
            "an identifier list of exactly the ceiling",
            "DescribeEntitledImages",
            json!({
                "repositoryName": "probe",
                "registryAlias": "probealias",
                "imageIds": image_ids(IMAGE_IDS_MAX),
            }),
        ),
        (
            "the identifier list left out entirely",
            "DescribeEntitledImages",
            json!({"repositoryName": "probe", "registryAlias": "probealias"}),
        ),
        (
            "a digest list of exactly the ceiling",
            "BatchCheckLayerAvailability",
            json!({
                "repositoryName": "probe",
                "layerDigests": layer_digests(LAYER_DIGESTS_MAX),
            }),
        ),
        (
            "a tag list one entry under its ceiling",
            "CreateRepository",
            json!({"repositoryName": "probe-tags-read", "tags": tags(TAGS_MAX - 1)}),
        ),
    ];

    for (case, operation, request) in rows {
        let (status, payload) = answered(&router, operation, request).await;
        assert!(
            !payload.contains("have length"),
            "case {case:?}: expected {operation} not to state an entry-count requirement, got \
             {status} with {payload:?}"
        );
    }
}
