// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for `DeleteResourceMetricsConfiguration`: the configuration a resource stops
//! having, the removal of one that was never there, and the resource type that can hold none at
//! all.
//!
//! The rule under test: a removal stops this service holding the configuration of the resource
//! its ARN names and nothing else, so after it the resource reports as holding none and can be
//! configured again; a removal for a resource of a kind that CAN hold one but holds none is the
//! modelled `ResourceNotFoundException` naming the ARN the request was made with, and an ARN this
//! service can serve no configuration about is refused as a fault of the request before anything
//! is looked up or removed, in the shared diagnosis (`state::resource_arn_fault`) a read and a
//! write of a configuration make of the same ARN.
//!
//! Every table row is a distinct input along what that rule generalises over — the service and
//! resource type the ARN names, the partition and Region it names them in, which separator its
//! resource part uses, whether a selection is present and how many metric names it lists, whether
//! another resource's configuration stands beside the one removed, and the Region the request is
//! signed for — and the covered kinds are iterated off the catalog this service publishes
//! (`state::DETAILED_METRIC_RESOURCE_TYPES`), so no row is the single case the suite was written
//! around. What each removal left behind is asserted where a client sees it: through
//! `GetResourceMetricsConfiguration` and through a fresh `CreateResourceMetricsConfiguration`,
//! whose conflict the removal is what clears.

use crate::harness::{
    build_router_with_engine, call, call_in_query_mode, call_in_region, error_code, error_message,
};
use crate::resource_metrics_configurations::{
    given_configuration, read, reported, ACCOUNT, MISSING_RESOURCE_TYPE, UNSUPPORTED_RESOURCE_TYPE,
};
use serde_json::{json, Value};
use service_com_amazonaws_cloudwatch_graniteserviceversion20100801::state as cloudwatch;
use smithy_server_runtime::MultiServiceRouter;

/// The shape id a body names the fault this service's own API declares for a resource it did not
/// find under — the fully qualified id of the modelled `ResourceNotFoundException`, in this
/// service's versioned package.
const NOT_FOUND_SHAPE_ID: &str = "com.amazonaws.cloudwatch.v2010_08_01#ResourceNotFoundException";

/// The header a query-compatible client reads the legacy code and the fault side from.
const QUERY_ERROR_HEADER: &str = "x-amzn-query-error";

/// The legacy report of that fault, which is its `awsQueryError` code
/// (`smithy_query(query="operation",operation="DeleteResourceMetricsConfiguration")`) and the
/// fault side of a refusal the caller caused.
const NOT_FOUND_REPORT: &str = "ResourceNotFoundException;Sender";

/// The legacy report of the request-validation class.
const VALIDATION_REPORT: &str = "ValidationError;Sender";

/// The ARN of one resource of the kind `(vendor, resource_type)` names, in `partition` and
/// `region`, written with `separator` between the resource type and the id.
fn resource_arn(
    partition: &str,
    vendor: &str,
    region: &str,
    resource_type: &str,
    separator: char,
    id: &str,
) -> String {
    format!("arn:{partition}:{vendor}:{region}:{ACCOUNT}:{resource_type}{separator}{id}")
}

/// Remove the configuration of `resource_arn`, answering the HTTP status and body.
async fn remove(router: &MultiServiceRouter, resource_arn: &str) -> (u16, Value) {
    call(
        router,
        "DeleteResourceMetricsConfiguration",
        &json!({"ResourceArn": resource_arn}),
    )
    .await
}

/// Create the configuration of `resource_arn`, carrying `include_metrics` as its one metric
/// selection when the case states one, and answer the HTTP status and body.
async fn create(
    router: &MultiServiceRouter,
    resource_arn: &str,
    include_metrics: Option<&[&str]>,
) -> (u16, Value) {
    let body = match include_metrics {
        None => json!({"ResourceArn": resource_arn}),
        Some(names) => json!({
            "ResourceArn": resource_arn,
            "MetricSelections": [{"IncludeMetrics": names}],
        }),
    };
    call(router, "CreateResourceMetricsConfiguration", &body).await
}

