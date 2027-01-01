// SPDX-License-Identifier: CC0-1.0

//! The SSM document a schedule's script set names, as this service judges it.
//!
//! The rule under test: **`Script$ExecutionHandler` names "the SSM document that
//! includes the pre and/or post scripts to run", so Amazon Data Lifecycle Manager
//! resolves that document from Systems Manager before it stores a policy naming
//! it, and refuses the policy — `InvalidRequestException`, HTTP 400, `Code`
//! `InvalidParameter` — when the document does not exist, is not of the
//! `DocumentType` a snapshot hook is run as (`Command`), or declares no allowed
//! values for the `command` parameter the stages are passed in. A handler naming
//! no document of the caller's at all (`AWS_VSS_BACKUP`, for which "Amazon Data
//! Lifecycle Manager automatically uses the `AWSEC2-CreateVssSnapshot` SSM
//! document") resolves nothing, and a document nothing answered about concludes
//! nothing either.**
//!
//! What this suite covers: which document BODY declares the allowed values the
//! hook is driven through, how each of the three refusals is worded, and the rule
//! END TO END with Systems Manager mounted beside this service on one engine —
//! over rows spanning the class. The rows differ along the body forms a document
//! can carry, the format it is authored in (JSON and YAML), whether the account
//! created the document or Systems Manager publishes it, its `DocumentType`
//! (`smithy_query(query="shape", shape="DocumentType")` of the Systems Manager
//! model), the spellings `ExecutionHandler`'s `@pattern` admits for a document (a
//! name, a dotted name, an ARN), and the schedule named versus the schedule that
//! carries no name.
//!
//! One case is the emulator with no Systems Manager in it: nothing answered about
//! the document, so nothing is concluded about it and the policy is taken as sent.

use std::sync::Arc;

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_dlm_dlm_20180112::state::{
    allowed_values_missing, declares_command_allowed_values, document_does_not_exist,
    document_type_refused,
};
use service_com_amazonaws_dlm_dlm_20180112::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// The region these requests are signed for.
const REGION: &str = "eu-west-2";

/// The one member of `ExecutionHandlerServiceValues`
/// (`smithy_query(query="shape", shape="ExecutionHandlerServiceValues")`), which
/// is also the documented default of `Script$ExecutionHandlerService`.
const AWS_SYSTEMS_MANAGER: &str = "AWS_SYSTEMS_MANAGER";

/// The handler that names no document of the caller's.
const VSS_BACKUP_HANDLER: &str = "AWS_VSS_BACKUP";

/// The message of `refusal`, which every refusal this service answers carries.
fn message(refusal: &service_com_amazonaws_dlm_dlm_20180112::ops::types::InvalidRequestException) -> String {
    refusal.message.clone().unwrap_or_default()
}

/// The `Code` of `refusal`.
fn code(refusal: &service_com_amazonaws_dlm_dlm_20180112::ops::types::InvalidRequestException) -> String {
    refusal.code.clone().unwrap_or_default()
}

/// A document body declaring `parameters.command` with `allowed`, the member the
/// stages are requested through.
fn command_document(allowed: Value) -> String {
    json!({
        "schemaVersion": "2.2",
        "description": "a hook",
        "parameters": {"command": {"type": "String", "allowedValues": allowed}},
        "mainSteps": [],
    })
    .to_string()
}

