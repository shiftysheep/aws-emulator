// SPDX-License-Identifier: CC0-1.0

//! WHICH component of a submitted ARN a refusal of this service names, and how it words
//! the qualified REFERENCE an operation wanted — driven end to end over this service's own
//! wire protocol (`awsJson1_0`, `POST /` with `X-Amz-Target: AWSStepFunctions.<Operation>`)
//! through the production `MultiServiceRouter`, so what is asserted is what a signed AWS
//! SDK request observes.
//!
//! The rules under test:
//!
//! 1. a refusal about an ARN names the FIRST component the reading that operation
//!    addresses its resource by rejected, in that service's own fixed wording for the
//!    component: `Invalid Arn: 'Service not valid in this context: <service>'` for the
//!    service token and `Invalid Arn: 'Resource type not valid in this context: <type>'`
//!    for the resource type, each carrying only the token read off the ARN the request
//!    sent. The readings differ in the ORDER they ask: an operation addressing an
//!    EXECUTION asks the resource type first, since the type is what names an execution,
//!    and every operation addressing a resource OF this service — a state machine, an
//!    activity, a Map Run, a taggable resource — asks the service token first. It is a
//!    sequence and not a blanket rule, so another service's ARN whose resource type IS the
//!    one an execution member takes is refused for the service after all;
//! 2. an ARN that parses and names a state machine of this service, but is not the KIND of
//!    reference the member takes, is refused for the reference rather than diagnosed as a
//!    shape: the read and the delete of an ALIAS name the alias qualifier the ARN does not
//!    carry, the delete of a VERSION names the version qualifier it does not carry, and a
//!    member that takes an unqualified or VERSION-qualified ARN names the version
//!    reference it wanted. Each is the modelled `InvalidArn` (client, HTTP 400) and none
//!    carries the `Invalid Arn: '...'` envelope, which is reserved for a defect in the
//!    ARN's own shape;
//! 3. `ListStateMachineVersions` SERVES every state machine ARN of this service whose
//!    versions it can list, qualified or not: no version is published under a version or
//!    an alias reference, so the listing it answers with is the empty page —
//!    `stateMachineVersions` is `@required`, so the member is present and empty — and
//!    never a refusal.
//!
//! The harness (`Emulator`, `create_machine`, `error_code`, `string`) is the one
//! `state_machine_lifecycle` builds, the published versions come from
//! `state_machine_versions`' own `machine_with_versions` and the aliases from
//! `state_machine_aliases`' `create_alias`; `tests/all/main.rs` is this binary's crate
//! root, so each is reached through `crate::`.

use serde_json::{json, Value};

use crate::state_machine_aliases::{create_alias, route};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ACCOUNT, REGION};
use crate::state_machine_versions::machine_with_versions;

/// The error code every refusal in this suite carries: the modelled
/// `com.amazonaws.sfn#InvalidArn`, `@error("client")` with `@httpError(400)`
/// (`smithy_query(query="operation",operation="StartExecution,DescribeStateMachine,DescribeStateMachineForExecution,DescribeStateMachineAlias,DeleteStateMachineAlias,DeleteStateMachineVersion,ListStateMachineAliases")`).
const INVALID_ARN: &str = "InvalidArn";

/// The `message` member of a response body.
fn message(body: &Value) -> String {
    body.get("message")
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
        .to_string()
}

/// The request body that puts `arn` in `member`, plus every other member the operation
/// models as required or needs to get past its own input rule.
fn request(operation: &str, member: &str, arn: &str) -> Value {
    let mut body = json!({ member: arn });
    match operation {
        "TagResource" => body["tags"] = json!([{ "key": "k", "value": "v" }]),
        // "You must specify at least one of the description or routingConfiguration
        // parameters to update a state machine alias".
        "UpdateStateMachineAlias" => body["description"] = json!("a repoint"),
        _ => {}
    }
    body
}