/// The ARNs the store holds a configuration for, which is what a removal must leave minus the one
/// it removed, and a refused removal exactly as it found it.
fn held_configurations(engine: &engine::InMemoryEngine) -> Vec<String> {
    let state = cloudwatch::service_state(engine).expect("the service store is reachable");
    let store = state.lock();
    let mut arns: Vec<String> = store.resource_metrics_configurations.keys().cloned().collect();
    arns.sort();
    arns
}

/// A removal stops this service holding the configuration of the resource its ARN names — and
/// only that one: whichever covered kind, partition, Region, resource-part form and metric
/// selection the configuration was held with, the resource then reports as holding none while a
/// configuration held for another resource stands untouched.
#[tokio::test]
async fn removes_the_configuration_of_the_resource_it_names() {
    // The rows span the covered service and resource type, the partition and Region, the
    // separator the resource part uses, and the metric selection — absent (every available metric
    // collected), one name, several, and the modelled maximum of `MetricNameList` (`@length
    // 1..500`, `smithy_query(query="shape",shape="MetricNameList")`).
    let many: Vec<String> = (0..500).map(|index| format!("Metric{index}")).collect();
    let cases: [(&str, String, Option<Vec<String>>); 6] = [
        (
            "a cluster, collecting every available metric",
            resource_arn("aws", "ecs", "us-east-1", "cluster", '/', "orders-production"),
            None,
        ),
        (
            "a cluster, one metric named",
            resource_arn("aws", "ecs", "eu-west-1", "cluster", '/', "checkout"),
            Some(vec!["CpuUtilized".to_string()]),
        ),
        (
            "a cluster in another partition",
            resource_arn("aws-us-gov", "ecs", "us-gov-west-1", "cluster", '/', "restricted"),
            Some(vec![
                "MemoryUtilized".to_string(),
                "NetworkRxBytes".to_string(),
            ]),
        ),
        (
            "a cluster of another covered service",
            resource_arn("aws", "eks", "ap-southeast-2", "cluster", '/', "analytics"),
            Some(vec![
                "pod_cpu_utilization".to_string(),
                "node_filesystem_utilization".to_string(),
            ]),
        ),
        (
            "a cluster, as many metrics named as one selection holds",
            resource_arn("aws", "eks", "sa-east-1", "cluster", '/', "batch"),
            Some(many),
        ),
        (
            "a cache fleet, whose resource part is written with a colon",
            resource_arn("aws", "elasticache", "us-west-2", "replicationgroup", ':', "sessions"),
            Some(vec!["CurrConnections".to_string()]),
        ),
    ];

    // One resource whose configuration no row removes, so each row also states what a removal
    // leaves alone.
    let untouched = resource_arn("aws", "ecs", "us-east-1", "cluster", '/', "kept");

    for (case, arn, include_metrics) in cases {
        let (router, engine) = build_router_with_engine();
        given_configuration(&engine, &arn, include_metrics);
        given_configuration(&engine, &untouched, Some(vec!["CpuUtilized".to_string()]));

        let (status, body) = remove(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: removing a held configuration must answer HTTP 200, got {status} \
             with body {body}"
        );
        assert_eq!(
            body.as_object().map(serde_json::Map::len),
            Some(0),
            "case {case:?}: the removal's output shape carries no members, got {body}"
        );

        let (status, body) = read(&router, &arn).await;
        assert_eq!(
            status, 404,
            "case {case:?}: after the removal the resource must report as holding no \
             configuration, got {status} with body {body}"
        );
        assert_eq!(
            held_configurations(&engine),
            vec![untouched.clone()],
            "case {case:?}: the removal must leave every other resource's configuration exactly \
             as it was"
        );

        let (status, body) = read(&router, &untouched).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the configuration of another resource must still be reported, got \
             {status} with body {body}"
        );
        assert_eq!(
            reported(&body).get("ResourceArn").and_then(Value::as_str),
            Some(untouched.as_str()),
            "case {case:?}: the configuration still reported must be the other resource's, got \
             {body}"
        );
    }
}

