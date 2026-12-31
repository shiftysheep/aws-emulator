// SPDX-License-Identifier: CC0-1.0

//! The ORDER a constraint-violation clause lists an enumerated type's admissible values in.
//!
//! ONE rule is pinned here, over a TABLE spanning the enumerated types this service's request
//! members carry rather than the one member that raised the question: a value outside such a
//! type is refused with the constraint-violation sentence — `1 validation error detected:
//! Value '<value>' at '<member path>' failed to satisfy constraint: Member must satisfy enum
//! value set: [<values>]` — and the values are listed in the order this front door lists that
//! TYPE's set, which is neither the order the model declares them in nor their sorted order.
//! The order belongs to the type, so it is the same whichever member carries it, whichever
//! operation receives it and at whatever depth the member sits — which the last test drives
//! directly, over one type carried at three places.
//!
//! Which values an enum admits is a different question, pinned over every enum member of
//! every request shape in [`crate::off_enum_member_refusals`]; what this suite adds is the
//! order they are LISTED in, so the two cannot drift: that suite reads the set, this one reads
//! the sequence.
//!
//! Every expected order is spelled out here rather than computed, so a wrong order in the
//! implementation cannot make this suite pass. The rows differ along what the rule generalises
//! over: WHICH enumerated type the member targets (seven of them, with two, three, four, five,
//! eight and thirteen values), the OPERATION that receives the off-enum value, the DEPTH the
//! member sits at (a top-level member, a member of a structure inside a list, a member of a
//! structure inside a list inside a list), the FORM of the value that misses the set, and
//! whether the type's set has two values that share a bucket of the table the listing is read
//! from.
//!
//! The second test pins the other half of the same rule: the listing holds exactly the values
//! the model lists, and is NOT their sorted order, so a clause that happened to agree with one
//! of those would fail here rather than pass by coincidence.
//!
//! The harness (router, dispatch, error-body readers) is reused from
//! [`crate::scaling_plan_lifecycle`]; nothing here builds a second one.

use serde_json::{json, Value};

use service_com_amazonaws_autoscalingplans_anyscalescalingplannerfrontendservice::ops::get_scaling_plan_resource_forecast_data::{
    FORECAST_SCALABLE_DIMENSION, FORECAST_SERVICE_NAMESPACE,
};
use service_com_amazonaws_autoscalingplans_anyscalescalingplannerfrontendservice::ops::types::{
    FORECAST_DATA_TYPE_VALUES, METRIC_STATISTIC_VALUES,
    PREDICTIVE_SCALING_MAX_CAPACITY_BEHAVIOR_VALUES, PREDICTIVE_SCALING_MODE_VALUES,
    SCALABLE_DIMENSION_VALUES, SCALING_METRIC_TYPE_VALUES, SERVICE_NAMESPACE_VALUES,
};

use crate::scaling_plan_lifecycle::{
    error_code, error_message, now_secs, simple_instructions, stack_source, Emulator,
};

/// The plan the update and forecast rows name, so no row is refused for naming no plan.
const STORED_PLAN: &str = "enum order plan";

/// A plan name the create rows use, which this suite never stores.
const NEW_PLAN: &str = "another order plan";

/// The only scaling-plan version the model documents as valid.
const ONLY_VERSION: i64 = 1;

/// The Auto Scaling group [`simple_instructions`] instructs, which the forecast rows name.
const FORECAST_RESOURCE_ID: &str = "autoScalingGroup/my-asg";

/// The `MetricStatistic` set as a clause lists it.
///
/// The VALUES are the model's own
/// (`smithy_query(query="shape",shape="MetricStatistic")` lists them `Average`, `Minimum`,
/// `Maximum`, `SampleCount`, `Sum`); the ORDER is the one this front door lists them in.
const LISTED_STATISTICS: &str = "Maximum, SampleCount, Sum, Minimum, Average";

/// The `ForecastDataType` set as a clause lists it, from
/// `smithy_query(query="shape",shape="ForecastDataType")`.
const LISTED_FORECAST_DATA_TYPES: &str =
    "LoadForecast, ScheduledActionMinCapacity, CapacityForecast, ScheduledActionMaxCapacity";