/// Assert that `operation` refuses `arn` in `member` with `InvalidArn` and exactly
/// `expected`, and answer the message it stated.
async fn expect_refusal(
    emulator: &Emulator,
    case: &str,
    operation: &str,
    member: &str,
    arn: &str,
    expected: &str,
) -> String {
    let (status, body) = emulator
        .call(operation, &request(operation, member, arn))
        .await;
    let code = error_code(&body);
    let stated = message(&body);
    assert_eq!(
        (status, code.as_str(), stated.as_str()),
        (400, INVALID_ARN, expected),
        "case {case:?} on {operation}.{member}: expected 400 {INVALID_ARN} {expected:?}, got \
         {status} {code} {stated:?}"
    );
    stated
}

/// The whole message for an ARN whose SERVICE token is what the reading rejected.
fn service_diagnosis(service: &str) -> String {
    format!("Invalid Arn: 'Service not valid in this context: {service}'")
}

/// The whole message for an ARN whose RESOURCE TYPE is what the reading rejected.
fn resource_type_diagnosis(kind: &str) -> String {
    format!("Invalid Arn: 'Resource type not valid in this context: {kind}'")
}

// ---------------------------------------------------------------------------
// 1. Which component the refusal names
// ---------------------------------------------------------------------------

/// RULE: the refusal names the first component the operation's own reading rejected —
/// the resource type where it addresses an execution, the service token where it
/// addresses a resource of this service.
///
/// The rows span what the rule generalises over: the AWS service the ARN names and the
/// resource type it writes (each taken from that service's own published ARN form), the
/// operation and the member the value sits in, and the resource kind that member
/// addresses. The last row is the one where the ORDER shows: an ARN of another service
/// whose resource type IS the one an execution member takes passes the type and is
/// refused for the service.
#[tokio::test]
async fn an_arn_refusal_names_the_component_its_own_reading_rejected() {
    let emulator = Emulator::new();

    // (case, the ARN, the resource type it writes) — ARN forms other AWS services mint,
    // none of which this service owns.
    let foreign: Vec<(&str, String, &str, &str)> = vec![
        (
            "a Lambda function",
            format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:a-function"),
            "lambda",
            "function",
        ),
        (
            "a CloudWatch Logs log group",
            format!("arn:aws:logs:{REGION}:{ACCOUNT}:log-group:/aws/vendedlogs/states"),
            "logs",
            "log-group",
        ),
        (
            "an SNS topic, whose resource portion is the name alone",
            format!("arn:aws:sns:{REGION}:{ACCOUNT}:a-topic"),
            "sns",
            "a-topic",
        ),
    ];

    // The members that address a resource OF this service read the SERVICE first.
    let by_service = [
        ("StartExecution", "stateMachineArn"),
        ("DescribeStateMachine", "stateMachineArn"),
        ("ListStateMachineAliases", "stateMachineArn"),
        ("DescribeActivity", "activityArn"),
        ("DescribeMapRun", "mapRunArn"),
        ("ListTagsForResource", "resourceArn"),
        ("DescribeStateMachineAlias", "stateMachineAliasArn"),
    ];
    // The members that address an EXECUTION read the RESOURCE TYPE first.
    let by_execution = [
        ("DescribeStateMachineForExecution", "executionArn"),
        ("DescribeExecution", "executionArn"),
        ("GetExecutionHistory", "executionArn"),
        ("StopExecution", "executionArn"),
        ("ListMapRuns", "executionArn"),
    ];

    for (case, arn, service, kind) in &foreign {
        for (operation, member) in by_service {
            let stated =
                expect_refusal(&emulator, case, operation, member, arn, &service_diagnosis(service))
                    .await;
            assert!(
                !stated.contains(kind),
                "case {case:?} on {operation}.{member}: a service refusal states the service \
                 alone, got {stated:?}"
            );
        }
        for (operation, member) in by_execution {
            expect_refusal(
                &emulator,
                case,
                operation,
                member,
                arn,
                &resource_type_diagnosis(kind),
            )
            .await;
        }
    }

    // Once the SERVICE is this one, every reading reports the resource type the ARN
    // names, whichever type that is.
    let prefix = format!("arn:aws:states:{REGION}:{ACCOUNT}");
    for (case, arn, kind, operation, member) in [
        (
            "an activity ARN where an execution is addressed",
            format!("{prefix}:activity:an-activity"),
            "activity",
            "DescribeExecution",
            "executionArn",
        ),
        (
            "a Map Run ARN where an execution is addressed",
            format!("{prefix}:mapRun:a-machine/mapLabel:abcd"),
            "mapRun",
            "GetExecutionHistory",
            "executionArn",
        ),
        (
            "an execution ARN where a state machine is addressed",
            format!("{prefix}:execution:a-machine:run-1"),
            "execution",
            "StartExecution",
            "stateMachineArn",
        ),
        (
            "an activity ARN where a Map Run is addressed",
            format!("{prefix}:activity:an-activity"),
            "activity",
            "DescribeMapRun",
            "mapRunArn",
        ),
    ] {
        expect_refusal(
            &emulator,
            case,
            operation,
            member,
            &arn,
            &resource_type_diagnosis(kind),
        )
        .await;
    }

    // The row where the order shows: the resource type an execution member takes, under
    // ANOTHER service's ARN — the type passes, so the service is what is left to report.
    expect_refusal(
        &emulator,
        "another service's ARN whose resource type names an execution",
        "DescribeStateMachineForExecution",
        "executionArn",
        &format!("arn:aws:swf:{REGION}:{ACCOUNT}:execution:a-machine:run-1"),
        &service_diagnosis("swf"),
    )
    .await;
}