/// WHICH document bodies declare allowed values for the parameter the hook is
/// driven through, over the forms a body can carry that member in.
///
/// The member path is `parameters.command.allowedValues`, the one the refusal
/// itself names; the rows are its presence, its absence at each level of that
/// path, a value of the wrong JSON type at each level, and content that carries
/// no document tree at all.
#[test]
fn only_a_body_declaring_command_allowed_values_can_drive_the_hook() {
    let cases: Vec<(String, String, bool)> = vec![
        (
            "the three lifecycle phases".to_string(),
            command_document(json!(["pre-script", "post-script", "dry-run"])),
            true,
        ),
        (
            "one allowed value".to_string(),
            command_document(json!(["pre-script"])),
            true,
        ),
        (
            "allowed values that are not the phases".to_string(),
            command_document(json!(["anything"])),
            true,
        ),
        (
            "an empty list of allowed values".to_string(),
            command_document(json!([])),
            false,
        ),
        (
            "allowed values stated as a string".to_string(),
            command_document(json!("pre-script")),
            false,
        ),
        (
            "a command parameter declaring none".to_string(),
            json!({
                "schemaVersion": "2.2",
                "parameters": {"command": {"type": "String"}},
                "mainSteps": [],
            })
            .to_string(),
            false,
        ),
        (
            "parameters carrying no command parameter".to_string(),
            json!({
                "schemaVersion": "2.2",
                "parameters": {"commands": {"allowedValues": ["pre-script"]}},
                "mainSteps": [],
            })
            .to_string(),
            false,
        ),
        (
            "a command parameter spelled in another case".to_string(),
            json!({
                "schemaVersion": "2.2",
                "parameters": {"Command": {"allowedValues": ["pre-script"]}},
            })
            .to_string(),
            false,
        ),
        (
            "a body carrying no parameters at all".to_string(),
            json!({"schemaVersion": "2.2", "mainSteps": []}).to_string(),
            false,
        ),
        (
            "parameters stated as a list".to_string(),
            json!({"schemaVersion": "2.2", "parameters": ["command"]}).to_string(),
            false,
        ),
        (
            "the allowed values nested one level deeper".to_string(),
            json!({"parameters": {"command": {"schema": {"allowedValues": ["pre-script"]}}}})
                .to_string(),
            false,
        ),
        (
            "content that is no document tree".to_string(),
            "not a document".to_string(),
            false,
        ),
        ("empty content".to_string(), String::new(), false),
    ];

    for (case, content, expected) in cases {
        let declared = declares_command_allowed_values(&content);
        assert_eq!(
            declared, expected,
            "case {case:?}: expected declares_command_allowed_values to be {expected}, got \
             {declared} for {content:?}"
        );
    }
}

/// Each of the three refusals names the handler, the service it runs through, the
/// member carrying the script set and the schedule, and closes with the sentence
/// that rules the document out — over the spellings a handler can carry and the
/// ways a schedule is named.
#[test]
fn each_refusal_names_the_handler_the_service_and_the_schedule() {
    // The spellings `ExecutionHandler`'s `@pattern` admits for a document:
    // `^([a-zA-Z0-9_\-.]{3,128}|[a-zA-Z0-9_\-.:/]{3,200}|[A-Z0-9_]+)$`
    // (`smithy_query(query="shape", shape="ExecutionHandler")`).
    let handlers = [
        "my-hook",
        "AWSEC2-CreateVssSnapshot",
        "dotted.hook.name",
        "arn:aws:ssm:eu-west-2:000000000000:document/my-hook",
    ];
    // A schedule is named by its `Name`, or — carrying none — by its position.
    let schedules = ["nightly", "Schedules[2]"];
    for handler in handlers {
        for schedule in schedules {
            let clause = format!(
                "ExecutionHandler {{{handler}}} for ExecutionHandlerService \
                 {{{AWS_SYSTEMS_MANAGER}}} in CreateRule.Scripts for Schedule {{{schedule}}}"
            );
            let case = format!("{handler} in {schedule}");

            let absent = document_does_not_exist(handler, AWS_SYSTEMS_MANAGER, schedule);
            assert_eq!(
                message(&absent),
                format!(
                    "The following parameter(s) are invalid: {clause}. The specified SSM \
                     document does not exist."
                ),
                "case {case:?}: unexpected wording for a document Systems Manager holds none of, \
                 got {:?}",
                message(&absent)
            );
            assert_eq!(
                code(&absent),
                "InvalidParameter",
                "case {case:?}: expected the service's own error code, got {:?}",
                code(&absent)
            );

            let missing_values = allowed_values_missing(handler, AWS_SYSTEMS_MANAGER, schedule);
            assert_eq!(
                message(&missing_values),
                format!(
                    "The following parameter(s) are invalid: {clause}. The specified SSM \
                     document must provide allowed values in {{parameters.command.allowedValues}}. \
                     Refer to the user guide for more information."
                ),
                "case {case:?}: unexpected wording for a document declaring no allowed values, \
                 got {:?}",
                message(&missing_values)
            );

            // Every `DocumentType` of the Systems Manager model that is not the
            // one a snapshot hook is run as
            // (`smithy_query(query="shape", shape="DocumentType")` of
            // `com.amazonaws.ssm`), including the dotted member.
            for document_type in [
                "Automation",
                "Session",
                "Package",
                "Automation.ChangeTemplate",
                "ConformancePackTemplate",
            ] {
                let refused = document_type_refused(
                    document_type,
                    handler,
                    AWS_SYSTEMS_MANAGER,
                    schedule,
                );
                assert_eq!(
                    message(&refused),
                    format!(
                        "The following parameter(s) are invalid: Document type \
                         {{{document_type}}} for {clause}. The specified SSM document must have \
                         a document type of 'Command'."
                    ),
                    "case {case:?} / {document_type:?}: unexpected wording for a document of \
                     another type, got {:?}",
                    message(&refused)
                );
            }
        }
    }
}

