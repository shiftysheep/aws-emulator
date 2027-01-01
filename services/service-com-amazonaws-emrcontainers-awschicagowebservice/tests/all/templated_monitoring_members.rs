// SPDX-License-Identifier: CC0-1.0

//! The monitoring configuration a job run gets, on both paths that give it one.
//!
//! Every call here goes through the production path: the service is mounted in the real
//! `MultiServiceRouter` by the harness this crate's core suite owns
//! ([`crate::virtual_cluster_job_run_loop`]) and driven with restJson1 HTTP requests, so
//! routing, deserialization, constraint validation, the handler and serialization all run
//! exactly as they do for an AWS SDK client.
//!
//! The rule under test: a job run's `configurationOverrides` is the one the submission
//! carries, and a submission that names a `jobTemplateId` gets the template's — member for
//! member, with every `${name}` substituted from `jobTemplateParameters` or from the
//! `defaultValue` the template declares, and with nothing invented for a member the
//! template leaves out. `JobTemplateData` stores "the values of StartJobRun API requests
//! used in job runs started using the job template" (smithy_query: shape `JobTemplateData`),
//! so a member the parametric monitoring configuration and the run's own one BOTH declare
//! is a value the run must report, not one the application may drop.
//!
//! The rows span what the rule generalises over: which member carries the value
//! (`managedLogs`, an Amazon S3 destination's `encryptionKeyArn`, both at once), whether it
//! is stored literally or as a parameter reference, where a reference's value comes from
//! (the request or the declared default), every value of the `AllowAWSToRetainLogs` enum,
//! and a member the template leaves unset.

use serde_json::{json, Value};
use service_com_amazonaws_emrcontainers_awschicagowebservice::ops::types::ALLOW_A_W_S_TO_RETAIN_LOGS_VALUES;

use crate::virtual_cluster_job_run_loop::{field, text, Answer, Emr};

/// An `IAMRoleArn` a job run's own member accepts (smithy_query: shape `IAMRoleArn`).
const ROLE: &str = "arn:aws:iam::000000000000:role/EMRJobRole";

/// A `KmsKeyArn`: length 3..2048, pattern
/// `^(arn:(aws[a-zA-Z0-9-]*):kms:.+:(\d{12})?:key\/[(0-9a-zA-Z)-?]+|\$\{[a-zA-Z]\w*\})$`
/// (smithy_query: shape `KmsKeyArn`) — the ARN alternative, which is what a run reports.
const KEY_SUPPLIED: &str =
    "arn:aws:kms:us-west-2:000000000000:key/1111aaaa-22bb-33cc-44dd-555555555555";

/// A second one, so a row that resolves a reference from the template's own default cannot
/// pass by reporting the value another row supplied.
const KEY_DEFAULTED: &str =
    "arn:aws:kms:us-west-2:000000000000:key/9999ffff-88ee-77dd-66cc-555555555555";

/// `POST /jobtemplates` — `CreateJobTemplate`.
async fn create_template(emr: &Emr, name: &str, token: &str, data: Value) -> Answer {
    emr.send(
        "POST",
        "/jobtemplates",
        Some(json!({"name": name, "clientToken": token, "jobTemplateData": data})),
    )
    .await
}

/// The `jobTemplateData` of a template that stores `overrides`, plus whatever parameter
/// declarations the row needs.
fn template_data(overrides: Value, parameters: Option<Value>) -> Value {
    let mut data = json!({
        "executionRoleArn": ROLE,
        "releaseLabel": "emr-6.15.0-latest",
        "jobDriver": {"sparkSubmitJobDriver": {"entryPoint": "s3://bucket/job.py"}},
        "configurationOverrides": overrides,
    });
    if let Some(parameters) = parameters {
        data["parameterConfiguration"] = parameters;
    }
    data
}

/// One `StartJobRun` body naming a template, with or without parameters for it.
fn templated_body(token: &str, template: &str, parameters: Option<Value>) -> Value {
    let mut body = json!({"clientToken": token, "jobTemplateId": template});
    if let Some(parameters) = parameters {
        body["jobTemplateParameters"] = parameters;
    }
    body
}

/// One row: what a template stores, what the submission supplies for it, and the
/// `configurationOverrides` the started run must report.
struct Row {
    label: &'static str,
    stored: Value,
    declared: Option<Value>,
    supplied: Option<Value>,
    expected: Value,
}

