// SPDX-License-Identifier: CC0-1.0

//! What a failed `AWS::SSM::*` resource reports on its own event, end to end over the awsQuery
//! wire with AWS Systems Manager answering the refused call on its own awsJson1_1 wire.
//!
//! RULE under test: **the providers of the Systems Manager DOCUMENT and ASSOCIATION types are
//! built on the CloudFormation resource-provider plugin, so a refusal they classify as that
//! plugin's invalid-request failure reaches the failed resource's `ResourceStatusReason` as
//! `Invalid request provided: <the service's own sentence> <the diagnostic that service's SDK
//! appends>`, closing on the `InvalidRequest` class — whichever property of the declaration
//! earned the refusal and whichever call of that service was refused.** The reason carries no
//! wording of CloudFormation's own about which API call was being made: what a client reads is
//! the exception the provider's SDK raised, which names the service, the status it answered,
//! the id of the call and how many attempts the SDK made at it.
//!
//! Why it matters: the resource status reason is the only diagnosis a client gets for a failed
//! resource, and tooling that triages a rolled-back deployment parses it — for the opener that
//! says the REQUEST was refused (a declaration to fix) and for the service, status and request
//! id that attribute the failure to one downstream call. A reason worded any other way carries
//! none of those fields.
//!
//! The rows differ along what the rule generalises over: which TYPE was refused, which property
//! earned the refusal (a reserved document-name prefix, a document body declaring none of the
//! steps its schema requires, a schedule expression of no supported form), which CALL of that
//! service was refused it, and which value of that property — the reserved prefix, the
//! step-less body and the unusable expression each appearing in more than one spelling, so
//! nothing is keyed to one recorded declaration.
//!
//! Nothing here waits out a span: every case waits for the CONDITION — the stack settled, the
//! event recorded — so what it observes never depends on how fast the host runs.

use serde_json::{json, Value};

use service_com_amazonaws_cloudformation_cloudformation::state::status;
use service_com_amazonaws_ssm_amazonssm::state::{
    associations, invalid_document_name_message, missing_document_member_message,
    DOCUMENT_MAIN_STEPS, DOCUMENT_RUNTIME_CONFIG,
};

use crate::harness::{
    assert_sdk_diagnostic_with_attempts, failed_resource_reason, quoted_and_class,
};
use crate::stack_lifecycle::{create_stack, router, settled_stack, xml_text, REGION};

/// The opener the resource-provider plugin's invalid-request exception words, which is part of
/// the message such a provider reports and therefore of what CloudFormation quotes.
const INVALID_REQUEST_PROVIDED: &str = "Invalid request provided: ";

/// The `HandlerErrorCode` class a refusal of the REQUEST falls in — one of the model's own
/// `HandlerErrorCode` values, and the class the opener above belongs to.
const INVALID_REQUEST: &str = "InvalidRequest";

/// The SDK's own name for AWS Systems Manager, as the exception its SDK raises states it, and
/// the status that service answers a request it will not carry out with.
const SSM_SERVICE: &str = "Ssm";
const REFUSED_STATUS: u16 = 400;

/// The status a resource records for a create its provider could not carry out.
const CREATE_FAILED: &str = "CREATE_FAILED";

/// The logical id every row declares its refused resource under.
const LOGICAL_ID: &str = "Subject";

/// A command document body Systems Manager accepts, so a row refused for its NAME is refused for
/// nothing else.
fn command_body() -> Value {
    json!({
        "schemaVersion": "2.2",
        "description": "a body the service accepts",
        "mainSteps": [{
            "name": "runShell",
            "action": "aws:runShellScript",
            "inputs": {"runCommand": ["echo hi"]},
        }],
    })
}

/// A command document Systems Manager publishes, which an association may be applied with — so a
/// row refused for its SCHEDULE is refused for nothing else.
const PUBLISHED_DOCUMENT: &str = "AWS-UpdateSSMAgent";

/// One declaration Systems Manager refuses: the stack to deploy, the resource it declares, and
/// the service's own sentence the quoted message must open with.
struct Row {
    case: &'static str,
    stack: &'static str,
    declaration: fn() -> Value,
    sentence: fn() -> String,
}

/// The reserved document-name prefixes the rows use, in two of the spellings the `Name` doc
/// reserves ("These are reserved by Amazon Web Services for use as document name prefixes: aws
/// amazon amzn AWSEC2 AWSConfigRemediation AWSSupport"), one of them not the `aws` prefix the
/// recorded declaration carried.
const RESERVED_NAME: &str = "aws-refused-document";
const OTHER_RESERVED_NAME: &str = "AWSSupport-refused-document";

/// The schedule expressions the rows use: prose, and a cron body with no `cron(...)` around it —
/// each stating none of the three forms a schedule expression is written in.
const PROSE_SCHEDULE: &str = "every 30 minutes";
const UNWRAPPED_CRON_SCHEDULE: &str = "0 2 ? * * *";

/// A document body declaring NONE of the steps its schema requires: the member a step document
/// states its steps in is mandatory in every generation of that schema, so a body carrying only
/// the schema version and a description is refused whichever generation it declares.
fn body_without_steps(schema_version: &str) -> Value {
    json!({"schemaVersion": schema_version, "description": "no steps here"})
}