/// The `ScalingMetricType` set as a clause lists it, from
/// `smithy_query(query="shape",shape="ScalingMetricType")` — thirteen values, two of which
/// share a bucket of the table the listing is read from and are therefore listed in the order
/// that bucket's chain carries them.
const LISTED_SCALING_METRIC_TYPES: &str =
    "EC2SpotFleetRequestAverageCPUUtilization, RDSReaderAverageDatabaseConnections, \
     ASGAverageCPUUtilization, ECSServiceAverageMemoryUtilization, \
     EC2SpotFleetRequestAverageNetworkOut, ASGAverageNetworkOut, \
     DynamoDBReadCapacityUtilization, ASGAverageNetworkIn, EC2SpotFleetRequestAverageNetworkIn, \
     DynamoDBWriteCapacityUtilization, RDSReaderAverageCPUUtilization, ALBRequestCountPerTarget, \
     ECSServiceAverageCPUUtilization";

/// The `ServiceNamespace` set as a clause lists it, from
/// `smithy_query(query="shape",shape="ServiceNamespace")`.
const LISTED_SERVICE_NAMESPACES: &str = "rds, dynamodb, ec2, ecs, autoscaling";

/// The `PredictiveScalingMode` set as a clause lists it, from
/// `smithy_query(query="shape",shape="PredictiveScalingMode")` — the forecast-only mode first.
const LISTED_PREDICTIVE_SCALING_MODES: &str = "ForecastOnly, ForecastAndScale";

/// The `PredictiveScalingMaxCapacityBehavior` set as a clause lists it, from
/// `smithy_query(query="shape",shape="PredictiveScalingMaxCapacityBehavior")` — the behaviour
/// that raises the maximum to the forecast, then the one that enforces the maximum, then the
/// one that raises it by a buffer. Its first two values share a bucket of the table the
/// listing is read from.
const LISTED_MAX_CAPACITY_BEHAVIOURS: &str =
    "SetMaxCapacityToForecastCapacity, SetForecastCapacityToMaxCapacity, \
     SetMaxCapacityAboveForecastCapacity";

/// The `ScalableDimension` set as a clause lists it, from
/// `smithy_query(query="shape",shape="ScalableDimension")` — eight values, the widest set this
/// service carries at more than one depth.
const LISTED_SCALABLE_DIMENSIONS: &str =
    "dynamodb:table:ReadCapacityUnits, autoscaling:autoScalingGroup:DesiredCapacity, \
     dynamodb:index:ReadCapacityUnits, rds:cluster:ReadReplicaCount, \
     dynamodb:index:WriteCapacityUnits, dynamodb:table:WriteCapacityUnits, \
     ec2:spot-fleet-request:TargetCapacity, ecs:service:DesiredCount";

/// The whole sentence a value outside `path`'s enumerated type earns.
fn expected_refusal(path: &str, value: &str, listed: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
         constraint: Member must satisfy enum value set: [{listed}]"
    )
}

/// A `GetScalingPlanResourceForecastData` request carrying every member the model marks
/// required, over a window well inside the documented limits, so only the member a row varies
/// can refuse it.
fn forecast_request(namespace: &str, dimension: &str, data_type: &str) -> Value {
    let start = now_secs();
    json!({
        "ScalingPlanName": STORED_PLAN,
        "ScalingPlanVersion": ONLY_VERSION,
        "ServiceNamespace": namespace,
        "ResourceId": FORECAST_RESOURCE_ID,
        "ScalableDimension": dimension,
        "ForecastDataType": data_type,
        "StartTime": start,
        "EndTime": start + 3_600,
    })
}

/// The valid one-instruction list both write paths accept, with `member` replaced.
fn instruction_with(member: &str, value: Value) -> Value {
    let mut instruction = simple_instructions().remove(0);
    instruction[member] = value;
    json!([instruction])
}

/// A `CreateScalingPlan` request storing `instructions` under a name this suite never holds.
fn create_request(instructions: Value) -> Value {
    json!({
        "ScalingPlanName": NEW_PLAN,
        "ApplicationSource": stack_source(2),
        "ScalingInstructions": instructions,
    })
}

/// An `UpdateScalingPlan` request replacing the stored plan's instructions.
fn update_request(instructions: Value) -> Value {
    json!({
        "ScalingPlanName": STORED_PLAN,
        "ScalingPlanVersion": ONLY_VERSION,
        "ScalingInstructions": instructions,
    })
}

/// One row: the case, the operation, the request, the member path the refusal names, the value
/// the request carried there, the model's own value list for that member, and the listing the
/// clause has to state.
struct Row {
    case: &'static str,
    operation: &'static str,
    request: Value,
    path: &'static str,
    value: &'static str,
    declared: &'static [&'static str],
    listed: &'static str,
}

