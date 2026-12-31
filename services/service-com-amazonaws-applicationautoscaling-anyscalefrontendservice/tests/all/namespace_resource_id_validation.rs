// SPDX-License-Identifier: CC0-1.0

//! A `ResourceId` is judged by the namespace whose resource it names, and refused in that
//! namespace's own words.
//!
//! RULE: `ServiceNamespace`, `ResourceId` and `ScalableDimension` identify ONE resource between
//! them, so an id that is not what the dimension's resource type takes registers nothing: the
//! namespace that reads the unique identifier INSIDE the id refuses a malformed one by naming the
//! resource, the dimension it was judged for and the reason it failed, and every other namespace
//! answers that the triple names no supported resource at all. Both are `ValidationException`
//! (HTTP 400), taken before any state is written.
//!
//! Two namespaces make the point, each from its own end of the rule:
//!
//! * `custom-resource` names no AWS resource — "Custom resources are not supported with a
//!   resource type […] The unique identifier is defined by the service provider"
//!   (`smithy_query(query="doc",shape="com.amazonaws.applicationautoscaling#RegisterScalableTargetRequest",member="ResourceId")`)
//!   — so what its id has to be is the ENDPOINT of the scalable target dimension, the address the
//!   capacity document is served at; an id that addresses no endpoint names nothing this service
//!   could scale.
//! * `workspaces` carries its resource type in the id (`workspacespool/{pool id}`) and reads the
//!   pool id inside it, so an id without that resource type carries no pool id at all.
//!
//! The rows span the forms an id takes against those two namespaces — the published endpoint
//! URL, a path without its scheme, a bare dimension path, a scheme nothing is served over, the
//! pool id with and without its resource type — beside a namespace whose id takes a documented
//! resource-type form, which is the other half of the rule.

use serde_json::json;

use super::emulator::{error_code, error_message, Emulator};

/// How this service states a triple whose three members do not describe one resource between
/// them: fixed text, naming no member, because it is the COMBINATION that is unsupported.
const UNSUPPORTED_TRIPLE: &str = "Unsupported service namespace, resource type or scalable dimension";

/// The reason the `workspaces` namespace's own validation gives for an id carrying no pool id.
const INVALID_POOL_ID: &str = "Invalid WorkSpaces pool ID";

/// One registration, and what it answers.
struct Row {
    case: &'static str,
    namespace: &'static str,
    resource_id: &'static str,
    dimension: &'static str,
    /// The reason a per-resource validation gives, which the refusal names the resource and the
    /// dimension beside; `None` for an id refused as an unsupported triple, or served.
    reason: Option<&'static str>,
    /// Whether the registration is served.
    registered: bool,
}

/// The catalog.
const ROWS: &[Row] = &[
    Row {
        case: "a custom resource named by the endpoint of its scalable target dimension",
        namespace: "custom-resource",
        resource_id: "https://example.execute-api.us-east-1.amazonaws.com/prod/scalableTargetDimensions/1",
        dimension: "custom-resource:ResourceType:Property",
        reason: None,
        registered: true,
    },
    Row {
        case: "a custom resource named by the dimension path alone",
        namespace: "custom-resource",
        resource_id: "scalableTargetDimensions/1",
        dimension: "custom-resource:ResourceType:Property",
        reason: None,
        registered: false,
    },
    Row {
        case: "a custom resource named by a host and path with no scheme",
        namespace: "custom-resource",
        resource_id: "example.execute-api.us-east-1.amazonaws.com/prod/scalableTargetDimensions/1",
        dimension: "custom-resource:ResourceType:Property",
        reason: None,
        registered: false,
    },
    Row {
        case: "a custom resource addressed over a scheme nothing is served over",
        namespace: "custom-resource",
        resource_id: "ftp://example.com/scalableTargetDimensions/1",
        dimension: "custom-resource:ResourceType:Property",
        reason: None,
        registered: false,
    },
    Row {
        case: "a custom resource endpoint served over plain http on a port",
        namespace: "custom-resource",
        resource_id: "http://127.0.0.1:34991/prod/scalableTargetDimensions/7",
        dimension: "custom-resource:ResourceType:Property",
        reason: None,
        registered: true,
    },
    Row {
        case: "a WorkSpaces pool named with its resource type",
        namespace: "workspaces",
        resource_id: "workspacespool/wspool-9f8e7d",
        dimension: "workspaces:workspacespool:DesiredUserSessions",
        reason: None,
        registered: true,
    },
    Row {
        case: "a WorkSpaces pool id sent without its resource type",
        namespace: "workspaces",
        resource_id: "wspool-9f8e7d",
        dimension: "workspaces:workspacespool:DesiredUserSessions",
        reason: Some(INVALID_POOL_ID),
        registered: false,
    },
    Row {
        case: "a WorkSpaces pool under another resource type's prefix",
        namespace: "workspaces",
        resource_id: "workspace/wspool-9f8e7d",
        dimension: "workspaces:workspacespool:DesiredUserSessions",
        reason: Some(INVALID_POOL_ID),
        registered: false,
    },
    Row {
        case: "a WorkSpaces pool id carrying a path of its own",
        namespace: "workspaces",
        resource_id: "workspacespool/wspool-9f8e7d/sessions",
        dimension: "workspaces:workspacespool:DesiredUserSessions",
        reason: Some(INVALID_POOL_ID),
        registered: false,
    },
    Row {
        case: "an ECS service, whose id takes its own documented resource-type form",
        namespace: "ecs",
        resource_id: "service/prod-cluster/web-app",
        dimension: "ecs:service:DesiredCount",
        reason: None,
        registered: true,
    },
    Row {
        case: "an ECS service named without its cluster",
        namespace: "ecs",
        resource_id: "service/web-app",
        dimension: "ecs:service:DesiredCount",
        reason: None,
        registered: false,
    },
];

