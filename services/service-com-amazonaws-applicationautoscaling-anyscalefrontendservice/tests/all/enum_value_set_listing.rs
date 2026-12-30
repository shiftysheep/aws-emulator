// SPDX-License-Identifier: CC0-1.0

//! How a request whose member is outside a modelled enumerated type is refused, end to end.
//!
//! The rule: such a request is refused with HTTP 400 `ValidationException` whose modelled
//! `Message` carries the counted constraint clause — `1 validation error detected: Value
//! '<value>' at '<member>' failed to satisfy constraint: Member must satisfy enum value set:
//! [<the type's admissible values>]` — with the value and the member taken from the REQUEST and
//! the set taken from the MODEL, listed in the order the request validator's own tables of those
//! values are walked rather than in the model's declaration order
//! (`crate::state::enum_value_sets`, which pins those tables).
//!
//! Asserted over a table rather than over one request: every operation of this service that
//! takes a `ServiceNamespace`, each with several values outside the type, and over the service's
//! OTHER enumerated type as well, so the rule is the member's and the type's rather than one
//! operation's.

use serde_json::{json, Value};

use super::emulator::{error_code, error_message, Emulator};

/// The `ServiceNamespace` set as a refusal lists it.
///
/// The VALUES are the model's own
/// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ServiceNamespace")`),
/// and the ORDER is the one the validator's table of them is walked in — stated here rather than
/// computed, so this suite pins the listing a caller reads instead of restating the derivation.
const LISTED_NAMESPACES: &str = "comprehend, rds, sagemaker, appstream, elasticmapreduce, \
                                 dynamodb, lambda, ecs, cassandra, ec2, neptune, kafka, \
                                 workspaces, custom-resource, elasticache";

/// A `ScalableDimension` the model declares, for a request whose NAMESPACE is the member under
/// test: a request may break one constraint at a time, so everything else it carries is legal.
const LEGAL_DIMENSION: &str = "ecs:service:DesiredCount";

/// The `ResourceId` form that dimension's resource type documents.
const LEGAL_RESOURCE_ID: &str = "service/default/web";

/// Values outside the `ServiceNamespace` type, one per way a caller gets a namespace wrong: a
/// name of the service rather than its namespace, a hyphenated spelling, the console's casing
/// (the type is case-sensitive), a near-miss plural and a prefix of a legal value.
const OUTSIDE_THE_NAMESPACE_TYPE: &[(&str, &str)] = &[
    ("a service name", "ecs-service"),
    ("a hyphenated spelling", "dynamo-db"),
    ("the console's casing", "DynamoDB"),
    ("a plural", "custom-resources"),
    ("a prefix of a legal value", "dynamo"),
];

/// One request per operation of this service that takes a `ServiceNamespace`, otherwise legal,
/// with `namespace` as the namespace — so the only constraint the request breaks is the one
/// under test. The operations are the model's
/// (`smithy_query(query="list_operations")`): every one whose input carries that member.
fn requests_naming(namespace: &str) -> Vec<(&'static str, Value)> {
    let identity = json!({
        "ServiceNamespace": namespace,
        "ResourceId": LEGAL_RESOURCE_ID,
        "ScalableDimension": LEGAL_DIMENSION,
    });
    let mut policy = identity.clone();
    policy["PolicyName"] = json!("scale-out");
    let mut scheduled = identity.clone();
    scheduled["ScheduledActionName"] = json!("nightly");
    let mut put_scheduled = scheduled.clone();
    put_scheduled["Schedule"] = json!("rate(5 minutes)");
    let mut forecast = policy.clone();
    forecast["StartTime"] = json!(0);
    forecast["EndTime"] = json!(3600);
    let mut registration = identity.clone();
    registration["MinCapacity"] = json!(1);
    registration["MaxCapacity"] = json!(5);
    let mut put_policy = policy.clone();
    put_policy["PolicyType"] = json!("StepScaling");
    let namespace_only = json!({ "ServiceNamespace": namespace });

    vec![
        ("DeleteScalingPolicy", policy.clone()),
        ("DeleteScheduledAction", scheduled),
        ("DeregisterScalableTarget", identity),
        ("DescribeScalableTargets", namespace_only.clone()),
        ("DescribeScalingActivities", namespace_only.clone()),
        ("DescribeScalingPolicies", namespace_only.clone()),
        ("DescribeScheduledActions", namespace_only),
        ("GetPredictiveScalingForecast", forecast),
        ("PutScalingPolicy", put_policy),
        ("PutScheduledAction", put_scheduled),
        ("RegisterScalableTarget", registration),
    ]
}

