// SPDX-License-Identifier: CC0-1.0

//! Which SENDERS the vended-log configuration-template catalogue publishes, and which of their log
//! types reach which kinds of destination.
//!
//! The rule under test: a service that vends logs is answered with the templates it publishes — one
//! per (log type, kind of resource, delivery destination type) it supports — so a sender whose log
//! types the model's own `PutDeliverySource$logType` catalogue names is never answered with an
//! EMPTY list, and each of its named log types is published for exactly the kinds of destination
//! that sender delivers it to. A caller that filters on a service must be able to read off the
//! record fields, renderings and destinations a delivery of its logs may be created with; a sender
//! the catalogue omits, or a log type published for a destination its sender does not write to,
//! makes the delivery a caller builds from the catalogue unbuildable or wrong.
//!
//! The table is the per-service catalogue the model's `logType` member documents
//! (`smithy_query(query="doc",shape="PutDeliverySourceRequest",member="logType")`), which is where
//! these pairings come from. It spans senders the issue reports cited and senders they did not
//! (Amazon S3, Amazon WorkMail, CloudFront, Amazon Q Business, CloudWatch Logs Insights, Amazon
//! SES), a sender that delivers to a LOG GROUP alone, and a log type delivered both to the
//! destinations that receive records and to the X-Ray destination that receives traces.
//!
//! The content of one published row is asserted by `configuration_template_catalogue_content.rs`,
//! whose reading of a filtered page this suite shares rather than restating.

use serde_json::{json, Value};

use crate::configuration_template_catalogue_content::{key_of, member, slice};
use crate::harness::Logs;

/// The delivery destination types that receive a RECORD a delivery carries, in the order the
/// model's `DeliveryDestinationType` enum declares them, and the one that receives the TRACES a
/// sender vends.
const RECORD_DESTINATION_TYPES: [&str; 3] = ["S3", "CWL", "FH"];
const LOG_GROUP_ONLY: [&str; 1] = ["CWL"];
const RECORDS_AND_TRACES: [&str; 4] = ["S3", "CWL", "FH", "XRAY"];

