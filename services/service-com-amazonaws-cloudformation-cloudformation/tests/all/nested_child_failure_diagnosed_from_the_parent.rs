// SPDX-License-Identifier: CC0-1.0

//! Diagnosing a nested stack's failure the way a client does — `DescribeStackEvents` on the
//! parent, then on the child stack the failed resource names — end to end over the awsQuery
//! wire, with the services that own the children's resources mounted beside CloudFormation.
//!
//! RULE: a nested stack whose own deployment did not go through is never reported created. The
//! parent records the `AWS::CloudFormation::Stack` resource as `CREATE_FAILED` — and records no
//! `CREATE_COMPLETE` for it at all — carrying the child's own stack id as the event's
//! `PhysicalResourceId` and the embedded-stack sentence naming the child's failed logical ids as
//! its `ResourceStatusReason`; and the child stack, addressed by that very id, keeps the event of
//! the resource that failed, whose reason is the exception that resource's own provider raised —
//! the owning service's own sentence with its SDK's diagnostic of the refused call.
//!
//! Why it matters: this is the whole CloudFormation debugging path for a failed nested
//! deployment. A client reads the parent's `CREATE_FAILED`, follows its `PhysicalResourceId`
//! into the child and reads the handler's message there; a parent that reports the child
//! created while rolling itself back hands deploy tooling (CDK, `cfn deploy` wrappers, CI
//! gates) a rollback with no attributable cause, and a child whose events can no longer be
//! reached leaves the owning service's refusal unreadable.
//!
//! The rows differ along what the rule generalises over: WHICH resource of the child is refused
//! and by which call of its owning service, how many resources the child declares beside the
//! refused one, which of the two ways that type's own provider words the refusal (the SDK
//! exception alone, and the resource-provider plugin's wording around it), and whether the
//! parent declares a second nested stack that comes up — which must be recorded complete beside
//! the failed one rather than masking it.
//!
//! The parent event and the child's own reason are asserted TOGETHER here, which is what the
//! debugging path is: `nested_create_failure_reason_on_the_parent.rs` pins the parent's sentence
//! on its own, and `logs_resource_failure_reason.rs` pins a refused resource's reason inside a
//! stack a client created itself.

use serde_json::{json, Value};

use crate::harness::{
    assert_sdk_diagnostic, call, create_stack, failed_resource_reason, member, quoted_and_class,
    router_with_engine, xml_blocks, xml_text, REGION,
};
use crate::nested_stack_failure_reason::settled_status;
use crate::nested_stacks::{staged_url, STACK_RESOURCE_TYPE};
use crate::template_by_reference::{create_staging_bucket, stage};
use service_com_amazonaws_cloudformation_cloudformation::state::{
    failed_action, resource_failure_summary, resource_status, status,
};
use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::{
    invalid_value_message, RETENTION_IN_DAYS_VALUES,
};
use smithy_server_runtime::MultiServiceRouter;

/// The logical id every parent here declares its failing nested stack under, the one it
/// declares a child that comes up under, and the id the child declares the resource its owning
/// service refuses under.
const FAILING_CHILD: &str = "FailingStack";
const WORKING_CHILD: &str = "ObservabilityStack";
const REFUSED: &str = "Rejected";

/// The name Amazon CloudWatch Logs's SDK states for the service in the diagnostic appended to
/// the exception it raises for a refused call, and the status its model declares for
/// `InvalidParameterException`
/// (`smithy_query(query="operation",operation="PutRetentionPolicy,PutMetricFilter")`).
const LOGS_SERVICE: &str = "CloudWatchLogs";
const REFUSED_REQUEST_STATUS: u16 = 400;

/// A retention outside the catalogue that service publishes, which it refuses.
///
/// Source: the `retentionInDays` catalogue `PutRetentionPolicy` admits
/// (`smithy_query(query="doc",shape="PutRetentionPolicyRequest",member="retentionInDays")`),
/// which 4 is not a member of — the recorded shape of the defect.
const REFUSED_RETENTION: i64 = 4;

/// The transformation a declared metric filter states, which is beside the point of the row
/// that declares one: what that row is about is the refusal of the filter's pattern.
fn transformations() -> Value {
    json!([{
        "MetricName": "Latency",
        "MetricNamespace": "Platform/Logs",
        "MetricValue": "1"
    }])
}