/// The clause a refusal of `value` at `member` carries, for a type whose admissible values are
/// `listed` — the one sentence this suite expects, spelled once.
fn expected_message(value: &str, member: &str, listed: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: Member must satisfy enum value set: [{listed}]"
    )
}

/// RULE: a `ServiceNamespace` outside the modelled type is refused with the counted constraint
/// clause, echoing the submitted value and listing the model's set in the validator's order —
/// at every operation that takes the member, for every way the value is wrong.
#[tokio::test]
async fn a_namespace_outside_the_type_is_refused_with_the_listed_value_set() {
    let emulator = Emulator::empty();

    for (how, namespace) in OUTSIDE_THE_NAMESPACE_TYPE {
        for (operation, request) in requests_naming(namespace) {
            let case = format!("{operation} with {how} ({namespace:?})");
            let (status, body) = emulator.call(operation, request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {body:?}"
            );
            // The member the model declares the text in, read as a client that follows the
            // model reads it.
            let stated = body
                .get("Message")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let expected = expected_message(namespace, "serviceNamespace", LISTED_NAMESPACES);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}

/// The `ScalableDimension` set as a refusal lists it.
///
/// The VALUES are the model's own
/// (`smithy_query(query="shape",shape="com.amazonaws.applicationautoscaling#ScalableDimension")`),
/// and the ORDER is the one the validator's tables of them are walked in — twenty-four values is
/// a count at which the table the clause is listed from and the table the values are handed in
/// have different widths, so two values of one listed bucket follow the handed table's order of
/// them rather than their own text (`crate::state::enum_value_sets`, which pins the derivation).
/// Spelled out here rather than computed, so this suite pins the listing a caller reads.
const LISTED_DIMENSIONS: &str =
    "cassandra:table:WriteCapacityUnits, dynamodb:index:ReadCapacityUnits, \
     cassandra:table:ReadCapacityUnits, dynamodb:index:WriteCapacityUnits, \
     appstream:fleet:DesiredCapacity, sagemaker:inference-component:DesiredCopyCount, \
     comprehend:document-classifier-endpoint:DesiredInferenceUnits, \
     ec2:spot-fleet-request:TargetCapacity, rds:cluster:ReadReplicaCount, \
     elasticache:cache-cluster:Nodes, elasticache:replication-group:Replicas, \
     workspaces:workspacespool:DesiredUserSessions, \
     sagemaker:variant:DesiredProvisionedConcurrency, dynamodb:table:WriteCapacityUnits, \
     kafka:broker-storage:VolumeSize, ecs:service:DesiredCount, \
     sagemaker:variant:DesiredInstanceCount, \
     comprehend:entity-recognizer-endpoint:DesiredInferenceUnits, \
     dynamodb:table:ReadCapacityUnits, lambda:function:ProvisionedConcurrency, \
     custom-resource:ResourceType:Property, neptune:cluster:ReadReplicaCount, \
     elasticache:replication-group:NodeGroups, elasticmapreduce:instancegroup:InstanceCount";

/// One request per operation of this service that takes a `ScalableDimension`, otherwise legal,
/// with `dimension` as the dimension — so the only constraint the request breaks is the one
/// under test. The operations are the model's
/// (`smithy_query(query="list_operations")`): every one whose input carries that member, each
/// with whatever else that input requires (`DescribeScalableTargets` narrows by a LIST of
/// resource ids, and a dimension filter is only read beside the resource it narrows).
fn requests_scaling(dimension: &str) -> Vec<(&'static str, Value)> {
    let identity = json!({
        "ServiceNamespace": "ecs",
        "ResourceId": LEGAL_RESOURCE_ID,
        "ScalableDimension": dimension,
    });
    let mut policy = identity.clone();
    policy["PolicyName"] = json!("scale-out");
    let mut scheduled = identity.clone();
    scheduled["ScheduledActionName"] = json!("nightly");
    let mut put_scheduled = scheduled.clone();
    put_scheduled["Schedule"] = json!("rate(5 minutes)");
    let mut forecast = policy.clone();
    forecast["StartTime"] = json!(0);
    forecast["EndTime"] = json!(3600);
    let mut registration = identity.clone();
    registration["MinCapacity"] = json!(1);
    registration["MaxCapacity"] = json!(5);
    let mut put_policy = policy.clone();
    put_policy["PolicyType"] = json!("StepScaling");
    let listing = json!({
        "ServiceNamespace": "ecs",
        "ResourceIds": [LEGAL_RESOURCE_ID],
        "ScalableDimension": dimension,
    });

    vec![
        ("DeleteScalingPolicy", policy),
        ("DeleteScheduledAction", scheduled),
        ("DeregisterScalableTarget", identity.clone()),
        ("DescribeScalableTargets", listing),
        ("DescribeScalingActivities", identity.clone()),
        ("DescribeScalingPolicies", identity.clone()),
        ("DescribeScheduledActions", identity),
        ("GetPredictiveScalingForecast", forecast),
        ("PutScalingPolicy", put_policy),
        ("PutScheduledAction", put_scheduled),
        ("RegisterScalableTarget", registration),
    ]
}

/// RULE, over the service's OTHER enumerated type: the same clause, naming the member the
/// walk found and listing `ScalableDimension`'s own set — every value the model declares for
/// that type, exactly once, in the order ITS tables are walked — at every operation that takes
/// the member, for every way the value is wrong.
#[tokio::test]
async fn a_dimension_outside_the_type_is_refused_listing_that_type_s_set() {
    use service_com_amazonaws_applicationautoscaling_anyscalefrontendservice::ops::types::SCALABLE_DIMENSION_VALUES;

    let emulator = Emulator::empty();
    // Dimensions outside the type, one per way a caller gets a dimension wrong: a scaling
    // property no dimension names, a legal value truncated, a legal value's singular, a property
    // of another namespace, and the console's casing (the type is case-sensitive).
    for (how, dimension) in [
        ("an unmodelled scaling property", "ecs:service:TaskCount"),
        ("a truncated property", "dynamodb:table:ReadCapacity"),
        ("a singular property", "dynamodb:table:WriteCapacityUnit"),
        (
            "a property of another namespace",
            "custom-resource:ResourceType:Capacity",
        ),
        ("the console's casing", "ECS:service:DesiredCount"),
    ] {
        for (operation, request) in requests_scaling(dimension) {
            let case = format!("{operation} with {how} ({dimension:?})");
            let (status, body) = emulator.call(operation, request).await;
            assert_eq!(
                status, 400,
                "case {case:?}: expected HTTP 400, got {status} {body:?}"
            );
            assert_eq!(
                error_code(&body),
                "ValidationException",
                "case {case:?}: expected a ValidationException, got {body:?}"
            );
            let stated = error_message(&body);
            let expected = expected_message(dimension, "scalableDimension", LISTED_DIMENSIONS);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    // The set the clause carries is the model's, re-ordered and nothing else: every declared
    // value exactly once.
    let listed: Vec<&str> = LISTED_DIMENSIONS.split(", ").collect();
    let mut held = listed.clone();
    held.sort_unstable();
    let mut declared = SCALABLE_DIMENSION_VALUES.to_vec();
    declared.sort_unstable();
    assert_eq!(
        held, declared,
        "case \"the listed set\": expected the declared value set listed once each, got \
         {listed:?}"
    );
}

/// RULE, the other direction: a namespace the type DOES admit is not refused by this clause —
/// so the listing is what a caller reads for a wrong value and nothing is refused for a right
/// one.
#[tokio::test]
async fn a_namespace_inside_the_type_is_not_refused() {
    use service_com_amazonaws_applicationautoscaling_anyscalefrontendservice::ops::types::SERVICE_NAMESPACE_VALUES;

    let emulator = Emulator::empty();
    for namespace in SERVICE_NAMESPACE_VALUES {
        let (status, body) = emulator
            .call(
                "DescribeScalableTargets",
                json!({ "ServiceNamespace": namespace }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {namespace:?}: expected HTTP 200 for a modelled namespace, got {status} \
             {body:?}"
        );
    }
}
