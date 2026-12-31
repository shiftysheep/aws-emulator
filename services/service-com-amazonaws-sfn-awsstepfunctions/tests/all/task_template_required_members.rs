// SPDX-License-Identifier: CC0-1.0

//! Every member the invoked API REQUIRES of a `Task` state's request, reported where the
//! definition is SUBMITTED — driven over this service's own wire protocol through the
//! production router, so what is asserted is what a signed AWS SDK request observes.
//!
//! The rule under test: a `Task` state's service integration performs one API operation
//! and the document its payload template builds IS that operation's request, so a
//! template that does not carry a member that operation's model marks `required`
//! describes a request the service cannot serve, whatever an execution's data turns out
//! to be. `CreateStateMachine` refuses such a definition `InvalidDefinition` with ONE
//! subject per member it owes, in the order that integration's refusal lists them, and
//! leaves no state machine behind; `ValidateStateMachineDefinition` reports the same
//! thing as one ERROR diagnostic per owed member, located at the template that owes it.
//!
//! The harness is `state_machine_lifecycle`'s and the validation readers are
//! `definition_validation`'s; `tests/all/main.rs` is this binary's crate root, so each is
//! reached through `crate::<suite>`.

use serde_json::{json, Value};

use service_com_amazonaws_sfn_awsstepfunctions::state::asl::SCHEMA_VALIDATION_FAILED;
use service_com_amazonaws_sfn_awsstepfunctions::state::{
    INVALID_STATE_MACHINE_DEFINITION, SEVERITY_ERROR, VALIDATION_RESULT_FAIL,
};

use crate::definition_validation::{diagnostics, result_of, validate};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ROLE_ARN};

/// The one state every definition below declares, which the subjects locate.
const STATE: &str = "Call";

/// The subject such a refusal states about a field the request at `location` owes.
fn owed(field: &str, location: &str) -> String {
    format!(
        "{SCHEMA_VALIDATION_FAILED}: The field '{field}' is required but was missing at {location}"
    )
}

/// One row of the table: a `Task` state's template, and the members it owes.
struct Owing {
    case: &'static str,
    /// The `Resource` the state names.
    resource: &'static str,
    /// The member the state builds its request in: `Parameters`, or `Arguments` for a
    /// state written in JSONata.
    member: &'static str,
    /// The query language the state declares, where a row declares one.
    language: Option<&'static str>,
    /// The payload template it builds its request in.
    template: fn() -> Value,
    /// The fields the refusal states as owed, in the order it states them — empty where
    /// the template carries every member the call needs, so the definition is created.
    owed: &'static [&'static str],
}