/// An `ExecutionRoleArn` in the emulator's own account, so `iam:PassRole` is
/// granted.
fn role_arn() -> String {
    format!(
        "arn:aws:iam::{}:role/AWSDataLifecycleManagerDefaultRole",
        engine::emulator_account_id()
    )
}

/// One emulator carrying only this service, over one shared engine — so no
/// Systems Manager is reachable from it.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(engine));
    router
}

/// This service and Systems Manager over ONE shared engine, as the assembled
/// router mounts them: the document a handler names exists only if Systems
/// Manager's own registry holds it, so without it mounted there is nothing to
/// ask.
fn emulator_with_systems_manager() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    router.set_request_authentication(false);
    router.register_service(EmulatedService::new(Arc::clone(&engine)));
    router.register_service(service_com_amazonaws_ssm_amazonssm::EmulatedService::new(
        Arc::clone(&engine),
    ));
    router
}

/// A SigV4 credential scope naming this service — what routes the request to dlm.
fn signed_for() -> String {
    format!(
        "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/dlm/aws4_request, \
         SignedHeaders=host, Signature=abc"
    )
}

/// One call over this service's REST JSON wire: the status and the JSON body.
async fn call(
    router: &MultiServiceRouter,
    method: &str,
    uri: &str,
    body: Option<Value>,
) -> (u16, Value) {
    let payload = body.map(|value| value.to_string()).unwrap_or_default();
    let mut builder = ::http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", format!("dlm.{REGION}.amazonaws.com"))
        .header("authorization", signed_for());
    if !payload.is_empty() {
        builder = builder.header("content-type", "application/json");
    }
    let request = builder
        .body(Bytes::from(payload))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let bytes = response.into_body();
    let parsed = if bytes.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// A create of a custom snapshot policy targeting instances — the policies
/// `CreateRule$Scripts` is admitted for — carrying `scripts`.
///
/// The description is spelled in the characters `PolicyDescription`'s
/// `@pattern(^[0-9A-Za-z _-]+$)` admits and clipped to its `@length(max: 500)`,
/// so a case name is never what is refused.
fn create_request(description: &str, scripts: Value) -> Value {
    let spelled: String = description
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, ' ' | '_' | '-') {
                character
            } else {
                '-'
            }
        })
        .take(500)
        .collect();
    json!({
        "ExecutionRoleArn": role_arn(),
        "Description": spelled,
        "State": "ENABLED",
        "PolicyDetails": {
            "PolicyType": "EBS_SNAPSHOT_MANAGEMENT",
            "ResourceTypes": ["INSTANCE"],
            "TargetTags": [{"Key": "backup", "Value": "daily"}],
            "Schedules": [{
                "Name": "nightly",
                "CreateRule": {"Interval": 12, "IntervalUnit": "HOURS", "Scripts": scripts},
                "RetainRule": {"Count": 2},
            }],
        },
    })
}

