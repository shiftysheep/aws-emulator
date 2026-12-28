// SPDX-License-Identifier: CC0-1.0

//! Which FAMILIES the published vended-log catalogue holds, and where in a sender's page each of
//! them stands — as against `configuration_template_catalogue_content.rs`, which is about what one
//! template says, and `configuration_templates.rs`, which is about the filters and the paging.
//!
//! The rules under test:
//!
//! * the delimiters a caller MAY choose between (`allowedFieldDelimiters`) bound the delivery
//!   configuration the sending service accepts, so EVERY template publishes them — whatever
//!   receives the delivery, and whatever renderings its record is on offer in — while the
//!   delimiter a delivery that names none is GIVEN
//!   (`defaultDeliveryConfigValues.fieldDelimiter`) belongs to a delivery that writes a record of
//!   fields, so it is published where the destination receives one;
//! * a sender publishes one row per KIND OF RESOURCE it vends logs from, each row holding the log
//!   types that kind of resource sends and each log type the destination types that sender
//!   delivers it to — so every kind of resource a service vends from is discoverable, the ones
//!   whose only vended output is traces included;
//! * a log type whose delivered objects its sender catalogues binds them to the datasource it
//!   publishes for them (`s3TablesIntegration`): one datasource per sending resource kind, with
//!   the kind of log as its `datasourceType`;
//! * a sender's templates are reported in the order IT publishes them, so a client reading a page
//!   by index finds the template that stands at that position — including a sender that publishes
//!   one log type of every kind of resource that sends one before the next of each.
//!
//! The catalogue's contents are published by each sending service (recorded AWS behaviour: the
//! model enumerates no template's contents), so each case names the sender it came from. Every
//! case drives the service over the wire, so a page that is not assembled from the catalogue
//! cannot pass.

use serde_json::{json, Value};

use crate::harness::Logs;

/// The operation under test.
const DESCRIBE: &str = "DescribeConfigurationTemplates";

/// The largest page the model allows (`DescribeLimit` is `range 1..50`), so a sender's whole slice
/// is read in as few calls as possible.
const MAX_LIMIT: usize = 50;

/// The delimiters a caller may choose between, and the one a delivery that names none is given.
const DELIMITERS: [&str; 3] = ["\t", " ", ","];
const DEFAULT_DELIMITER: &str = "";

/// The destination type that receives the TRACES a sender vends rather than a record of fields,
/// and the three that receive a record, in the order the model's `DeliveryDestinationType` enum
/// declares them (`smithy_query(query="shape",shape="DeliveryDestinationType")`).
const TRACE_DESTINATION_TYPE: &str = "XRAY";
const RECORD_DESTINATION_TYPES: [&str; 3] = ["S3", "CWL", "FH"];

/// The S3 object layout an Elastic Load Balancing delivery defaults to: this sender partitions its
/// delivered objects by the DAY.
const DAILY_SUFFIX_PATH: &str = "{region}/{yyyy}/{MM}/{dd}/";

/// Every template a filter selects, read page by page the way a client reads them.
async fn slice(logs: &Logs, filter: &Value) -> Vec<Value> {
    let mut templates: Vec<Value> = Vec::new();
    let mut token: Option<String> = None;
    loop {
        let mut body = filter.clone();
        body["limit"] = json!(MAX_LIMIT);
        if let Some(token) = &token {
            body["nextToken"] = json!(token);
        }
        let response = logs.ok(DESCRIBE, &body).await;
        templates.extend(
            response
                .get("configurationTemplates")
                .and_then(Value::as_array)
                .unwrap_or_else(|| {
                    panic!("case {body}: the response carries configurationTemplates, got {response}")
                })
                .clone(),
        );
        match response.get("nextToken").and_then(Value::as_str) {
            Some(next) => token = Some(next.to_string()),
            None => break,
        }
    }
    templates
}