/// Every row this suite drives: the service's enumerated types, each at a member, a depth and
/// an operation of its own.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a customized SCALING metric's statistic, inside a list inside a list",
            operation: "CreateScalingPlan",
            request: create_request(instruction_with(
                "TargetTrackingConfigurations",
                json!([{
                    "CustomizedScalingMetricSpecification": {
                        "MetricName": "my-metric",
                        "Namespace": "MyApp",
                        "Statistic": "sum",
                    },
                    "TargetValue": 40.0,
                }]),
            )),
            path: "scalingInstructions.1.member.targetTrackingConfigurations.1.member.\
                   customizedScalingMetricSpecification.statistic",
            value: "sum",
            declared: METRIC_STATISTIC_VALUES,
            listed: LISTED_STATISTICS,
        },
        Row {
            case: "the SAME enumerated type on a different member and depth",
            operation: "CreateScalingPlan",
            request: create_request(instruction_with(
                "CustomizedLoadMetricSpecification",
                json!({ "MetricName": "my-load", "Namespace": "MyApp", "Statistic": "sum" }),
            )),
            path: "scalingInstructions.1.member.customizedLoadMetricSpecification.statistic",
            value: "sum",
            declared: METRIC_STATISTIC_VALUES,
            listed: LISTED_STATISTICS,
        },
        Row {
            case: "a predefined scaling metric type on the update path",
            operation: "UpdateScalingPlan",
            request: update_request(instruction_with(
                "TargetTrackingConfigurations",
                json!([{
                    "PredefinedScalingMetricSpecification": {
                        "PredefinedScalingMetricType": "ASGAverageCpuUtilization"
                    },
                    "TargetValue": 40.0,
                }]),
            )),
            path: "scalingInstructions.1.member.targetTrackingConfigurations.1.member.\
                   predefinedScalingMetricSpecification.predefinedScalingMetricType",
            value: "ASGAverageCpuUtilization",
            declared: SCALING_METRIC_TYPE_VALUES,
            listed: LISTED_SCALING_METRIC_TYPES,
        },
        Row {
            case: "a forecast data type, a top-level member of a read",
            operation: "GetScalingPlanResourceForecastData",
            request: forecast_request(
                FORECAST_SERVICE_NAMESPACE,
                FORECAST_SCALABLE_DIMENSION,
                "loadForecast",
            ),
            path: "forecastDataType",
            value: "loadForecast",
            declared: FORECAST_DATA_TYPE_VALUES,
            listed: LISTED_FORECAST_DATA_TYPES,
        },
        Row {
            case: "a service namespace, the other top-level member of that read",
            operation: "GetScalingPlanResourceForecastData",
            request: forecast_request(
                "AutoScaling",
                FORECAST_SCALABLE_DIMENSION,
                "CapacityForecast",
            ),
            path: "serviceNamespace",
            value: "AutoScaling",
            declared: SERVICE_NAMESPACE_VALUES,
            listed: LISTED_SERVICE_NAMESPACES,
        },
        Row {
            case: "a two-value enum inside a list element, on the create path",
            operation: "CreateScalingPlan",
            request: create_request(instruction_with("PredictiveScalingMode", json!("Forecast"))),
            path: "scalingInstructions.1.member.predictiveScalingMode",
            value: "Forecast",
            declared: PREDICTIVE_SCALING_MODE_VALUES,
            listed: LISTED_PREDICTIVE_SCALING_MODES,
        },
        Row {
            case: "that same member on the update path",
            operation: "UpdateScalingPlan",
            request: update_request(instruction_with(
                "PredictiveScalingMode",
                json!("forecastonly"),
            )),
            path: "scalingInstructions.1.member.predictiveScalingMode",
            value: "forecastonly",
            declared: PREDICTIVE_SCALING_MODE_VALUES,
            listed: LISTED_PREDICTIVE_SCALING_MODES,
        },
        Row {
            case: "that same member, missed by an empty value",
            operation: "CreateScalingPlan",
            request: create_request(instruction_with("PredictiveScalingMode", json!(""))),
            path: "scalingInstructions.1.member.predictiveScalingMode",
            value: "",
            declared: PREDICTIVE_SCALING_MODE_VALUES,
            listed: LISTED_PREDICTIVE_SCALING_MODES,
        },
        Row {
            case: "the three-value max-capacity behaviour enum",
            operation: "CreateScalingPlan",
            request: create_request(instruction_with(
                "PredictiveScalingMaxCapacityBehavior",
                json!("SetMaxCapacity"),
            )),
            path: "scalingInstructions.1.member.predictiveScalingMaxCapacityBehavior",
            value: "SetMaxCapacity",
            declared: PREDICTIVE_SCALING_MAX_CAPACITY_BEHAVIOR_VALUES,
            listed: LISTED_MAX_CAPACITY_BEHAVIOURS,
        },
        Row {
            case: "the eight scalable dimensions, inside a list element",
            operation: "UpdateScalingPlan",
            request: update_request(instruction_with(
                "ScalableDimension",
                json!("dynamodb:table:Nonsense"),
            )),
            path: "scalingInstructions.1.member.scalableDimension",
            value: "dynamodb:table:Nonsense",
            declared: SCALABLE_DIMENSION_VALUES,
            listed: LISTED_SCALABLE_DIMENSIONS,
        },
        Row {
            case: "the same dimensions as a top-level member of the forecast read",
            operation: "GetScalingPlanResourceForecastData",
            request: forecast_request(
                FORECAST_SERVICE_NAMESPACE,
                "autoscaling:autoScalingGroup:Nonsense",
                "CapacityForecast",
            ),
            path: "scalableDimension",
            value: "autoscaling:autoScalingGroup:Nonsense",
            declared: SCALABLE_DIMENSION_VALUES,
            listed: LISTED_SCALABLE_DIMENSIONS,
        },
    ]
}