/// With no Systems Manager in the emulator nothing is ANSWERED about the document
/// a handler names, so nothing is concluded about it: the policy is taken as sent
/// and read back, whichever handler it names.
#[tokio::test]
async fn a_document_nothing_answered_about_concludes_nothing() {
    let router = emulator();
    let cases = [
        (
            "a handler naming a document",
            json!([{"ExecutionHandler": "my-hook", "ExecutionHandlerService": AWS_SYSTEMS_MANAGER}]),
        ),
        (
            "a handler naming the VSS automation",
            json!([{"ExecutionHandler": VSS_BACKUP_HANDLER}]),
        ),
    ];
    for (case, scripts) in cases {
        let (status, body) = call(
            &router,
            "POST",
            "/policies",
            Some(create_request(case, scripts.clone())),
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected HTTP 200 with nothing answered about the document, got \
             {status} with {body:?}"
        );
        let policy_id = body["PolicyId"].as_str().unwrap_or_default().to_string();
        assert!(
            !policy_id.is_empty(),
            "case {case:?}: expected a minted PolicyId, got {body:?}"
        );
        let (read_status, read) =
            call(&router, "GET", &format!("/policies/{policy_id}"), None).await;
        assert_eq!(
            read_status, 200,
            "case {case:?}: expected the stored policy to read back, got {read_status} with \
             {read:?}"
        );
        assert_eq!(
            read.pointer("/Policy/PolicyDetails/Schedules/0/CreateRule/Scripts"),
            Some(&scripts),
            "case {case:?}: expected the script set to round-trip, got {read:?}"
        );
    }
}

/// The `X-Amz-Target` prefix of Systems Manager (that crate's `OPERATIONS.md`).
const SSM_TARGET_PREFIX: &str = "AmazonSSM";

/// One Systems Manager call over its awsJson1.1 wire, signed for the same Region
/// this service's requests are: a document is held per Region, so that is the
/// Region this service asks about it in.
async fn ssm(router: &MultiServiceRouter, operation: &str, body: &Value) -> (u16, Value) {
    let request = ::http::Request::builder()
        .method("POST")
        .uri("/")
        .header("host", format!("ssm.{REGION}.amazonaws.com"))
        .header(
            "authorization",
            format!(
                "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/{REGION}/ssm/aws4_request, \
                 SignedHeaders=host, Signature=abc"
            ),
        )
        .header("content-type", "application/x-amz-json-1.1")
        .header("x-amz-target", format!("{SSM_TARGET_PREFIX}.{operation}"))
        .body(Bytes::from(body.to_string()))
        .expect("the test request is well formed");
    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let parsed = if response.body().is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(response.body()).unwrap_or(Value::Null)
    };
    (status, parsed)
}

/// Create one document through Systems Manager's own API, as a client registers a
/// hook before a policy names it.
async fn given_document(
    router: &MultiServiceRouter,
    case: &str,
    name: &str,
    document_type: &str,
    document_format: &str,
    content: &str,
) {
    let (status, created) = ssm(
        router,
        "CreateDocument",
        &json!({
            "Name": name,
            "DocumentType": document_type,
            "DocumentFormat": document_format,
            "Content": content,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case {case:?}: the document {name:?} must be created first, got {status} with {created}"
    );
}

/// What this service owes a policy naming one document.
#[derive(Debug, Clone, PartialEq, Eq)]
enum Owed {
    /// The document can run the hook, so the policy is stored.
    Accepted,
    /// Systems Manager holds no document of that name.
    Absent,
    /// The document carries another `DocumentType` than a hook is run as.
    OfType(&'static str),
    /// A `Command` document declaring no allowed values for `command`.
    NoAllowedValues,
}

/// One row: the document (where the row has one created first), the handler the
/// policy names it by, and what this service owes.
struct DocumentCase {
    case: &'static str,
    /// The document the row creates first: name, type, format and content.
    created: Option<(&'static str, &'static str, &'static str, &'static str)>,
    /// The `ExecutionHandler` the policy states — a name, an ARN, or a name
    /// nothing holds.
    handler: String,
    owed: Owed,
}

/// A `Command` body declaring `parameters.command.allowedValues`, in JSON.
const HOOK_COMMAND_JSON: &str = r#"{
  "schemaVersion": "2.2",
  "description": "A pre and post snapshot hook.",
  "parameters": {
    "command": {
      "type": "String",
      "description": "(Required) The lifecycle phase to run.",
      "allowedValues": ["pre-script", "post-script", "dry-run"]
    }
  },
  "mainSteps": [
    {
      "action": "aws:runShellScript",
      "name": "runHook",
      "inputs": { "runCommand": ["echo {{ command }}"] }
    }
  ]
}"#;

/// The same document tree in the OTHER format a document tree is written in, so
/// the inspection is seen not to depend on the format the document was authored
/// in.
const HOOK_COMMAND_YAML: &str = r#"schemaVersion: '2.2'
description: A pre and post snapshot hook.
parameters:
  command:
    type: String
    description: (Required) The lifecycle phase to run.
    allowedValues:
      - pre-script
      - post-script
      - dry-run
mainSteps:
  - action: 'aws:runShellScript'
    name: runHook
    inputs:
      runCommand:
        - echo {{ command }}
"#;

/// A `Command` body whose `command` parameter declares no allowed values at all.
const HOOK_WITHOUT_ALLOWED_VALUES: &str = r#"{
  "schemaVersion": "2.2",
  "description": "A hook that enumerates nothing.",
  "parameters": { "command": { "type": "String" } },
  "mainSteps": [
    {
      "action": "aws:runShellScript",
      "name": "runHook",
      "inputs": { "runCommand": ["echo hi"] }
    }
  ]
}"#;

/// A `Command` body that enumerates allowed values for ANOTHER parameter than the
/// one the stages are passed in.
const HOOK_WITH_ANOTHER_PARAMETER: &str = r#"{
  "schemaVersion": "2.2",
  "description": "A hook driven through another parameter.",
  "parameters": {
    "phase": { "type": "String", "allowedValues": ["pre-script", "post-script"] }
  },
  "mainSteps": [
    {
      "action": "aws:runShellScript",
      "name": "runHook",
      "inputs": { "runCommand": ["echo {{ phase }}"] }
    }
  ]
}"#;