/// A string member of a reported template.
fn member(template: &Value, name: &str) -> String {
    template
        .get(name)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("a reported template carries {name}, got {template}"))
        .to_string()
}

/// What identifies one reported template: `service|logType|resourceType|deliveryDestinationType`.
fn key_of(template: &Value) -> String {
    [
        member(template, "service"),
        member(template, "logType"),
        member(template, "resourceType"),
        member(template, "deliveryDestinationType"),
    ]
    .join("|")
}

/// The templates one (service, log type, kind of resource) publishes, in published order.
async fn templates_of(logs: &Logs, service: &str, log_type: &str, resource_type: &str) -> Vec<Value> {
    slice(
        logs,
        &json!({
            "service": service,
            "logTypes": [log_type],
            "resourceTypes": [resource_type],
        }),
    )
    .await
}

/// Every template publishes the delimiters a caller may choose between, and the default delimiter
/// exactly where the destination receives a record of fields.
///
/// The rows span what the rule generalises over: a record of named fields, a record that is one
/// document, a record carrying a nested document, a log type delivered to a LOG GROUP alone, and
/// the log type a sender vends as traces, whose delivery to the trace destination is on offer in
/// no rendering of a record at all.
#[tokio::test]
async fn every_template_publishes_the_delimiters_a_caller_may_choose_between() {
    let logs = Logs::new();

    // (the sender this row's published content is, service, log type, kind of resource)
    let cases: [(&str, &str, &str, &str); 6] = [
        ("Amazon Bedrock", "bedrock", "RUNTIME_LOGS", "agentic-retrieve-stream"),
        ("Amazon EventBridge", "events", "TRACES", "event-busv2"),
        ("Amazon Bedrock AgentCore", "bedrock-agentcore", "TRACES", "runtime"),
        ("Amazon ECS", "ecs", "ACTION_LOGS", "cluster"),
        ("AWS Security Hub", "securityhub", "SECURITY_FINDING_LOGS", "hub"),
        (
            "Elastic Load Balancing",
            "elasticloadbalancing",
            "ALB_HEALTH_CHECK_LOGS",
            "loadbalancer",
        ),
    ];

    let mut traced = 0_usize;
    for (sender, service, log_type, resource_type) in cases {
        let templates = templates_of(&logs, service, log_type, resource_type).await;
        assert!(
            !templates.is_empty(),
            "case {sender} {service}|{log_type}|{resource_type}: the catalogue publishes templates \
             for this log source, got none"
        );
        for template in &templates {
            let case = format!("{sender} {}", key_of(template));
            let delimiters = template.get("allowedFieldDelimiters");
            assert_eq!(
                delimiters,
                Some(&json!(DELIMITERS)),
                "case {case}: expected the delimiters {DELIMITERS:?} on every template, got \
                 {delimiters:?}"
            );
            let receives_records = member(template, "deliveryDestinationType") != TRACE_DESTINATION_TYPE;
            if !receives_records {
                traced = traced.saturating_add(1);
            }
            let default_delimiter = template
                .get("defaultDeliveryConfigValues")
                .and_then(|defaults| defaults.get("fieldDelimiter"));
            assert_eq!(
                default_delimiter,
                receives_records.then(|| json!(DEFAULT_DELIMITER)).as_ref(),
                "case {case}: expected the default delimiter {DEFAULT_DELIMITER:?} exactly where \
                 the destination receives a record, got {default_delimiter:?}"
            );
        }
    }
    assert!(
        traced > 0,
        "a delivery to the trace destination is under test, got none"
    );
}