// ---------------------------------------------------------------------------
// 2. The qualified reference the member wanted
// ---------------------------------------------------------------------------

/// The sentence the read and the delete of an ALIAS state for an ARN carrying no alias
/// qualifier.
fn missing_alias_qualifier(arn: &str) -> String {
    format!("State machine alias ARN must contain an alias qualifier: {arn}")
}

/// The sentence the delete of a VERSION states for an ARN carrying no version qualifier.
fn missing_version_qualifier(arn: &str) -> String {
    format!("Arn missing version qualifier: {arn}")
}

/// The sentence a member taking an unqualified or VERSION-qualified ARN states for a
/// qualifier that names an alias instead.
fn not_a_version_reference(arn: &str) -> String {
    format!("Invalid State Machine version ARN was specified for the resource: {arn}")
}

/// RULE: an ARN that names a state machine of this service but is not the kind of
/// reference the member takes is refused for the REFERENCE, in the sentence the calling
/// operation words it with, and never inside the ARN-diagnosis envelope.
///
/// The rows span the forms a state machine ARN can take beside the one wanted —
/// unqualified, version-qualified, alias-qualified, and carrying a Distributed Map label —
/// over the three kinds of reference this service's members address, and over state
/// machines that DO and do not exist, since the ARN is judged before anything is resolved.
#[tokio::test]
async fn an_arn_of_the_wrong_reference_kind_names_the_reference_wanted() {
    let emulator = Emulator::new();
    let machine = machine_with_versions(&emulator, "reference-kinds", 1).await;
    create_alias(
        &emulator,
        "PROD",
        Some("the served alias"),
        &[route(&format!("{machine}:1"), 100)],
    )
    .await;
    let absent = format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:never-created");

    for base in [&machine, &absent] {
        let unqualified = base.clone();
        let version = format!("{base}:1");
        let alias = format!("{base}:PROD");
        let labeled = format!("{base}/mapStateLabel");

        // An ALIAS is addressed: every form that carries no alias qualifier names the
        // qualifier it is missing — a version qualifier is no alias qualifier.
        for (case, arn) in [
            ("an unqualified ARN", &unqualified),
            ("a version-qualified ARN", &version),
            ("a labeled ARN", &labeled),
        ] {
            for operation in ["DescribeStateMachineAlias", "DeleteStateMachineAlias"] {
                let stated = expect_refusal(
                    &emulator,
                    case,
                    operation,
                    "stateMachineAliasArn",
                    arn,
                    &missing_alias_qualifier(arn),
                )
                .await;
                assert!(
                    !stated.starts_with("Invalid Arn: '"),
                    "case {case:?} on {operation}: a reference refusal carries no ARN-diagnosis \
                     envelope, got {stated:?}"
                );
            }
        }

        // A VERSION is addressed: every form that carries no version qualifier names that
        // qualifier — an alias qualifier is no version qualifier.
        for (case, arn) in [
            ("an unqualified ARN", &unqualified),
            ("an alias-qualified ARN", &alias),
            ("a labeled ARN", &labeled),
        ] {
            expect_refusal(
                &emulator,
                case,
                "DeleteStateMachineVersion",
                "stateMachineVersionArn",
                arn,
                &missing_version_qualifier(arn),
            )
            .await;
        }

        // A member that takes the UNQUALIFIED or the VERSION form: a qualifier naming an
        // alias is no version reference, so the ARN is what the refusal is about.
        for (operation, member) in [
            ("DescribeStateMachine", "stateMachineArn"),
            ("ListStateMachineAliases", "stateMachineArn"),
        ] {
            expect_refusal(
                &emulator,
                "an alias-qualified ARN",
                operation,
                member,
                &alias,
                &not_a_version_reference(&alias),
            )
            .await;
        }
    }

    // The controls: each member still SERVES the reference it does take, so the refusals
    // above are about the ARN the request carried and not about the operation.
    let served = emulator
        .ok(
            "DescribeStateMachineAlias",
            &json!({ "stateMachineAliasArn": format!("{machine}:PROD") }),
        )
        .await;
    assert_eq!(
        string(&served, "name"),
        "PROD",
        "the alias ARN must still be served, got {served:?}"
    );
    let served = emulator
        .ok(
            "DescribeStateMachine",
            &json!({ "stateMachineArn": format!("{machine}:1") }),
        )
        .await;
    assert_eq!(
        string(&served, "stateMachineArn"),
        format!("{machine}:1"),
        "the version ARN must still be served, got {served:?}"
    );
}