/// An `Automation` body — a runbook, which is not what a snapshot hook is run as.
const AUTOMATION_RUNBOOK: &str = r#"{
  "schemaVersion": "0.3",
  "description": "A runbook this account owns.",
  "assumeRole": "{{ AutomationAssumeRole }}",
  "parameters": {
    "AutomationAssumeRole": { "type": "String" },
    "command": { "type": "String", "allowedValues": ["pre-script", "post-script"] }
  },
  "mainSteps": [
    {
      "name": "describe",
      "action": "aws:executeAwsApi",
      "inputs": { "Service": "ec2", "Api": "DescribeInstances" }
    }
  ]
}"#;

/// A `Session` body — another `DocumentType` a hook is not run as.
const SESSION_DOCUMENT: &str = r#"{
  "schemaVersion": "1.0",
  "description": "Start an interactive shell.",
  "sessionType": "Standard_Stream",
  "inputs": { "idleSessionTimeout": "20" }
}"#;

/// How many policies the store holds, read through `GetLifecyclePolicies`.
async fn policy_count(router: &MultiServiceRouter) -> usize {
    call(router, "GET", "/policies", None).await.1["Policies"]
        .as_array()
        .map(Vec::len)
        .unwrap_or_default()
}

/// Assert `answer` is the refusal `owed` names, worded as this service words it.
fn assert_refused(case: &str, status: u16, body: &Value, expected_message: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400, got {status} with {body:?}"
    );
    let wire_code = body["__type"].as_str().unwrap_or_default();
    assert!(
        wire_code.ends_with("InvalidRequestException"),
        "case {case:?}: expected the modelled InvalidRequestException, got {wire_code:?}"
    );
    assert_eq!(
        body["Code"].as_str().unwrap_or_default(),
        "InvalidParameter",
        "case {case:?}: expected the service's own error code, got {body:?}"
    );
    let answered = body["Message"]
        .as_str()
        .or_else(|| body["message"].as_str())
        .unwrap_or_default();
    assert_eq!(
        answered, expected_message,
        "case {case:?}: unexpected refusal wording, got {answered:?}"
    );
}