/// A definition whose `Task` template owes a member of the call it names is refused where
/// it is submitted, naming every such member, and nothing is created.
///
/// The rows span five integrations (an Athena query, an AWS Backup job, an AWS Glue job
/// run, a DynamoDB write and a nested execution of this service's own API), the number of
/// members a request can owe (one, two and three), a template that carries them all, the
/// JSONata state that builds its request in `Arguments` instead, the AWS SDK family's own
/// spelling of one integration, and a template that owes a member while carrying a field
/// its call does not admit — which is reported for the member it owes alone.
#[tokio::test]
async fn a_definition_owing_a_members_of_its_call_is_refused_where_it_is_submitted() {
    let rows: &[Owing] = &[
        Owing {
            case: "a query owing the statement it runs",
            resource: "arn:aws:states:::athena:startQueryExecution",
            member: "Parameters",
            language: None,
            template: || json!({ "WorkGroup": "primary" }),
            owed: &["QueryString"],
        },
        Owing {
            // A template that owes a member AND carries a field naming no member of its
            // call: the member it owes is the whole refusal, because a request missing
            // what the call cannot be made without describes no request to judge the rest
            // of. The counterpart — the same field in a template that owes nothing, where
            // the field IS reported — is `crate::integration_request_members`.
            case: "a write owing the item it writes beside a field of another call",
            resource: "arn:aws:states:::dynamodb:putItem",
            member: "Parameters",
            language: None,
            template: || json!({ "TableName": "orders", "FunctionName": "greet" }),
            owed: &["Item"],
        },
        Owing {
            case: "the same query carrying it",
            resource: "arn:aws:states:::athena:startQueryExecution",
            member: "Parameters",
            language: None,
            template: || json!({ "QueryString": "SELECT 1", "WorkGroup": "primary" }),
            owed: &[],
        },
        Owing {
            // Three members at once, stated in the order the job's own entry records for
            // it, which is the invoked model's declaration order here.
            case: "a backup job owing every member of its call",
            resource: "arn:aws:states:::aws-sdk:backup:startBackupJob",
            member: "Parameters",
            language: None,
            template: || json!({ "StartWindowMinutes": 60 }),
            owed: &["BackupVaultName", "ResourceArn", "IamRoleArn"],
        },
        Owing {
            case: "a job run owing the job it runs",
            resource: "arn:aws:states:::glue:startJobRun",
            member: "Parameters",
            language: None,
            template: || json!({ "Arguments": { "--kind": "nightly" } }),
            owed: &["JobName"],
        },
        Owing {
            // A JSONata state builds the same request in `Arguments`, so that is the
            // template judged and the place the subject names.
            case: "a JSONata job run owing the job it runs",
            resource: "arn:aws:states:::glue:startJobRun",
            member: "Arguments",
            language: Some("JSONata"),
            template: || json!({ "Arguments": { "--kind": "nightly" } }),
            owed: &["JobName"],
        },
        Owing {
            case: "a write owing the item it writes",
            resource: "arn:aws:states:::dynamodb:putItem",
            member: "Parameters",
            language: None,
            template: || json!({ "TableName": "orders" }),
            owed: &["Item"],
        },
        Owing {
            // The integration's own PascalCase convention is the FIELD a template writes
            // a member under, whatever case the invoked model spells it in.
            case: "a nested execution owing the state machine it starts",
            resource: "arn:aws:states:::states:startExecution",
            member: "Parameters",
            language: None,
            template: || json!({ "input": { "n": 1 } }),
            owed: &["StateMachineArn"],
        },
    ];

    let emulator = Emulator::new();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let mut state = json!({ "Type": "Task", "Resource": row.resource, "End": true });
        state[row.member] = (row.template)();
        if let Some(language) = row.language {
            state["QueryLanguage"] = json!(language);
        }
        let definition =
            json!({ "StartAt": STATE, "States": { STATE: state } }).to_string();
        let name = format!("owing-{index}");
        let (status, created) = emulator
            .call(
                "CreateStateMachine",
                &json!({
                    "name": &name,
                    "definition": &definition,
                    "roleArn": ROLE_ARN,
                }),
            )
            .await;

        if row.owed.is_empty() {
            assert_eq!(
                status, 200,
                "case {case:?}: this template carries every member its call needs, got {status} \
                 with {created:?}"
            );
            continue;
        }

        assert_eq!(
            (status, error_code(&created).as_str()),
            (400, "InvalidDefinition"),
            "case {case:?}: expected a 400 InvalidDefinition, got {status} with {created:?}"
        );
        let location = format!("/States/{STATE}/{}", row.member);
        let subjects: Vec<String> = row.owed.iter().map(|field| owed(field, &location)).collect();
        let expected = format!(
            "{INVALID_STATE_MACHINE_DEFINITION}: '{}'",
            subjects.join(", ")
        );
        let actual = string(&created, "message");
        assert_eq!(
            actual, expected,
            "case {case:?}: expected the refusal {expected:?}, got {actual:?}"
        );

        // A refused create leaves nothing behind: the state machine it names is absent.
        let (described_status, described) = emulator
            .call(
                "DescribeStateMachine",
                &json!({
                    "stateMachineArn":
                        format!("arn:aws:states:us-west-2:000000000000:stateMachine:{name}"),
                }),
            )
            .await;
        assert_eq!(
            (described_status, error_code(&described).as_str()),
            (400, "StateMachineDoesNotExist"),
            "case {case:?}: a refused create leaves no state machine, got {described_status} with \
             {described:?}"
        );

        // And the same walk answers `ValidateStateMachineDefinition`: the definition
        // FAILS verification, with one ERROR diagnostic per member it owes, each located
        // at the template that owes it.
        let validated = validate(&emulator, case, &json!({ "definition": &definition })).await;
        assert_eq!(
            result_of(&validated),
            VALIDATION_RESULT_FAIL,
            "case {case:?}: expected the validation to FAIL, got {validated:?}"
        );
        let reported = diagnostics(&validated);
        for field in row.owed {
            let found = reported.iter().any(|diagnostic| {
                diagnostic.get("severity").and_then(Value::as_str) == Some(SEVERITY_ERROR)
                    && diagnostic.get("code").and_then(Value::as_str)
                        == Some(SCHEMA_VALIDATION_FAILED)
                    && diagnostic.get("location").and_then(Value::as_str)
                        == Some(location.as_str())
                    && diagnostic
                        .get("message")
                        .and_then(Value::as_str)
                        .is_some_and(|message| message.contains(field))
            });
            assert!(
                found,
                "case {case:?}: expected a {SCHEMA_VALIDATION_FAILED} diagnostic about {field:?} \
                 at {location}, got {reported:?}"
            );
        }
    }
}