// ---------------------------------------------------------------------------
// 3. The listing a qualified ARN earns
// ---------------------------------------------------------------------------

/// RULE: `ListStateMachineVersions` answers the versions the store holds under the ARN it
/// was given, and the EMPTY page where it holds none — a version or an alias reference has
/// no versions published under it, which is a listing with nothing in it and not a
/// refusal.
///
/// The rows span the ARN forms: the unqualified one that does list versions (the control),
/// a version qualifier, an alias qualifier, a qualifier that names neither, and the same
/// forms of a state machine that was never created.
#[tokio::test]
async fn a_version_listing_answers_an_empty_page_for_a_qualified_arn() {
    let emulator = Emulator::new();
    let machine = machine_with_versions(&emulator, "version-listing", 2).await;
    let absent = format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:never-created");

    let listed = emulator
        .ok(
            "ListStateMachineVersions",
            &json!({ "stateMachineArn": &machine }),
        )
        .await;
    let arns: Vec<String> = listed
        .get("stateMachineVersions")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a stateMachineVersions list in {listed:?}"))
        .iter()
        .map(|item| string(item, "stateMachineVersionArn"))
        .collect();
    assert_eq!(
        arns,
        vec![format!("{machine}:2"), format!("{machine}:1")],
        "the unqualified ARN lists the versions it published, got {listed:?}"
    );

    for base in [&machine, &absent] {
        for (case, arn) in [
            ("a version qualifier", format!("{base}:1")),
            ("an alias qualifier", format!("{base}:PROD")),
            ("a qualifier that names neither", format!("{base}:1-beta")),
        ] {
            let case = format!("{case} on {arn}");
            let (status, body) = emulator
                .call(
                    "ListStateMachineVersions",
                    &json!({ "stateMachineArn": &arn }),
                )
                .await;
            assert_eq!(
                (status, body.get("stateMachineVersions")),
                (200, Some(&json!([]))),
                "case {case:?}: expected 200 and the empty listing, got {status} with body \
                 {body:?}"
            );
            assert_eq!(
                body.get("nextToken"),
                None,
                "case {case:?}: an empty page ends the listing, got {body:?}"
            );
        }
    }

    // And the control that the empty pages are the REFERENCE and not a listing that
    // stopped working: the unqualified ARN still lists both versions afterwards.
    let again = emulator
        .ok(
            "ListStateMachineVersions",
            &json!({ "stateMachineArn": &machine }),
        )
        .await;
    assert_eq!(
        again.get("stateMachineVersions"),
        listed.get("stateMachineVersions"),
        "the listing must be unchanged, got {again:?}"
    );
}