/// The rows every end-to-end case below is driven over: documents the account
/// created in both formats and both the type a hook runs as and types it does
/// not, documents Systems Manager PUBLISHES (which no create of this suite
/// registered), a document addressed by its ARN, a name nothing holds, and the
/// handler that names no document at all.
fn document_cases() -> Vec<DocumentCase> {
    vec![
        DocumentCase {
            case: "a Command document declaring the lifecycle phases",
            created: Some((
                "Hook-Command-Allowed",
                "Command",
                "JSON",
                HOOK_COMMAND_JSON,
            )),
            handler: "Hook-Command-Allowed".to_string(),
            owed: Owed::Accepted,
        },
        DocumentCase {
            case: "the same document authored in YAML",
            created: Some(("Hook.Command.Yaml", "Command", "YAML", HOOK_COMMAND_YAML)),
            handler: "Hook.Command.Yaml".to_string(),
            owed: Owed::Accepted,
        },
        DocumentCase {
            case: "a Command document addressed by its ARN",
            created: Some(("Hook-By-Arn", "Command", "JSON", HOOK_COMMAND_JSON)),
            handler: format!(
                "arn:aws:ssm:{REGION}:{}:document/Hook-By-Arn",
                engine::emulator_account_id()
            ),
            owed: Owed::Accepted,
        },
        DocumentCase {
            case: "the handler that names no document of the caller's",
            created: None,
            handler: VSS_BACKUP_HANDLER.to_string(),
            owed: Owed::Accepted,
        },
        DocumentCase {
            case: "an Automation runbook the account created",
            created: Some(("Hook-Automation", "Automation", "JSON", AUTOMATION_RUNBOOK)),
            handler: "Hook-Automation".to_string(),
            owed: Owed::OfType("Automation"),
        },
        DocumentCase {
            case: "an Automation runbook Systems Manager publishes",
            created: None,
            handler: "AWSEC2-CreateVssSnapshot".to_string(),
            owed: Owed::OfType("Automation"),
        },
        DocumentCase {
            case: "a Session document the account created",
            created: Some(("Hook-Session", "Session", "JSON", SESSION_DOCUMENT)),
            handler: "Hook-Session".to_string(),
            owed: Owed::OfType("Session"),
        },
        DocumentCase {
            case: "a Command document declaring no allowed values",
            created: Some((
                "Hook-No-Values",
                "Command",
                "JSON",
                HOOK_WITHOUT_ALLOWED_VALUES,
            )),
            handler: "Hook-No-Values".to_string(),
            owed: Owed::NoAllowedValues,
        },
        DocumentCase {
            case: "a Command document driven through another parameter",
            created: Some((
                "Hook-Other-Parameter",
                "Command",
                "JSON",
                HOOK_WITH_ANOTHER_PARAMETER,
            )),
            handler: "Hook-Other-Parameter".to_string(),
            owed: Owed::NoAllowedValues,
        },
        DocumentCase {
            case: "a Command document Systems Manager publishes that drives another parameter",
            created: None,
            handler: "AWS-ConfigureAWSPackage".to_string(),
            owed: Owed::NoAllowedValues,
        },
        DocumentCase {
            case: "a name Systems Manager holds no document under",
            created: None,
            handler: "Hook-Nothing-Holds".to_string(),
            owed: Owed::Absent,
        },
    ]
}

/// The refusal `owed` owes for `handler` in the schedule `schedule`, worded the
/// way this service words it.
fn owed_message(owed: &Owed, handler: &str, schedule: &str) -> Option<String> {
    match owed {
        Owed::Accepted => None,
        Owed::Absent => Some(message(&document_does_not_exist(
            handler,
            AWS_SYSTEMS_MANAGER,
            schedule,
        ))),
        Owed::OfType(document_type) => Some(message(&document_type_refused(
            document_type,
            handler,
            AWS_SYSTEMS_MANAGER,
            schedule,
        ))),
        Owed::NoAllowedValues => Some(message(&allowed_values_missing(
            handler,
            AWS_SYSTEMS_MANAGER,
            schedule,
        ))),
    }
}

