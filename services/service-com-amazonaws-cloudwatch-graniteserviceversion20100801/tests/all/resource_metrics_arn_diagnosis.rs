// SPDX-License-Identifier: CC0-1.0

//! The two diagnoses a resource metrics configuration operation makes of the ARN it is given, and
//! which one each ARN earns.
//!
//! The rule under test: a `ResourceArn` whose resource part states no resource TYPE — no `/` or
//! `:` after the account field, or one of those first — says nothing about what KIND of resource
//! the request is about, and is refused as the missing type it is; only a part that DOES state a
//! type is judged on whether this service collects that kind's detailed metrics, and refused as an
//! unsupported type when it does not. The two need different repairs — supply the type, versus
//! name a resource of a covered kind — so a client that is told the wrong one debugs the wrong
//! half of its ARN.
//!
//! Every row is a distinct input along what the rule generalises over: the service namespace the
//! ARN names, whether that namespace owns a covered kind, which separator the resource part uses
//! (or carries none at all, or carries one first), the partition and Region, and which operation
//! the ARN arrives on — both operations that judge one are driven with every row, because the
//! judgement is the same judgement in each. Each ARN satisfies the modelled `ResourceArn` pattern
//! (`^arn:[a-zA-Z0-9-]+:[a-zA-Z0-9-]+:[a-zA-Z0-9-]*:\d{12}:.+$`,
//! `smithy_query(query="shape",shape="ResourceArn")`), so each one reaches the handler.

use crate::harness::{build_router_with_engine, call_in_query_mode, error_code, error_message};
use crate::resource_metrics_configurations::{ACCOUNT, MISSING_RESOURCE_TYPE, UNSUPPORTED_RESOURCE_TYPE};
use serde_json::{json, Value};
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;