/// One log type a sender vends, and the kinds of destination the catalogue publishes it for.
type Published = (&'static str, &'static [&'static str]);

/// The log types each sending service vends, as the `logType` member of `PutDeliverySourceRequest`
/// documents them per service
/// (`smithy_query(query="doc",shape="PutDeliverySourceRequest",member="logType")`): "For Config,
/// the valid value is AWS_CONFIG_CONFIGURATION_ITEM_LOGS", "For Amazon GameLift Servers, the valid
/// value is QUEUE_PLACEMENT_LOGS", "For Application Load Balancer, the valid values are
/// ALB_ACCESS_LOGS, ALB_CONNECTION_LOGS, and ALB_HEALTH_CHECK_LOGS", "For Claude Managed Agents for
/// Amazon Bedrock, the valid value is TRACES", and so on for every row.
///
/// Each service is named by its ARN namespace, the spelling a published template reports. The
/// destinations beside each log type are the ones the SENDER delivers it to, taken across the kinds
/// of resource it vends that log type from — so a log type one kind of resource vends as traces to
/// the X-Ray destination and another vends as records is published for both.
const MODEL_NAMED_SENDERS: &[(&str, &[Published])] = &[
    ("aidevops", &[("APPLICATION_LOGS", &RECORD_DESTINATION_TYPES)]),
    (
        "config",
        &[("AWS_CONFIG_CONFIGURATION_ITEM_LOGS", &LOG_GROUP_ONLY)],
    ),
    (
        "gamelift",
        &[("QUEUE_PLACEMENT_LOGS", &RECORD_DESTINATION_TYPES)],
    ),
    ("cloudfront", &[("ACCESS_LOGS", &RECORD_DESTINATION_TYPES)]),
    ("logs", &[("INSIGHTS_QUERY_LOGS", &RECORD_DESTINATION_TYPES)]),
    ("ec2", &[("EVENT_LOGS", &RECORD_DESTINATION_TYPES)]),
    ("ecs", &[("ACTION_LOGS", &RECORD_DESTINATION_TYPES)]),
    (
        "s3",
        &[("S3_SERVER_ACCESS_LOGS", &RECORD_DESTINATION_TYPES)],
    ),
    (
        "securityhub",
        &[("SECURITY_FINDING_LOGS", &LOG_GROUP_ONLY)],
    ),
    (
        "qbusiness",
        &[
            ("EVENT_LOGS", &RECORD_DESTINATION_TYPES),
            ("SYNC_JOB_LOGS", &RECORD_DESTINATION_TYPES),
        ],
    ),
    (
        "events",
        &[
            ("INFO_LOGS", &RECORD_DESTINATION_TYPES),
            ("ERROR_LOGS", &RECORD_DESTINATION_TYPES),
        ],
    ),
    (
        "elasticloadbalancing",
        &[
            ("ALB_ACCESS_LOGS", &RECORD_DESTINATION_TYPES),
            ("ALB_CONNECTION_LOGS", &RECORD_DESTINATION_TYPES),
            ("ALB_HEALTH_CHECK_LOGS", &RECORD_DESTINATION_TYPES),
            ("NLB_ACCESS_LOGS", &RECORD_DESTINATION_TYPES),
        ],
    ),
    (
        "bedrock",
        &[
            ("APPLICATION_LOGS", &RECORD_DESTINATION_TYPES),
            ("EVENT_LOGS", &RECORD_DESTINATION_TYPES),
            // The knowledge base vends its traces as records; the managed-agent project vends them
            // to the X-Ray destination alone.
            ("TRACES", &RECORDS_AND_TRACES),
        ],
    ),
    (
        "bedrock-agentcore",
        &[
            ("APPLICATION_LOGS", &RECORD_DESTINATION_TYPES),
            ("USAGE_LOGS", &RECORD_DESTINATION_TYPES),
            ("TRACES", &RECORD_DESTINATION_TYPES),
        ],
    ),
    (
        "eks",
        &[
            ("AUTO_MODE_BLOCK_STORAGE_LOGS", &RECORD_DESTINATION_TYPES),
            ("AUTO_MODE_COMPUTE_LOGS", &RECORD_DESTINATION_TYPES),
            ("AUTO_MODE_IPAM_LOGS", &RECORD_DESTINATION_TYPES),
            ("AUTO_MODE_LOAD_BALANCING_LOGS", &RECORD_DESTINATION_TYPES),
            ("EKS_CAPABILITY_ACK_LOGS", &RECORD_DESTINATION_TYPES),
            (
                "EKS_CAPABILITY_ARGOCD_APPLICATION_LOGS",
                &RECORD_DESTINATION_TYPES,
            ),
            (
                "EKS_CAPABILITY_ARGOCD_APPLICATIONSET_LOGS",
                &RECORD_DESTINATION_TYPES,
            ),
            (
                "EKS_CAPABILITY_ARGOCD_COMMITSERVER_LOGS",
                &RECORD_DESTINATION_TYPES,
            ),
            (
                "EKS_CAPABILITY_ARGOCD_REPOSERVER_LOGS",
                &RECORD_DESTINATION_TYPES,
            ),
            (
                "EKS_CAPABILITY_ARGOCD_SERVER_LOGS",
                &RECORD_DESTINATION_TYPES,
            ),
            ("EKS_CAPABILITY_KRO_LOGS", &RECORD_DESTINATION_TYPES),
        ],
    ),
    (
        "workmail",
        &[
            ("ACCESS_CONTROL_LOGS", &RECORD_DESTINATION_TYPES),
            ("AUTHENTICATION_LOGS", &RECORD_DESTINATION_TYPES),
            (
                "WORKMAIL_AVAILABILITY_PROVIDER_LOGS",
                &RECORD_DESTINATION_TYPES,
            ),
            ("WORKMAIL_MAILBOX_ACCESS_LOGS", &RECORD_DESTINATION_TYPES),
            (
                "WORKMAIL_PERSONAL_ACCESS_TOKEN_LOGS",
                &RECORD_DESTINATION_TYPES,
            ),
        ],
    ),
    (
        "ses",
        &[
            ("APPLICATION_LOGS", &RECORD_DESTINATION_TYPES),
            ("TRAFFIC_POLICY_DEBUG_LOGS", &RECORD_DESTINATION_TYPES),
        ],
    ),
    (
        "mediatailor",
        &[
            ("AD_DECISION_SERVER_LOGS", &RECORD_DESTINATION_TYPES),
            ("MANIFEST_SERVICE_LOGS", &RECORD_DESTINATION_TYPES),
            ("TRANSCODE_LOGS", &RECORD_DESTINATION_TYPES),
        ],
    ),
    (
        "elemental-inference",
        &[("APPLICATION_LOGS", &RECORD_DESTINATION_TYPES)],
    ),
    ("codewhisperer", &[("EVENT_LOGS", &RECORD_DESTINATION_TYPES)]),
    (
        "amplify",
        &[
            ("ACCESS_LOGS", &RECORD_DESTINATION_TYPES),
            ("WAF_LOGS", &RECORD_DESTINATION_TYPES),
        ],
    ),
];

/// Every sender whose log types the model's own catalogue names is answered with the templates of
/// each of those log types, at exactly the kinds of destination that sender delivers them to, and
/// each of them carries a record a delivery can be configured from.
#[tokio::test]
async fn each_sender_the_model_names_publishes_the_log_types_it_names() {
    let logs = Logs::new();
    for (service, published) in MODEL_NAMED_SENDERS {
        let slice_of_service = slice(&logs, &json!({"service": service})).await;
        assert!(
            !slice_of_service.is_empty(),
            "case {service}: this service vends logs, so the catalogue publishes templates for it, got none"
        );
        for (log_type, destination_types) in *published {
            let case = format!("{service}|{log_type}");
            let selected = slice(&logs, &json!({"service": service, "logTypes": [log_type]})).await;
            assert!(
                !selected.is_empty(),
                "case {case}: the catalogue publishes this log type of this sender, got only {:?}",
                slice_of_service
                    .iter()
                    .map(key_of)
                    .collect::<Vec<String>>()
            );

            // Exactly the kinds of destination this sender delivers that log type to.
            let mut reported_destinations: Vec<String> = selected
                .iter()
                .map(|template| member(template, "deliveryDestinationType"))
                .collect();
            reported_destinations.sort_unstable();
            reported_destinations.dedup();
            let mut expected_destinations: Vec<String> = destination_types
                .iter()
                .map(|destination_type| (*destination_type).to_string())
                .collect();
            expected_destinations.sort_unstable();
            assert_eq!(
                reported_destinations, expected_destinations,
                "case {case}: expected this log type at the destinations {expected_destinations:?}, got {reported_destinations:?}"
            );

            for template in &selected {
                let reported = key_of(template);
                assert_eq!(
                    (member(template, "service"), member(template, "logType")),
                    ((*service).to_string(), (*log_type).to_string()),
                    "case {case}: a filtered template is this sender's log type, got {reported}"
                );
                let allowed: Vec<String> = template
                    .get("allowedFields")
                    .and_then(Value::as_array)
                    .unwrap_or_else(|| {
                        panic!("case {case}: a template carries allowedFields, got {template}")
                    })
                    .iter()
                    .map(|field| {
                        field
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string()
                    })
                    .collect();
                assert!(
                    !allowed.is_empty(),
                    "case {case}: a delivery of this log type can name fields, got {template}"
                );
                let defaults: Vec<String> = template
                    .get("defaultDeliveryConfigValues")
                    .and_then(|defaults| defaults.get("recordFields"))
                    .and_then(Value::as_array)
                    .unwrap_or_else(|| {
                        panic!("case {case}: a template carries default record fields, got {template}")
                    })
                    .iter()
                    .map(|field| field.as_str().unwrap_or_default().to_string())
                    .collect();
                assert!(
                    !defaults.is_empty() && defaults.iter().all(|field| allowed.contains(field)),
                    "case {reported}: the default record fields are a non-empty subset of the allowed fields, got {defaults:?} out of {allowed:?}"
                );
            }
        }
    }
}