/// One row: a parent whose nested stack cannot come up, what refuses the child's resource, and
/// how the refusal is worded on the child's own event.
struct Row {
    case: &'static str,
    /// The prefix every name of the row is built from, so the rows share one router without
    /// colliding.
    name: &'static str,
    /// The child's own template, whose resource under [`REFUSED`] the owning service refuses.
    child_template: String,
    /// Whether the parent declares a second nested stack that comes up.
    with_a_child_that_comes_up: bool,
    /// A fragment of the owning service's own sentence the child's event must quote.
    sentence: String,
    /// The resource-provider plugin's wording the quoted message opens with, for a type whose
    /// provider re-raises a refused request as that plugin's own exception, and `None` for one
    /// that passes the SDK exception on as it came.
    plugin_wording: Option<&'static str>,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a child whose only resource Amazon CloudWatch Logs refuses the retention of",
            name: "nested-diagnose-retention",
            child_template: json!({
                "Resources": {
                    REFUSED: {
                        "Type": "AWS::Logs::LogGroup",
                        "Properties": {
                            "LogGroupName": "nested-diagnose-retention-group",
                            "RetentionInDays": REFUSED_RETENTION,
                        }
                    }
                }
            })
            .to_string(),
            with_a_child_that_comes_up: true,
            // The catalogue is read off the owning service's own published set rather than
            // typed into the assertion.
            sentence: invalid_value_message("retention", RETENTION_IN_DAYS_VALUES),
            plugin_wording: None,
        },
        Row {
            case: "a child whose second resource that service refuses the filter pattern of",
            name: "nested-diagnose-pattern",
            child_template: json!({
                "Resources": {
                    "Kept": {
                        "Type": "AWS::Logs::LogGroup",
                        "Properties": {"LogGroupName": "nested-diagnose-pattern-group"}
                    },
                    REFUSED: {
                        "Type": "AWS::Logs::MetricFilter",
                        "Properties": {
                            "LogGroupName": {"Ref": "Kept"},
                            "FilterPattern": "{ $.latency = }",
                            "MetricTransformations": transformations()
                        }
                    }
                }
            })
            .to_string(),
            with_a_child_that_comes_up: false,
            sentence: "Invalid metric filter pattern".to_string(),
            plugin_wording: Some("Invalid request provided: AWS::Logs::MetricFilter. "),
        },
    ]
}

/// The staged key the row's failing child template is submitted by, and the key the child that
/// comes up is submitted by.
fn failing_key(row: &Row) -> String {
    format!("{}-failing-child.json", row.name)
}

fn working_key(row: &Row) -> String {
    format!("{}-working-child.json", row.name)
}

/// The template of a child that comes up: one log group, with nothing wrong with it.
fn working_child_template(row: &Row) -> String {
    json!({
        "Resources": {
            "Observability": {
                "Type": "AWS::Logs::LogGroup",
                "Properties": {"LogGroupName": format!("{}-observability-group", row.name)}
            }
        }
    })
    .to_string()
}

/// The parent's template: the nested stack that cannot come up, and — for the row that asks for
/// one — a second nested stack that does.
fn parent_template(row: &Row) -> String {
    let mut resources = serde_json::Map::new();
    resources.insert(
        FAILING_CHILD.to_string(),
        json!({
            "Type": STACK_RESOURCE_TYPE,
            "Properties": {"TemplateURL": staged_url(&failing_key(row))}
        }),
    );
    if row.with_a_child_that_comes_up {
        resources.insert(
            WORKING_CHILD.to_string(),
            json!({
                "Type": STACK_RESOURCE_TYPE,
                "Properties": {"TemplateURL": staged_url(&working_key(row))}
            }),
        );
    }
    json!({ "Resources": Value::Object(resources) }).to_string()
}

/// Every `(ResourceStatus, PhysicalResourceId)` `stack` recorded for `logical_id`.
async fn recorded_statuses(
    case: &str,
    router: &MultiServiceRouter,
    stack: &str,
    logical_id: &str,
) -> Vec<(String, String)> {
    let (code, body) = call(router, "DescribeStackEvents", &[member("StackName", stack)]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: DescribeStackEvents({stack}) must answer 200, got {code} {body}"
    );
    xml_blocks(&body, "member")
        .iter()
        .filter(|event| xml_text(event, "LogicalResourceId").as_deref() == Some(logical_id))
        .map(|event| {
            (
                xml_text(event, "ResourceStatus").unwrap_or_default(),
                xml_text(event, "PhysicalResourceId").unwrap_or_default(),
            )
        })
        .collect()
}