#[tokio::test]
async fn a_resource_id_is_judged_by_the_namespace_whose_resource_it_names() {
    for row in ROWS {
        let case = row.case;
        let emulator = Emulator::empty();
        // The ECS rows name a service that has to exist for the registration to resolve it; the
        // other namespaces resolve against no store this emulator holds.
        if row.namespace == "ecs" && row.registered {
            emulator
                .given_ecs_service("prod-cluster", "web-app", 1)
                .await;
        }

        let target = json!({
            "ServiceNamespace": row.namespace,
            "ResourceId": row.resource_id,
            "ScalableDimension": row.dimension,
        });
        let mut registration = target.clone();
        registration["MinCapacity"] = json!(1);
        registration["MaxCapacity"] = json!(4);
        let (status, body) = emulator.call("RegisterScalableTarget", registration).await;

        if row.registered {
            assert_eq!(
                status, 200,
                "case {case:?}: expected HTTP 200, got {status} {body:?}"
            );
            let (status, listed) = emulator
                .call("DescribeScalableTargets", json!({"ServiceNamespace": row.namespace}))
                .await;
            assert_eq!(
                status, 200,
                "case {case:?}: expected DescribeScalableTargets to answer 200, got {listed:?}"
            );
            let reported = listed["ScalableTargets"]
                .as_array()
                .cloned()
                .unwrap_or_default();
            assert_eq!(
                reported.len(),
                1,
                "case {case:?}: expected the registered target to be listed, got {listed:?}"
            );
            assert_eq!(
                (
                    reported[0]["ResourceId"].clone(),
                    reported[0]["MinCapacity"].clone(),
                    reported[0]["MaxCapacity"].clone(),
                ),
                (json!(row.resource_id), json!(1), json!(4)),
                "case {case:?}: expected the target to list with its bounds, got {listed:?}"
            );
            continue;
        }

        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} {body:?}"
        );
        assert_eq!(
            error_code(&body),
            "ValidationException",
            "case {case:?}: expected the request to be refused as invalid input, got {body:?}"
        );
        let expected = match row.reason {
            Some(reason) => format!(
                "Validation failed for resource: {}, scalable dimension: {}. Reason: {reason}",
                row.resource_id, row.dimension
            ),
            None => UNSUPPORTED_TRIPLE.to_string(),
        };
        let message = error_message(&body);
        assert_eq!(
            message, expected,
            "case {case:?}: expected {expected:?}, got {message:?}"
        );

        // Nothing is registered under an id the namespace refused.
        let (status, listed) = emulator
            .call("DescribeScalableTargets", json!({"ServiceNamespace": row.namespace}))
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected DescribeScalableTargets to answer 200, got {listed:?}"
        );
        assert_eq!(
            listed["ScalableTargets"].as_array().map(Vec::len),
            Some(0),
            "case {case:?}: expected nothing registered, got {listed:?}"
        );
    }
}