/// A sender publishes one row per KIND OF RESOURCE it vends logs from, each log type of it at the
/// destination types that sender delivers that log type to.
///
/// The rows span what the rule generalises over: a service that vends one log type from two kinds
/// of resource, one whose kind of resource vends traces ALONE, and one that vends from a single
/// kind of resource.
#[tokio::test]
async fn each_kind_of_resource_a_sender_vends_logs_from_publishes_its_own_row() {
    let logs = Logs::new();

    // (the sender, service, kind of resource, log type, the destination types it is delivered to)
    let cases: [(&str, &str, &str, &str, &[&str]); 6] = [
        (
            "AutoLoop",
            "autoloop",
            "subscription",
            "ERROR_LOGS",
            &RECORD_DESTINATION_TYPES,
        ),
        (
            "AutoLoop",
            "autoloop",
            "dataconnector",
            "ERROR_LOGS",
            &RECORD_DESTINATION_TYPES,
        ),
        (
            "Amazon EventBridge",
            "events",
            "event-busv2",
            "TRACES",
            &[TRACE_DESTINATION_TYPE],
        ),
        (
            "Amazon EventBridge",
            "events",
            "publisher",
            "TRACES",
            &[TRACE_DESTINATION_TYPE],
        ),
        (
            "AWS Elemental",
            "elemental-inference",
            "feed",
            "APPLICATION_LOGS",
            &RECORD_DESTINATION_TYPES,
        ),
        (
            "DevOps Agent",
            "aidevops",
            "agent-space",
            "APPLICATION_LOGS",
            &RECORD_DESTINATION_TYPES,
        ),
    ];

    for (sender, service, resource_type, log_type, destination_types) in cases {
        let case = format!("{sender} {service}|{log_type}|{resource_type}");
        let templates = templates_of(&logs, service, log_type, resource_type).await;
        let reported: Vec<String> = templates
            .iter()
            .map(|template| member(template, "deliveryDestinationType"))
            .collect();
        assert_eq!(
            reported, destination_types,
            "case {case}: expected the destination types {destination_types:?}, got {reported:?}"
        );
        for template in &templates {
            assert_eq!(
                member(template, "allowedActionForAllowVendedLogsDeliveryForResource"),
                format!("{service}:AllowVendedLogDeliveryForResource"),
                "case {case}: the template names the delivery action of its own service, got \
                 {template}"
            );
            assert!(
                template
                    .get("allowedFields")
                    .and_then(Value::as_array)
                    .is_some_and(|fields| !fields.is_empty()),
                "case {case}: the template publishes the record a delivery carries, got {template}"
            );
        }
    }
}

/// Every log type of a load balancer binds its delivered objects to the datasource its sender
/// publishes for them: one datasource named for the sending resource kind, with the kind of log as
/// its datasource type.
#[tokio::test]
async fn every_load_balancer_log_type_binds_its_objects_to_the_datasource_its_sender_publishes() {
    let logs = Logs::new();
    const SERVICE: &str = "elasticloadbalancing";
    const RESOURCE_TYPE: &str = "loadbalancer";

    // (log type, the datasource name and type it binds to, if any)
    let cases: [(&str, Option<(&str, &str)>); 4] = [
        ("ALB_CONNECTION_LOGS", Some(("aws_alb", "connection"))),
        ("ALB_HEALTH_CHECK_LOGS", Some(("aws_alb", "health_check"))),
        ("ALB_ACCESS_LOGS", Some(("aws_alb", "access"))),
        ("NLB_ACCESS_LOGS", None),
    ];

    for (log_type, datasource) in cases {
        let case = format!("{SERVICE}|{log_type}|{RESOURCE_TYPE}");
        let templates = templates_of(&logs, SERVICE, log_type, RESOURCE_TYPE).await;
        assert!(
            !templates.is_empty(),
            "case {case}: the catalogue publishes templates for this log type, got none"
        );
        for template in &templates {
            let reported = template.get("s3TablesIntegration");
            let expected = datasource.map(|(name, kind)| {
                json!({"datasourceName": name, "datasourceType": kind})
            });
            assert_eq!(
                reported,
                expected.as_ref(),
                "case {case}: expected the datasource {expected:?}, got {reported:?}"
            );
            // The object layout travels with the log type: this sender partitions its delivered
            // objects by the DAY, whichever of its log types is delivered.
            if member(template, "deliveryDestinationType") == RECORD_DESTINATION_TYPES[0] {
                let suffix_path = template
                    .get("defaultDeliveryConfigValues")
                    .and_then(|defaults| defaults.get("s3DeliveryConfiguration"))
                    .and_then(|configuration| configuration.get("suffixPath"))
                    .and_then(Value::as_str);
                assert_eq!(
                    suffix_path,
                    Some(DAILY_SUFFIX_PATH),
                    "case {case}: expected the default suffix path {DAILY_SUFFIX_PATH:?}, got \
                     {suffix_path:?}"
                );
            }
        }
    }
}

