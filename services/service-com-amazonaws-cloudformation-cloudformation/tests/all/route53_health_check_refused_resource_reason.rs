// SPDX-License-Identifier: CC0-1.0

//! What an `AWS::Route53::HealthCheck` whose declaration Amazon Route 53 refused reports on
//! its `CREATE_FAILED` event, end to end over the awsQuery wire with both owning services
//! mounted beside CloudFormation.
//!
//! RULE under test: **a resource provider reports a refused call as the exception ITS OWN SDK
//! client raised — the owning service's own sentence followed by that client's diagnostic of
//! the call — so what a client reads off `ResourceStatusReason` is the sentence Route 53
//! words, not one restated for another stage of the deployment. A value an element of that
//! service's request BODY carries that the schema type the element is declared with does not
//! admit is refused while the body is PARSED, so the sentence quoted is that parse failure:
//! `Invalid XML ; … cvc-pattern-valid: Value '<value>' is not facet-valid with respect to
//! pattern '<the type's pattern>' for type '<the schema type>'.`**
//!
//! Why it matters: a deploy pipeline that reads a rolled-back deployment's reason to find the
//! property to correct branches on that sentence. A reason worded for a different stage —
//! CloudFormation's own property validation, or the provider's model validation — names a
//! different place to look, and a matcher written against real Route 53 fails even though the
//! status, the class and the rollback all line up.
//!
//! The rows differ along what the rule generalises over: WHICH member of the configuration
//! carries the off-set value (the status an alarm-reading check reports on insufficient data,
//! and the kind of check itself, whose sets and schema types differ) and HOW the value misses
//! the set. The POSITIVE CONTROL deploys the same template with a value the set DOES publish
//! and reads the health check back through Route 53's own wire, so the refusal is attributable
//! to the value alone.

use serde_json::json;
use smithy_server_runtime::MultiServiceRouter;

use service_com_amazonaws_cloudformation_cloudformation::state::status;

use crate::alarm_dimensioned_on_a_stack_resource::get_health_check;
use crate::harness::{failed_resource_reason, quoted_and_class, REGION};
use crate::stack_lifecycle::{create_stack, output_value, router, settled_stack, xml_text};

/// The logical ids every row declares, and the output the stack publishes the check's own
/// identifier at ("Ref returns the health check ID").
const ALARM_ID: &str = "Alarm";
const CHECK_ID: &str = "Probe";
const CHECK_ID_OUTPUT: &str = "HealthCheckId";

/// The status a resource its provider could not create records.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The class a refused REQUEST is reported under (a value of the model's own
/// `HandlerErrorCode`, `smithy_query(query="shape",shape="HandlerErrorCode")`).
const INVALID_REQUEST: &str = "InvalidRequest";

/// The head of the parse failure Route 53 states a schema violation in.
const PARSE_FAILURE_OPENS: &str = "Invalid XML ; javax.xml.stream.XMLStreamException: \
                                   org.xml.sax.SAXParseException; lineNumber: 1; columnNumber: ";

/// The pattern the schema type `InsufficientDataHealthStatus` states its value set as: the
/// values the model declares for the shape
/// (`smithy_query(query="shape",shape="InsufficientDataHealthStatus",
/// model_path="services/service-com-amazonaws-route53-awsdnsv20130401/smithy-model/\
/// com-amazonaws-route53-awsdnsv20130401.json")`), each spelled letter by letter as the class
/// of that letter's two cases.
const STATUS_PATTERN: &str = "[Hh][Ee][Aa][Ll][Tt][Hh][Yy]|[Uu][Nn][Hh][Ee][Aa][Ll][Tt][Hh][Yy]|\
                              [Ll][Aa][Ss][Tt][Kk][Nn][Oo][Ww][Nn][Ss][Tt][Aa][Tt][Uu][Ss]";

/// The same construction for `HealthCheckType` (`smithy_query(query="shape",
/// shape="HealthCheckType")` of that model).
const TYPE_PATTERN: &str = "[Hh][Tt][Tt][Pp]|[Hh][Tt][Tt][Pp][Ss]|\
                            [Hh][Tt][Tt][Pp]_[Ss][Tt][Rr]_[Mm][Aa][Tt][Cc][Hh]|\
                            [Hh][Tt][Tt][Pp][Ss]_[Ss][Tt][Rr]_[Mm][Aa][Tt][Cc][Hh]|\
                            [Tt][Cc][Pp]|[Cc][Aa][Ll][Cc][Uu][Ll][Aa][Tt][Ee][Dd]|\
                            [Cc][Ll][Oo][Uu][Dd][Ww][Aa][Tt][Cc][Hh]_[Mm][Ee][Tt][Rr][Ii][Cc]|\
                            [Rr][Ee][Cc][Oo][Vv][Ee][Rr][Yy]_[Cc][Oo][Nn][Tt][Rr][Oo][Ll]";

/// One row: the configuration the health check declares, and the facet clause Route 53's own
/// parse failure must carry for it.
struct Row {
    case: &'static str,
    stack: &'static str,
    /// The `Type` of the declared check.
    kind: &'static str,
    /// The `InsufficientDataHealthStatus` the configuration declares, where it declares one.
    status: Option<&'static str>,
    /// The clause the parse failure states after the position.
    violation: String,
}