/// An emulator holding the one settled plan the update and forecast rows name.
async fn with_one_stored_plan() -> Emulator {
    let emulator = Emulator::new();
    emulator
        .ok(
            "CreateScalingPlan",
            json!({
                "ScalingPlanName": STORED_PLAN,
                "ApplicationSource": stack_source(1),
                "ScalingInstructions": simple_instructions(),
            }),
        )
        .await;
    emulator.make_all_due();
    emulator
}

#[tokio::test]
async fn an_enum_value_set_is_listed_in_this_services_order() {
    let emulator = with_one_stored_plan().await;

    for row in rows() {
        let expected = expected_refusal(row.path, row.value, row.listed);
        let (status, body) = emulator.call(row.operation, &row.request).await;
        assert_eq!(
            (status, error_code(&body)),
            (400, "ValidationException"),
            "case {:?}: expected a 400 ValidationException, got {status} with {body}",
            row.case
        );
        let actual = error_message(&body);
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn the_listed_order_holds_the_models_values_and_is_not_their_sorted_order() {
    let emulator = with_one_stored_plan().await;

    for row in rows() {
        // The set the clause states, read back out of the sentence.
        let (_, body) = emulator.call(row.operation, &row.request).await;
        let actual = error_message(&body);
        let listed: Vec<&str> = actual
            .split_once("enum value set: [")
            .and_then(|(_, tail)| tail.strip_suffix(']'))
            .unwrap_or_else(|| {
                panic!("case {:?}: the message states no enum value set: {actual:?}", row.case)
            })
            .split(", ")
            .collect();

        // Nothing is added to or dropped from the set: only its order moves.
        let mut held = listed.clone();
        held.sort_unstable();
        let mut sorted = row.declared.to_vec();
        sorted.sort_unstable();
        assert_eq!(
            held, sorted,
            "case {:?}: expected every value the model lists exactly once, got {listed:?}",
            row.case
        );

        // And the order is the SERVICE's: a set of more than two values is not listed in its
        // sorted order, so a listing that merely echoed the set it was handed would fail here.
        assert!(
            listed.len() < 3 || listed != sorted,
            "case {:?}: the listing must not be the sorted order, got {listed:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn the_value_set_is_listed_in_the_same_order_for_every_carrier_of_one_enum() {
    let emulator = with_one_stored_plan().await;

    // One enumerated type carried at three different places — an instruction member of each
    // write path and a top-level member of the forecast read — must be listed the same way at
    // each: the order belongs to the type, not to the member that carries it.
    let carriers: Vec<(&str, &str, Value, &str)> = vec![
        (
            "the create path's instruction member",
            "CreateScalingPlan",
            create_request(instruction_with("ScalableDimension", json!("nope"))),
            "scalingInstructions.1.member.scalableDimension",
        ),
        (
            "the update path's instruction member",
            "UpdateScalingPlan",
            update_request(instruction_with("ScalableDimension", json!("nope"))),
            "scalingInstructions.1.member.scalableDimension",
        ),
        (
            "the forecast read's own member",
            "GetScalingPlanResourceForecastData",
            forecast_request(FORECAST_SERVICE_NAMESPACE, "nope", "CapacityForecast"),
            "scalableDimension",
        ),
    ];

    for (case, operation, request, path) in carriers {
        let (_, body) = emulator.call(operation, &request).await;
        let reported = error_message(&body);
        let expected = expected_refusal(path, "nope", LISTED_SCALABLE_DIMENSIONS);
        assert_eq!(
            reported, expected,
            "case {case}: expected {expected:?}, got {reported:?}"
        );
    }
}