/// EVERY kind the published catalog covers is removable, and a resource of such a kind that holds
/// no configuration is reported absent rather than refused — the removal is a LOOKUP of the ARN.
#[tokio::test]
async fn every_covered_kind_is_removable() {
    assert!(
        !cloudwatch::DETAILED_METRIC_RESOURCE_TYPES.is_empty(),
        "case \"the published catalog\": a catalog with no kind in it leaves these cases nothing \
         to assert, and no resource able to hold a configuration at all"
    );

    for &(vendor, resource_type) in &cloudwatch::DETAILED_METRIC_RESOURCE_TYPES {
        for separator in ['/', ':'] {
            let case = format!("{vendor} {resource_type} with {separator:?}");
            let (router, engine) = build_router_with_engine();
            let held_for = resource_arn(
                "aws",
                vendor,
                "us-west-2",
                resource_type,
                separator,
                "a-resource",
            );
            let nothing_held_for = resource_arn(
                "aws",
                vendor,
                "us-west-2",
                resource_type,
                separator,
                "another",
            );
            given_configuration(&engine, &held_for, None);

            let (status, body) = remove(&router, &held_for).await;
            assert_eq!(
                status, 200,
                "case {case:?}: a held configuration of a covered kind must be removable, got \
                 {status} with body {body}"
            );

            let (status, body) = remove(&router, &nothing_held_for).await;
            assert_eq!(
                status, 404,
                "case {case:?}: a covered kind holding no configuration must be reported absent, \
                 got {status} with body {body}"
            );
            assert_eq!(
                error_code(&body),
                "ResourceNotFoundException",
                "case {case:?}: an absent configuration must carry the modelled code, got {body}"
            );
            assert!(
                held_configurations(&engine).is_empty(),
                "case {case:?}: neither call may leave a configuration behind, got {:?}",
                held_configurations(&engine)
            );
        }
    }
}

/// A removal of a resource that CAN hold a configuration, but holds none, reports that the
/// resource the ARN names was not found — the class named in full, its legacy code, and the
/// sentence naming the ARN the removal was made with. A SECOND removal of one configuration is
/// that same answer, because the first one left nothing behind.
#[tokio::test]
async fn reports_a_configuration_that_does_not_exist() {
    let seeded = resource_arn("aws", "ecs", "us-east-1", "cluster", '/', "orders-production");
    // The rows span the resource kind, the form its resource part is written in, the partition
    // and Region, whether the store holds a configuration for ANOTHER resource of the same kind,
    // and whether this very resource had one that was already removed.
    let cases: [(&str, String, bool, bool); 6] = [
        (
            "a cluster nothing is held for, with an empty store",
            resource_arn("aws", "ecs", "us-east-1", "cluster", '/', "staging"),
            false,
            false,
        ),
        (
            "a cluster nothing is held for, beside one that is",
            resource_arn("aws", "ecs", "us-east-1", "cluster", '/', "development"),
            true,
            false,
        ),
        (
            "a cluster of another covered service nothing is held for",
            resource_arn("aws", "eks", "eu-central-1", "cluster", '/', "analytics"),
            true,
            false,
        ),
        (
            "a cache fleet nothing is held for, its resource part written with a colon",
            resource_arn("aws", "elasticache", "us-west-2", "replicationgroup", ':', "sessions"),
            false,
            false,
        ),
        (
            "a cluster of another partition nothing is held for",
            resource_arn("aws-cn", "ecs", "cn-north-1", "cluster", '/', "beijing"),
            false,
            false,
        ),
        (
            "a cluster whose configuration was already removed",
            resource_arn("aws", "eks", "us-east-2", "cluster", '/', "retired"),
            true,
            true,
        ),
    ];

    for (case, arn, hold_another, already_removed) in cases {
        let (router, engine) = build_router_with_engine();
        if hold_another {
            given_configuration(&engine, &seeded, None);
        }
        if already_removed {
            given_configuration(&engine, &arn, Some(vec!["pod_cpu_utilization".to_string()]));
            let (status, body) = remove(&router, &arn).await;
            assert_eq!(
                status, 200,
                "case {case:?}: the first removal must answer HTTP 200, got {status} with body \
                 {body}"
            );
        }

        let (status, headers, body) = call_in_query_mode(
            &router,
            "DeleteResourceMetricsConfiguration",
            &json!({"ResourceArn": arn}),
        )
        .await;
        assert_eq!(
            status, 404,
            "case {case:?}: a resource that holds no configuration must be reported with HTTP \
             404, got {status} with body {body}"
        );
        assert_eq!(
            body.get("__type").and_then(Value::as_str),
            Some(NOT_FOUND_SHAPE_ID),
            "case {case:?}: the refusal must name the fault the API declares in full, got {body}"
        );
        let report = headers
            .get(QUERY_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            report, NOT_FOUND_REPORT,
            "case {case:?}: the refusal must report the legacy code a query client branches on, \
             got {report:?} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            format!("Resource with ARN '{arn}' not found"),
            "case {case:?}: the refusal must name the ARN it was made with, got {body}"
        );
        for absent in ["ResourceType", "ResourceId"] {
            assert_eq!(
                body.get(absent),
                None,
                "case {case:?}: the ARN in the sentence is what names the resource, so {absent} \
                 must be absent, got {body}"
            );
        }
        assert_eq!(
            held_configurations(&engine),
            if hold_another {
                vec![seeded.clone()]
            } else {
                Vec::new()
            },
            "case {case:?}: a removal that found nothing must change nothing a later caller sees"
        );
    }
}