/// The clause a broken pattern facet states.
fn pattern_facet(value: &str, pattern: &str, schema_type: &str) -> String {
    format!(
        "cvc-pattern-valid: Value '{value}' is not facet-valid with respect to pattern \
         '{pattern}' for type '{schema_type}'."
    )
}

/// The template one row deploys: an alarm the check reads, and the check itself, whose
/// configuration names that alarm through the stack's own reference to it.
fn template(kind: &str, status: Option<&str>) -> String {
    let mut config = json!({
        "Type": kind,
        "AlarmIdentifier": {"Name": {"Ref": ALARM_ID}, "Region": {"Ref": "AWS::Region"}},
    });
    if let Some(status) = status {
        config["InsufficientDataHealthStatus"] = json!(status);
    }
    json!({
        "Resources": {
            ALARM_ID: {"Type": "AWS::CloudWatch::Alarm", "Properties": {
                "Namespace": "sim2real/healthcheck",
                "MetricName": "Probe",
                "Statistic": "Average",
                "Period": 60,
                "EvaluationPeriods": 1,
                "Threshold": 1,
                "ComparisonOperator": "GreaterThanThreshold",
            }},
            CHECK_ID: {"Type": "AWS::Route53::HealthCheck", "Properties": {
                "HealthCheckConfig": config,
            }},
        },
        "Outputs": {CHECK_ID_OUTPUT: {"Value": {"Ref": CHECK_ID}}},
    })
    .to_string()
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a status of no published spelling at all",
            stack: "r53-check-reason-bogus",
            kind: "CLOUDWATCH_METRIC",
            status: Some("Bogus"),
            violation: pattern_facet(
                "Bogus",
                STATUS_PATTERN,
                "InsufficientDataHealthStatus",
            ),
        },
        Row {
            case: "a status naming a state the service does not report",
            stack: "r53-check-reason-degraded",
            kind: "CLOUDWATCH_METRIC",
            status: Some("Degraded"),
            violation: pattern_facet(
                "Degraded",
                STATUS_PATTERN,
                "InsufficientDataHealthStatus",
            ),
        },
        Row {
            case: "the kind of check itself, outside its own published set",
            stack: "r53-check-reason-kind",
            kind: "CLOUDWATCH_PROBE",
            status: None,
            violation: pattern_facet("CLOUDWATCH_PROBE", TYPE_PATTERN, "HealthCheckType"),
        },
    ]
}

/// The whole reason a failed resource of one row records, waited for and split apart.
async fn refused_reason(router: &MultiServiceRouter, case: &str, stack: &str) -> (String, String) {
    let reason = failed_resource_reason(case, router, REGION, stack, CHECK_ID, CREATE_FAILED).await;
    let (quoted, class) = quoted_and_class(case, &reason);
    (quoted, class)
}

#[tokio::test]
async fn a_health_check_route_53_refused_reports_that_services_own_parse_failure() {
    for row in rows() {
        let case = row.case;
        let router = router();
        let (code, created) =
            create_stack(&router, row.stack, &template(row.kind, row.status), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must be accepted — the refusal is the resource's — got \
             {code} {created}"
        );

        let described = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::ROLLBACK_COMPLETE),
            "case {case:?}: expected the refused create to roll back, got {described}"
        );

        let (quoted, class) = refused_reason(&router, case, row.stack).await;
        assert!(
            quoted.starts_with(PARSE_FAILURE_OPENS),
            "case {case:?}: expected the reason to quote Route 53's own parse failure, got \
             {quoted:?}"
        );
        assert!(
            quoted.contains(&row.violation),
            "case {case:?}: expected the quoted sentence to state {:?}, got {quoted:?}",
            row.violation
        );
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the refused request to be classified {INVALID_REQUEST}, got \
             {class:?}"
        );
    }
}

#[tokio::test]
async fn a_published_status_deploys_and_reads_back_in_route_53() {
    // The positive control: the same template with a value the set DOES publish is deployed,
    // and the check it created is read back through Route 53's own wire carrying that value —
    // so what the rows above refuse is the value and nothing else about the declaration.
    let case = "a published status";
    let stack = "r53-check-reason-published";
    let router = router();
    let (code, created) = create_stack(
        &router,
        stack,
        &template("CLOUDWATCH_METRIC", Some("Healthy")),
        &[],
    )
    .await;
    assert_eq!(
        code, 200,
        "case {case:?}: CreateStack must answer 200, got {code} {created}"
    );

    let described = settled_stack(&router, case, stack).await;
    assert_eq!(
        xml_text(&described, "StackStatus").as_deref(),
        Some(status::CREATE_COMPLETE),
        "case {case:?}: expected the create to complete, got {described}"
    );

    let id = output_value(&described, CHECK_ID_OUTPUT).unwrap_or_default();
    let (read_status, read) = get_health_check(&router, &id).await;
    assert_eq!(
        read_status, 200,
        "case {case:?}: expected 200 from GetHealthCheck on the id the stack published \
         ({id:?}), got {read_status} with {read}"
    );
    assert_eq!(
        xml_text(&read, "InsufficientDataHealthStatus").as_deref(),
        Some("Healthy"),
        "case {case:?}: expected Route 53 to hold the declared status, got {read}"
    );
}