/// The schema generations the step-less rows declare, one per spelling of the mandatory member:
/// the 2.x and 0.3 generations state a step document's steps as `mainSteps` and the legacy 1.2
/// generation as `runtimeConfig`.
///
/// Source: the owning service's own catalogue of the generations each document type is written
/// in and of the member each generation requires
/// (`service_com_amazonaws_ssm_amazonssm::state::{supported_schema_versions,
/// required_steps_member}`), read against `CreateDocument$Content`
/// (`smithy_query(operation="CreateDocument", model_path="services/\
/// service-com-amazonaws-ssm-amazonssm/smithy-model/com-amazonaws-ssm-amazonssm.json")`), which
/// is the member the content reaches that service as.
const COMMAND_SCHEMA: &str = "2.2";
const LEGACY_COMMAND_SCHEMA: &str = "1.2";
const AUTOMATION_SCHEMA: &str = "0.3";

const ROWS: &[Row] = &[
    Row {
        case: "a document whose declared Name carries a prefix that service reserves",
        stack: "ssm-refused-reserved-document",
        declaration: || {
            json!({
                "Type": "AWS::SSM::Document",
                "Properties": {"Name": RESERVED_NAME, "Content": command_body()},
            })
        },
        sentence: || invalid_document_name_message(RESERVED_NAME),
    },
    Row {
        case: "a document whose declared Name carries another of the reserved prefixes",
        stack: "ssm-refused-other-reserved-document",
        declaration: || {
            json!({
                "Type": "AWS::SSM::Document",
                "Properties": {"Name": OTHER_RESERVED_NAME, "Content": command_body()},
            })
        },
        sentence: || invalid_document_name_message(OTHER_RESERVED_NAME),
    },
    Row {
        case: "a command document whose declared Content states no mainSteps",
        stack: "ssm-refused-stepless-document",
        declaration: || {
            json!({
                "Type": "AWS::SSM::Document",
                "Properties": {
                    "DocumentType": "Command",
                    "Content": body_without_steps(COMMAND_SCHEMA),
                },
            })
        },
        sentence: || missing_document_member_message(DOCUMENT_MAIN_STEPS),
    },
    Row {
        case: "a command document on the legacy schema whose Content states no runtimeConfig",
        stack: "ssm-refused-stepless-legacy-document",
        declaration: || {
            json!({
                "Type": "AWS::SSM::Document",
                "Properties": {
                    "DocumentType": "Command",
                    "Content": body_without_steps(LEGACY_COMMAND_SCHEMA),
                },
            })
        },
        sentence: || missing_document_member_message(DOCUMENT_RUNTIME_CONFIG),
    },
    Row {
        case: "an Automation runbook whose declared Content states no mainSteps",
        stack: "ssm-refused-stepless-runbook",
        declaration: || {
            json!({
                "Type": "AWS::SSM::Document",
                "Properties": {
                    "DocumentType": "Automation",
                    "Content": body_without_steps(AUTOMATION_SCHEMA),
                },
            })
        },
        sentence: || missing_document_member_message(DOCUMENT_MAIN_STEPS),
    },
    Row {
        case: "an association whose ScheduleExpression is prose",
        stack: "ssm-refused-prose-schedule",
        declaration: || {
            json!({
                "Type": "AWS::SSM::Association",
                "Properties": {
                    "Name": PUBLISHED_DOCUMENT,
                    "ScheduleExpression": PROSE_SCHEDULE,
                },
            })
        },
        sentence: || associations::UNSUPPORTED_SCHEDULE_FORM.to_string(),
    },
    Row {
        case: "an association whose ScheduleExpression is a cron body nothing wraps",
        stack: "ssm-refused-unwrapped-schedule",
        declaration: || {
            json!({
                "Type": "AWS::SSM::Association",
                "Properties": {
                    "Name": PUBLISHED_DOCUMENT,
                    "ScheduleExpression": UNWRAPPED_CRON_SCHEDULE,
                },
            })
        },
        sentence: || associations::UNSUPPORTED_SCHEDULE_FORM.to_string(),
    },
];

/// A template declaring exactly the resource a row states.
fn template(declaration: &Value) -> String {
    json!({
        "AWSTemplateFormatVersion": "2010-09-09",
        "Resources": {LOGICAL_ID: declaration},
    })
    .to_string()
}

#[tokio::test]
async fn a_refused_systems_manager_resource_reports_the_plugins_invalid_request_wording() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let (code, created) =
            create_stack(&router, row.stack, &template(&(row.declaration)()), &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );
        let described = settled_stack(&router, case, row.stack).await;
        assert_eq!(
            xml_text(&described, "StackStatus").as_deref(),
            Some(status::ROLLBACK_COMPLETE),
            "case {case:?}: expected the refused create to roll back, got {described}"
        );

        let reason =
            failed_resource_reason(case, &router, REGION, row.stack, LOGICAL_ID, CREATE_FAILED)
                .await;
        let (quoted, class) = quoted_and_class(case, &reason);
        let service_message = quoted
            .strip_prefix(INVALID_REQUEST_PROVIDED)
            .unwrap_or_else(|| {
                panic!(
                    "case {case:?}: expected the quoted message to open with \
                     {INVALID_REQUEST_PROVIDED:?}, got {quoted:?}"
                )
            });
        let sentence = (row.sentence)();
        assert!(
            service_message.starts_with(&sentence),
            "case {case:?}: expected the service's own sentence {sentence:?} ahead of the \
             diagnostic, got {service_message:?}"
        );
        assert_eq!(
            class, INVALID_REQUEST,
            "case {case:?}: expected the {INVALID_REQUEST} class, got {class:?} in {reason:?}"
        );
        assert_sdk_diagnostic_with_attempts(case, service_message, SSM_SERVICE, REFUSED_STATUS);
    }
}