fn rows() -> Vec<Row> {
    vec![
        Row {
            label: "managedLogs stored whole, with logs retained",
            stored: json!({"monitoringConfiguration": {
                "managedLogs": {
                    "allowAWSToRetainLogs": "ENABLED",
                    "encryptionKeyArn": KEY_SUPPLIED,
                },
            }}),
            declared: None,
            supplied: None,
            expected: json!({"monitoringConfiguration": {
                "managedLogs": {
                    "allowAWSToRetainLogs": "ENABLED",
                    "encryptionKeyArn": KEY_SUPPLIED,
                },
            }}),
        },
        Row {
            label: "an Amazon S3 destination whose key the request supplies",
            stored: json!({"monitoringConfiguration": {
                "s3MonitoringConfiguration": {
                    "logUri": "s3://logs/${stage}",
                    "encryptionKeyArn": "${logkey}",
                },
            }}),
            declared: Some(json!({
                "stage": {"type": "STRING"},
                "logkey": {"type": "STRING"},
            })),
            supplied: Some(json!({"stage": "prod", "logkey": KEY_SUPPLIED})),
            expected: json!({"monitoringConfiguration": {
                "s3MonitoringConfiguration": {
                    "logUri": "s3://logs/prod",
                    "encryptionKeyArn": KEY_SUPPLIED,
                },
            }}),
        },
        Row {
            label: "every monitoring member at once, keyed from the template's own default",
            stored: json!({"monitoringConfiguration": {
                "persistentAppUI": "ENABLED",
                "cloudWatchMonitoringConfiguration": {"logGroupName": "/emr/audit"},
                "s3MonitoringConfiguration": {
                    "logUri": "s3://logs/audit",
                    "encryptionKeyArn": "${logkey}",
                },
                "managedLogs": {
                    "allowAWSToRetainLogs": "DISABLED",
                    "encryptionKeyArn": "${logkey}",
                },
            }}),
            declared: Some(json!({
                "logkey": {"type": "STRING", "defaultValue": KEY_DEFAULTED},
            })),
            supplied: None,
            expected: json!({"monitoringConfiguration": {
                "persistentAppUI": "ENABLED",
                "cloudWatchMonitoringConfiguration": {"logGroupName": "/emr/audit"},
                "s3MonitoringConfiguration": {
                    "logUri": "s3://logs/audit",
                    "encryptionKeyArn": KEY_DEFAULTED,
                },
                "managedLogs": {
                    "allowAWSToRetainLogs": "DISABLED",
                    "encryptionKeyArn": KEY_DEFAULTED,
                },
            }}),
        },
        Row {
            label: "managedLogs that settles only whether logs may be retained",
            stored: json!({"monitoringConfiguration": {
                "managedLogs": {"allowAWSToRetainLogs": "DISABLED"},
            }}),
            declared: None,
            supplied: None,
            expected: json!({"monitoringConfiguration": {
                "managedLogs": {"allowAWSToRetainLogs": "DISABLED"},
            }}),
        },
        Row {
            label: "a destination with no key and no managed logs at all",
            stored: json!({"monitoringConfiguration": {
                "s3MonitoringConfiguration": {"logUri": "s3://logs/plain"},
            }}),
            declared: None,
            supplied: None,
            expected: json!({"monitoringConfiguration": {
                "s3MonitoringConfiguration": {"logUri": "s3://logs/plain"},
            }}),
        },
    ]
}

/// The rule for a submission that names a template: the run reports the monitoring
/// configuration the template stores, substituted, and nothing else.
#[tokio::test]
async fn a_templated_run_reports_the_monitoring_configuration_the_template_stores() {
    let emr = Emr::new();
    let cluster = emr
        .cluster("monitoring-template", "tok-monitoring-template")
        .await;

    // Every value of the enum the retention member targets is exercised by some row:
    // source, the generated `ALLOW_A_W_S_TO_RETAIN_LOGS_VALUES` catalog in
    // `ops::types::shared_types`, rendered from `AllowAWSToRetainLogs`.
    let stored = rows()
        .into_iter()
        .map(|row| row.stored.to_string())
        .collect::<Vec<String>>()
        .join(" ");
    for value in ALLOW_A_W_S_TO_RETAIN_LOGS_VALUES {
        assert!(
            stored.contains(value),
            "no row stores allowAWSToRetainLogs {value:?}, so the table does not span the enum"
        );
    }

    for (index, row) in rows().into_iter().enumerate() {
        let case = row.label;
        let created = create_template(
            &emr,
            &format!("monitoring-{index}"),
            &format!("tok-monitoring-{index}"),
            template_data(row.stored, row.declared),
        )
        .await;
        let template = text(created.ok(case), "/id", case);

        let started = emr
            .start_job(
                &cluster,
                templated_body(&format!("run-monitoring-{index}"), &template, row.supplied),
            )
            .await;
        let run = text(started.ok(case), "/id", case);

        let described = emr.describe_job(&cluster, &run).await;
        let job_run = field(described.ok(case), "/jobRun", case);
        let reported = job_run.get("configurationOverrides");
        assert_eq!(
            reported,
            Some(&row.expected),
            "case {case:?}: the run must report the template's configurationOverrides, got \
             {reported:?}"
        );
    }
}

/// The same members on the path that carries them itself: a submission naming no template
/// reports the configuration it submitted, so the wire form of these members round-trips
/// independently of the template machinery.
#[tokio::test]
async fn a_direct_run_reports_the_monitoring_configuration_it_submitted() {
    let emr = Emr::new();
    let cluster = emr
        .cluster("monitoring-direct", "tok-monitoring-direct")
        .await;

    for (index, value) in ALLOW_A_W_S_TO_RETAIN_LOGS_VALUES.iter().enumerate() {
        let case = format!("a direct submission retaining logs {value:?}");
        let overrides = json!({"monitoringConfiguration": {
            "managedLogs": {
                "allowAWSToRetainLogs": value,
                "encryptionKeyArn": KEY_SUPPLIED,
            },
            "s3MonitoringConfiguration": {
                "logUri": "s3://logs/direct",
                "encryptionKeyArn": KEY_DEFAULTED,
            },
        }});
        let started = emr
            .start_job(
                &cluster,
                json!({
                    "clientToken": format!("run-direct-{index}"),
                    "executionRoleArn": ROLE,
                    "releaseLabel": "emr-6.15.0-latest",
                    "jobDriver": {"sparkSubmitJobDriver": {"entryPoint": "s3://bucket/job.py"}},
                    "configurationOverrides": overrides,
                }),
            )
            .await;
        let run = text(started.ok(&case), "/id", &case);

        let described = emr.describe_job(&cluster, &run).await;
        let job_run = field(described.ok(&case), "/jobRun", &case);
        let reported = job_run.get("configurationOverrides");
        assert_eq!(
            reported,
            Some(&overrides),
            "case {case:?}: the run must report the configurationOverrides it was submitted \
             with, got {reported:?}"
        );
    }
}