#[tokio::test]
async fn a_failed_nested_child_is_diagnosed_from_the_parents_event_into_the_childs_own() {
    let (router, engine) = router_with_engine();
    create_staging_bucket(&router).await;

    for row in rows() {
        let case = row.case;
        stage(&router, &failing_key(&row), &row.child_template).await;
        if row.with_a_child_that_comes_up {
            stage(&router, &working_key(&row), &working_child_template(&row)).await;
        }

        let (code, body) = create_stack(&router, row.name, &parent_template(&row), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: the parent must be accepted, got {code} {body}"
        );
        let settled = settled_status(case, &router, &engine, row.name).await;
        assert_eq!(
            settled,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the parent to roll back, got {settled:?}"
        );

        // The parent's reason for the nested stack, waited for the way a client's waiter waits
        // for it, and the whole of what the parent recorded for that resource.
        let reason = failed_resource_reason(
            case,
            &router,
            REGION,
            row.name,
            FAILING_CHILD,
            resource_status::CREATE_FAILED,
        )
        .await;
        let recorded = recorded_statuses(case, &router, row.name, FAILING_CHILD).await;
        assert!(
            !recorded
                .iter()
                .any(|(status, _)| status == resource_status::CREATE_COMPLETE),
            "case {case:?}: a nested stack that did not come up must not be recorded created, \
             got {recorded:?}"
        );
        let child_stack = recorded
            .iter()
            .find(|(status, _)| status == resource_status::CREATE_FAILED)
            .map(|(_, physical)| physical.clone())
            .unwrap_or_default();
        assert!(
            child_stack.starts_with(&format!("arn:aws:cloudformation:{REGION}:"))
                && child_stack.contains(&format!("{}-{FAILING_CHILD}-", row.name)),
            "case {case:?}: expected the failed event to name the child stack, got \
             {child_stack:?}"
        );
        assert_eq!(
            reason,
            format!(
                "Embedded stack {child_stack} was not successfully created: {}",
                resource_failure_summary(failed_action::CREATE, [REFUSED])
            ),
            "case {case:?}: expected the embedded-stack sentence naming the child's own failed \
             resource, got {reason:?}"
        );

        // ...and the child stack, addressed by the id that event carries, carries the refusal
        // its own provider raised.
        let child_reason = failed_resource_reason(
            case,
            &router,
            REGION,
            &child_stack,
            REFUSED,
            resource_status::CREATE_FAILED,
        )
        .await;
        let (quoted, class) = quoted_and_class(case, &child_reason);
        assert!(
            !class.is_empty(),
            "case {case:?}: expected the class the refusal falls in, got {child_reason:?}"
        );
        let exception = match row.plugin_wording {
            Some(opener) => quoted.strip_prefix(opener).unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the provider's own wording to open with {opener:?}, \
                     got {quoted:?}"
                )
            }),
            None => {
                assert!(
                    !quoted.contains("Invalid request provided"),
                    "case {case:?}: expected the SDK exception alone, with none of the plugin's \
                     wording around it, got {quoted:?}"
                );
                quoted.as_str()
            }
        };
        assert!(
            exception.contains(&row.sentence),
            "case {case:?}: expected the owning service's own sentence carrying {:?}, got \
             {exception:?}",
            row.sentence
        );
        assert_sdk_diagnostic(case, exception, LOGS_SERVICE, REFUSED_REQUEST_STATUS);

        // A sibling nested stack that came up is recorded complete beside the failed one: the
        // failure is attributed to the child it belongs to and to no other.
        if row.with_a_child_that_comes_up {
            let sibling = recorded_statuses(case, &router, row.name, WORKING_CHILD).await;
            assert!(
                sibling
                    .iter()
                    .any(|(status, _)| status == resource_status::CREATE_COMPLETE),
                "case {case:?}: expected the child that came up to be recorded created, got \
                 {sibling:?}"
            );
        }
    }
}