/// A sender's page stands in the order IT publishes it, so a client reading the page by index
/// finds the template that belongs at that position.
///
/// The rows span what the rule generalises over: a sender that vends one log type from two kinds
/// of resource, one that vends the log types of its own resource and of that resource's
/// CAPABILITIES — publishing every capability's log types before the cluster-wide ones — one that
/// publishes its log types across its kinds of resource with the traces of two of them between,
/// and one whose whole page is a single kind of resource.
#[tokio::test]
async fn a_senders_page_stands_in_the_order_the_sender_publishes_it() {
    let logs = Logs::new();

    // (the sender, service, the first index the expected keys stand at, those keys in order)
    let cases: [(&str, &str, usize, &[&str]); 5] = [
        (
            "AutoLoop",
            "autoloop",
            0,
            &[
                "autoloop|ERROR_LOGS|subscription|S3",
                "autoloop|ERROR_LOGS|subscription|CWL",
                "autoloop|ERROR_LOGS|subscription|FH",
                "autoloop|ERROR_LOGS|dataconnector|S3",
                "autoloop|ERROR_LOGS|dataconnector|CWL",
                "autoloop|ERROR_LOGS|dataconnector|FH",
            ],
        ),
        (
            "Elastic Load Balancing",
            "elasticloadbalancing",
            0,
            &[
                "elasticloadbalancing|ALB_CONNECTION_LOGS|loadbalancer|S3",
                "elasticloadbalancing|ALB_CONNECTION_LOGS|loadbalancer|CWL",
                "elasticloadbalancing|ALB_CONNECTION_LOGS|loadbalancer|FH",
                "elasticloadbalancing|ALB_HEALTH_CHECK_LOGS|loadbalancer|S3",
            ],
        ),
        (
            "Amazon EKS",
            "eks",
            0,
            &[
                "eks|EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS|argocd|S3",
                "eks|EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS|argocd|CWL",
                "eks|EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS|argocd|FH",
                "eks|EKS_CAPABILITY_ARGOCD_APPLICATION_LOGS|argocd|S3",
            ],
        ),
        (
            "Amazon EventBridge",
            "events",
            9,
            &[
                "events|TRACES|event-busv2|XRAY",
                "events|TRACES|publisher|XRAY",
            ],
        ),
        (
            "AWS Elemental",
            "elemental-inference",
            0,
            &[
                "elemental-inference|APPLICATION_LOGS|feed|S3",
                "elemental-inference|APPLICATION_LOGS|feed|CWL",
                "elemental-inference|APPLICATION_LOGS|feed|FH",
            ],
        ),
    ];

    for (sender, service, first, expected) in cases {
        let case = format!("{sender} {service}");
        let keys: Vec<String> = slice(&logs, &json!({"service": service}))
            .await
            .iter()
            .map(key_of)
            .collect();
        let last = first.saturating_add(expected.len());
        assert!(
            keys.len() >= last,
            "case {case}: expected at least {last} templates, got {keys:?}"
        );
        assert_eq!(
            &keys[first..last],
            expected,
            "case {case}: expected the templates {expected:?} at index {first}, got {keys:?}"
        );
    }
}