/// The header a query-compatible client reads the legacy code and the fault side from.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The legacy report of the request-validation class — the class BOTH diagnoses are refusals in,
/// since each is a fault of the request rather than a resource that happens to be missing.
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// The operations that judge a `ResourceArn` as a value, with the request each one takes.
fn judging_operations(resource_arn: &str) -> [(&'static str, Value); 2] {
    [
        (
            "CreateResourceMetricsConfiguration",
            json!({"ResourceArn": resource_arn, "MetricSelections": [{"IncludeMetrics": ["CpuUtilized"]}]}),
        ),
        (
            "GetResourceMetricsConfiguration",
            json!({"ResourceArn": resource_arn}),
        ),
    ]
}

/// The ARNs the store holds a configuration for, which is what a refused request must leave
/// exactly as it found it.
fn held_configurations(engine: &engine::InMemoryEngine) -> Vec<String> {
    let state = cloudwatch::service_state(engine).expect("the service store is reachable");
    let store = state.lock();
    let mut arns: Vec<String> = store.resource_metrics_configurations.keys().cloned().collect();
    arns.sort();
    arns
}

/// An ARN whose resource part states no resource type is refused as the MISSING type it is, on
/// every operation that judges one, and writes nothing.
#[tokio::test]
async fn an_arn_with_no_resource_type_is_refused_as_the_missing_type() {
    // The rows span the namespace (one owning a covered kind and ones owning none), the form the
    // resource part takes (an id with no separator at all, a part beginning with either
    // separator), the partition and the Region.
    let cases: [(&str, String); 6] = [
        (
            "a queue, whose ARN carries no resource type at all",
            format!("arn:aws:sqs:us-east-1:{ACCOUNT}:orders-production"),
        ),
        (
            "an id under a service that owns a covered kind",
            format!("arn:aws:ecs:us-east-1:{ACCOUNT}:orders-production"),
        ),
        (
            "an id under another service that owns a covered kind",
            format!("arn:aws:elasticache:us-west-2:{ACCOUNT}:sessions-group"),
        ),
        (
            "a resource part that begins with the slash separator",
            format!("arn:aws:eks:eu-west-1:{ACCOUNT}:/analytics-cluster"),
        ),
        (
            "a resource part that begins with the colon separator",
            format!("arn:aws:eks:ap-southeast-2:{ACCOUNT}::analytics-cluster"),
        ),
        (
            "an id in another partition",
            format!("arn:aws-us-gov:ecs:us-gov-west-1:{ACCOUNT}:restricted-cluster"),
        ),
    ];

    for (case, resource_arn) in cases {
        for (operation, body) in judging_operations(&resource_arn) {
            let (router, engine) = build_router_with_engine();
            let case = format!("{case} on {operation}");
            let (status, headers, answered) =
                call_in_query_mode(&router, operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: an ARN stating no resource type must be refused with HTTP 400, \
                 got {status} with body {answered}"
            );
            assert_eq!(
                error_code(&answered),
                "ValidationException",
                "case {case:?}: the refusal must carry the request-validation class, got \
                 {answered}"
            );
            let reported = headers
                .get(QUERY_ERROR_HEADER)
                .and_then(|value| value.to_str().ok())
                .unwrap_or_default();
            assert_eq!(
                reported, VALIDATION_REPORT,
                "case {case:?}: the refusal must report the code a CloudWatch client branches on, \
                 got {reported:?} with body {answered}"
            );
            assert_eq!(
                error_message(&answered),
                MISSING_RESOURCE_TYPE,
                "case {case:?}: the refusal must name the half of the ARN that is missing, got \
                 {answered}"
            );
            assert!(
                held_configurations(&engine).is_empty(),
                "case {case:?}: a refused request must write nothing, got {:?}",
                held_configurations(&engine)
            );
        }
    }
}

/// An ARN that DOES state a resource type, of a kind this service collects no detailed metrics
/// for, earns the other diagnosis — so the missing-type sentence is reserved for the ARN that
/// states no type, not given to every resource that cannot hold a configuration.
#[tokio::test]
async fn an_arn_stating_an_uncovered_type_is_refused_as_the_unsupported_type() {
    // The rows span the namespace, the separator the resource part uses, and the relation to the
    // catalog: another type of a service that DOES own a covered kind, and services that own
    // none.
    let cases: [(&str, String); 6] = [
        (
            "a function, colon form",
            format!("arn:aws:lambda:us-east-1:{ACCOUNT}:function:checkout"),
        ),
        (
            "a table, slash form",
            format!("arn:aws:dynamodb:us-east-1:{ACCOUNT}:table/orders"),
        ),
        (
            "a role, whose ARN names no Region",
            format!("arn:aws:iam::{ACCOUNT}:role/service-role"),
        ),
        (
            "another type of a service that owns a covered kind",
            format!("arn:aws:ecs:us-east-1:{ACCOUNT}:service/orders/checkout"),
        ),
        (
            "another cache resource beside the covered kind",
            format!("arn:aws:elasticache:us-west-2:{ACCOUNT}:cluster:sessions-001"),
        ),
        (
            "a covered type token owned by a service the catalog covers no kind of",
            format!("arn:aws:emr-containers:us-east-1:{ACCOUNT}:cluster/a-resource"),
        ),
    ];

    for (case, resource_arn) in cases {
        for (operation, body) in judging_operations(&resource_arn) {
            let (router, engine) = build_router_with_engine();
            let case = format!("{case} on {operation}");
            let (status, _headers, answered) =
                call_in_query_mode(&router, operation, &body).await;
            assert_eq!(
                status, 400,
                "case {case:?}: a resource no detailed metrics are collected for must be refused \
                 with HTTP 400, got {status} with body {answered}"
            );
            assert_eq!(
                error_message(&answered),
                UNSUPPORTED_RESOURCE_TYPE,
                "case {case:?}: the refusal must name the type as the unsupported one it is, got \
                 {answered}"
            );
            assert!(
                held_configurations(&engine).is_empty(),
                "case {case:?}: a refused request must write nothing, got {:?}",
                held_configurations(&engine)
            );
        }
    }
}

/// The judgement is a function of the ARN alone, and the catalog is what divides the two
/// diagnoses: for EVERY kind the catalog covers, the same id is refused as the missing type
/// without its type token and reaches the lookup with it.
#[tokio::test]
async fn the_catalog_divides_the_two_diagnoses() {
    assert!(
        !cloudwatch::DETAILED_METRIC_RESOURCE_TYPES.is_empty(),
        "case \"the published catalog\": a catalog with no kind in it leaves these cases no \
         resource able to hold a configuration at all"
    );

    let (router, _engine) = build_router_with_engine();
    for &(vendor, resource_type) in &cloudwatch::DETAILED_METRIC_RESOURCE_TYPES {
        let case = format!("{vendor} {resource_type}");
        let without_type = format!("arn:aws:{vendor}:us-east-1:{ACCOUNT}:a-resource");
        let (status, _headers, answered) = call_in_query_mode(
            &router,
            "GetResourceMetricsConfiguration",
            &json!({"ResourceArn": without_type}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: the id without its type token states no type, got {status} with body \
             {answered}"
        );
        assert_eq!(
            error_message(&answered),
            MISSING_RESOURCE_TYPE,
            "case {case:?}: the id without its type token must earn the missing-type diagnosis, \
             got {answered}"
        );

        let with_type = format!("arn:aws:{vendor}:us-east-1:{ACCOUNT}:{resource_type}/a-resource");
        let (status, _headers, answered) = call_in_query_mode(
            &router,
            "GetResourceMetricsConfiguration",
            &json!({"ResourceArn": with_type}),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: the same id WITH its type token must reach the lookup, got {status} \
             with body {answered}"
        );
    }
}