/// RULE, end to end: a create stores the policy exactly when Systems Manager
/// holds a `Command` document under the handler that declares allowed values for
/// the `command` parameter, and refuses it — storing nothing — for every other
/// answer, naming which of the three it was.
#[tokio::test]
async fn a_create_resolves_the_handler_document_from_systems_manager() {
    let router = emulator_with_systems_manager();
    for row in document_cases() {
        if let Some((name, document_type, format, content)) = row.created {
            given_document(&router, row.case, name, document_type, format, content).await;
        }
        let held_before = policy_count(&router).await;
        let scripts = json!([{
            "ExecutionHandler": row.handler,
            "ExecutionHandlerService": AWS_SYSTEMS_MANAGER,
        }]);
        let (status, body) = call(
            &router,
            "POST",
            "/policies",
            Some(create_request(row.case, scripts)),
        )
        .await;
        match owed_message(&row.owed, &row.handler, "nightly") {
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected HTTP 200, got {status} with {body:?}",
                    row.case
                );
                let policy_id = body["PolicyId"].as_str().unwrap_or_default().to_string();
                let (read_status, read) =
                    call(&router, "GET", &format!("/policies/{policy_id}"), None).await;
                assert_eq!(
                    read_status, 200,
                    "case {:?}: expected the stored policy to read back, got {read_status} with \
                     {read:?}",
                    row.case
                );
                assert_eq!(
                    read.pointer("/Policy/PolicyDetails/Schedules/0/CreateRule/Scripts/0/ExecutionHandler")
                        .and_then(Value::as_str),
                    Some(row.handler.as_str()),
                    "case {:?}: expected the handler to round-trip, got {read:?}",
                    row.case
                );
                assert_eq!(
                    policy_count(&router).await,
                    held_before + 1,
                    "case {:?}: the accepted policy must be listed",
                    row.case
                );
            }
            Some(expected) => {
                assert_refused(row.case, status, &body, &expected);
                assert_eq!(
                    policy_count(&router).await,
                    held_before,
                    "case {:?}: a refused create must store nothing",
                    row.case
                );
            }
        }
    }
}

/// RULE, end to end: an update is judged by the same answer, and a refused one
/// leaves the stored policy exactly as it was.
#[tokio::test]
async fn an_update_resolves_the_handler_document_too() {
    let router = emulator_with_systems_manager();
    given_document(
        &router,
        "the update's starting policy",
        "Hook-Update-Allowed",
        "Command",
        "JSON",
        HOOK_COMMAND_JSON,
    )
    .await;
    let accepted = json!([{
        "ExecutionHandler": "Hook-Update-Allowed",
        "ExecutionHandlerService": AWS_SYSTEMS_MANAGER,
    }]);
    let (status, created) = call(
        &router,
        "POST",
        "/policies",
        Some(create_request("the update's starting policy", accepted.clone())),
    )
    .await;
    assert_eq!(
        status, 200,
        "the starting policy must be created, got {status} with {created:?}"
    );
    let policy_id = created["PolicyId"].as_str().unwrap_or_default().to_string();

    for row in document_cases() {
        if let Some((name, document_type, format, content)) = row.created {
            given_document(&router, row.case, name, document_type, format, content).await;
        }
        let mut request = create_request(row.case, json!([{
            "ExecutionHandler": row.handler,
            "ExecutionHandlerService": AWS_SYSTEMS_MANAGER,
        }]));
        // An update addresses the policy by its id and may not restate the
        // members a create fixed.
        let details = request["PolicyDetails"].clone();
        let update = json!({ "PolicyDetails": details });
        request = update;
        let (status, body) = call(
            &router,
            "PATCH",
            &format!("/policies/{policy_id}"),
            Some(request),
        )
        .await;
        let stored = call(&router, "GET", &format!("/policies/{policy_id}"), None)
            .await
            .1;
        let held = stored
            .pointer("/Policy/PolicyDetails/Schedules/0/CreateRule/Scripts/0/ExecutionHandler")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        match owed_message(&row.owed, &row.handler, "nightly") {
            None => {
                assert_eq!(
                    status, 200,
                    "case {:?}: expected HTTP 200 from the update, got {status} with {body:?}",
                    row.case
                );
                assert_eq!(
                    held, row.handler,
                    "case {:?}: the accepted update must be what a read reports",
                    row.case
                );
            }
            Some(expected) => {
                assert_refused(row.case, status, &body, &expected);
                assert_ne!(
                    held, row.handler,
                    "case {:?}: a refused update must leave the stored handler alone",
                    row.case
                );
            }
        }
        // Put the policy back on the handler every row starts from, so one row's
        // accepted update is not what the next row is judged against.
        let (reset, reset_body) = call(
            &router,
            "PATCH",
            &format!("/policies/{policy_id}"),
            Some(json!({
                "PolicyDetails": create_request("reset", accepted.clone())["PolicyDetails"],
            })),
        )
        .await;
        assert_eq!(
            reset, 200,
            "case {:?}: the policy must be restored between rows, got {reset} with {reset_body:?}",
            row.case
        );
    }
}