/// A removal whose ARN this service can serve no configuration about is refused as a fault of the
/// request, in the SHARED diagnosis the read and the write of a configuration make: a resource
/// part stating no resource type is answered about the type it is missing, and one that does
/// state a type, of a kind no detailed metrics are collected for, about that kind.
#[tokio::test]
async fn refuses_a_resource_no_detailed_metrics_are_collected_for() {
    // The rows span the service namespace, the resource type within a service that DOES carry
    // detailed metrics for another type, and the separator the resource part uses. Each ARN
    // satisfies the modelled `ResourceArn` pattern
    // (`^arn:[a-zA-Z0-9-]+:[a-zA-Z0-9-]+:[a-zA-Z0-9-]*:\d{12}:.+$`,
    // `smithy_query(query="shape",shape="ResourceArn")`), so each one reaches the handler.
    let mut cases: Vec<(String, String, &str)> = vec![
        (
            "a stream".to_string(),
            format!("arn:aws:kinesis:us-east-1:{ACCOUNT}:stream/orders"),
            UNSUPPORTED_RESOURCE_TYPE,
        ),
        (
            "a function".to_string(),
            format!("arn:aws:lambda:us-east-1:{ACCOUNT}:function:checkout"),
            UNSUPPORTED_RESOURCE_TYPE,
        ),
        (
            "a table".to_string(),
            format!("arn:aws:dynamodb:us-east-1:{ACCOUNT}:table/orders"),
            UNSUPPORTED_RESOURCE_TYPE,
        ),
        (
            "a role, whose ARN names no Region".to_string(),
            format!("arn:aws:iam::{ACCOUNT}:role/service-role"),
            UNSUPPORTED_RESOURCE_TYPE,
        ),
        (
            "an alarm of this service".to_string(),
            format!("arn:aws:cloudwatch:us-east-1:{ACCOUNT}:alarm:cpu-high"),
            UNSUPPORTED_RESOURCE_TYPE,
        ),
        (
            "a compute instance, whose extra collection its own service switches on".to_string(),
            format!("arn:aws:ec2:us-west-2:{ACCOUNT}:instance/i-00000000000000001"),
            UNSUPPORTED_RESOURCE_TYPE,
        ),
        (
            "another type of the same service as a covered one".to_string(),
            format!("arn:aws:ecs:us-east-1:{ACCOUNT}:service/orders/checkout"),
            UNSUPPORTED_RESOURCE_TYPE,
        ),
        (
            "a single cache cluster, beside the covered type of the same service".to_string(),
            format!("arn:aws:elasticache:us-west-2:{ACCOUNT}:cluster:sessions-001"),
            UNSUPPORTED_RESOURCE_TYPE,
        ),
        (
            "a queue, whose resource part states no type at all".to_string(),
            format!("arn:aws:sqs:us-east-1:{ACCOUNT}:orders"),
            MISSING_RESOURCE_TYPE,
        ),
    ];
    // Every covered type, in the forms that address no resource of it, so the catalog itself
    // supplies these rows: the type token ALONE states no type at all, while the type with an
    // empty id after it states one this service then collects nothing for — the two halves of the
    // shared judgement, in both forms a resource part is written in.
    for &(vendor, resource_type) in &cloudwatch::DETAILED_METRIC_RESOURCE_TYPES {
        cases.push((
            format!("the {vendor} {resource_type} type alone"),
            format!("arn:aws:{vendor}:us-east-1:{ACCOUNT}:{resource_type}"),
            MISSING_RESOURCE_TYPE,
        ));
        for separator in ['/', ':'] {
            cases.push((
                format!("the {vendor} {resource_type} type with an empty id, {separator:?} form"),
                resource_arn("aws", vendor, "us-east-1", resource_type, separator, ""),
                UNSUPPORTED_RESOURCE_TYPE,
            ));
        }
    }

    let (router, engine) = build_router_with_engine();
    for (case, arn, expected) in cases {
        let (status, headers, body) = call_in_query_mode(
            &router,
            "DeleteResourceMetricsConfiguration",
            &json!({"ResourceArn": arn}),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case:?}: a resource no detailed metrics are collected for must be refused \
             with HTTP 400, got {status} with body {body}"
        );
        let report = headers
            .get(QUERY_ERROR_HEADER)
            .and_then(|value| value.to_str().ok())
            .unwrap_or_default();
        assert_eq!(
            report, VALIDATION_REPORT,
            "case {case:?}: the refusal must report the code a CloudWatch client branches on, got \
             {report:?} with body {body}"
        );
        assert_eq!(
            error_message(&body),
            expected,
            "case {case:?}: the refusal must say what about the request cannot be served, got \
             {body}"
        );
    }
    assert!(
        held_configurations(&engine).is_empty(),
        "case \"after every refusal\": a refused removal must write nothing, got {:?}",
        held_configurations(&engine)
    );
}

/// The ARN is judged BEFORE anything is looked up or removed: a resource no detailed metrics are
/// collected for is refused even when the store happens to hold a configuration under that very
/// ARN, which no writer of a configuration could have left there, and that configuration is still
/// there afterwards.
#[tokio::test]
async fn judges_the_resource_before_removing_anything() {
    let (router, engine) = build_router_with_engine();
    let arn = format!("arn:aws:kinesis:us-east-1:{ACCOUNT}:stream/orders");
    given_configuration(&engine, &arn, None);

    let (status, body) = remove(&router, &arn).await;
    assert_eq!(
        status, 400,
        "case \"a held configuration of an unsupported resource\": the request must still be \
         refused with HTTP 400, got {status} with body {body}"
    );
    assert_eq!(
        error_message(&body),
        UNSUPPORTED_RESOURCE_TYPE,
        "case \"a held configuration of an unsupported resource\": the refusal must be the one \
         the resource earns, got {body}"
    );
    assert_eq!(
        held_configurations(&engine),
        vec![arn],
        "case \"a held configuration of an unsupported resource\": a refused removal must remove \
         nothing"
    );
}

/// The removal is what clears the ONE configuration a resource may have: a second create is
/// refused as a conflict while the configuration stands, and succeeds again once it is removed —
/// end to end through the writer and the reader of this store, in both resource-part forms.
#[tokio::test]
async fn removal_lets_the_resource_be_configured_again() {
    let cases: [(&str, String, Option<&[&str]>); 3] = [
        (
            "a cluster first configured for every metric",
            resource_arn("aws", "ecs", "us-east-1", "cluster", '/', "orders-production"),
            None,
        ),
        (
            "a cluster first configured for one metric",
            resource_arn("aws", "eks", "eu-west-1", "cluster", '/', "analytics"),
            Some(&["pod_cpu_utilization"]),
        ),
        (
            "a cache fleet, whose resource part is written with a colon",
            resource_arn("aws", "elasticache", "us-west-2", "replicationgroup", ':', "sessions"),
            Some(&["CurrConnections", "CacheHits"]),
        ),
    ];

    for (case, arn, include_metrics) in cases {
        let (router, engine) = build_router_with_engine();
        let (status, body) = create(&router, &arn, include_metrics).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the first create must answer HTTP 200, got {status} with body {body}"
        );

        let (status, body) = create(&router, &arn, include_metrics).await;
        assert_eq!(
            status, 409,
            "case {case:?}: a second create while the configuration stands must be refused as a \
             conflict, got {status} with body {body}"
        );

        let (status, body) = remove(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: removing the configuration must answer HTTP 200, got {status} with \
             body {body}"
        );
        assert!(
            held_configurations(&engine).is_empty(),
            "case {case:?}: the removal must leave the store holding no configuration, got {:?}",
            held_configurations(&engine)
        );

        // The resource now has none, so it can be configured again — with a DIFFERENT selection,
        // which is what a reader then reports.
        let (status, body) = create(&router, &arn, Some(&["CpuUtilized"])).await;
        assert_eq!(
            status, 200,
            "case {case:?}: a create after the removal must answer HTTP 200, got {status} with \
             body {body}"
        );
        let (status, body) = read(&router, &arn).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the recreated configuration must be reported, got {status} with body \
             {body}"
        );
        let configuration = reported(&body);
        assert_eq!(
            configuration.get("ResourceArn").and_then(Value::as_str),
            Some(arn.as_str()),
            "case {case:?}: the configuration must be reported for the resource it was created \
             for, got {configuration}"
        );
        let names: Vec<String> = configuration
            .get("MetricSelections")
            .and_then(Value::as_array)
            .map(|selections| {
                selections
                    .iter()
                    .filter_map(|selection| selection.get("IncludeMetrics"))
                    .filter_map(Value::as_array)
                    .flatten()
                    .filter_map(Value::as_str)
                    .map(str::to_string)
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            names,
            vec!["CpuUtilized".to_string()],
            "case {case:?}: the configuration reported must be the one created AFTER the \
             removal, got {configuration}"
        );
    }
}

/// The Region the request is signed for does not select what a removal removes: a configuration
/// is held under the ARN of the resource it applies to, and that ARN names the Region that
/// resource lives in.
#[tokio::test]
async fn the_signing_region_does_not_select_what_is_removed() {
    for region in ["us-east-1", "eu-west-1", "ap-northeast-1"] {
        let (router, engine) = build_router_with_engine();
        let arn = resource_arn("aws", "ecs", "us-west-2", "cluster", '/', "orders-production");
        given_configuration(&engine, &arn, Some(vec!["CpuUtilized".to_string()]));

        let (status, body) = call_in_region(
            &router,
            region,
            "DeleteResourceMetricsConfiguration",
            &json!({"ResourceArn": arn}),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {region:?}: a removal signed for any Region must remove the configuration the \
             ARN names, got {status} with body {body}"
        );
        assert!(
            held_configurations(&engine).is_empty(),
            "case {region:?}: the configuration must be gone, got {:?}",
            held_configurations(&engine)
        );
    }
}
