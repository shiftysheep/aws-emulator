// SPDX-License-Identifier: CC0-1.0

//! WHAT an `InvalidArn` refusal of this service SAYS, driven end to end over this
//! service's own wire protocol (`awsJson1_0`, `POST /` with `X-Amz-Target:
//! AWSStepFunctions.<Operation>`) through the production `MultiServiceRouter`, so what is
//! asserted is what a signed AWS SDK request observes.
//!
//! Three classes of malformed ARN, each worded by the ONE validator every operation of
//! this service reads its ARN members through, so the rules hold for every operation and
//! every member rather than for the ones a recording happened to exercise:
//!
//! 1. an ARN whose REGION field carries no text names no region to compare, so it is
//!    refused for that empty field — `Invalid Arn: 'Region can not be empty: <arn>'` —
//!    and never as a region that disagrees with the endpoint's, which would also put the
//!    deployment's own region into a refusal about the caller's value;
//! 2. text that does not carry the fields an ARN is written in is refused with ONE
//!    generic clause naming the value — `Invalid Arn: 'Invalid ARN format: <arn>'` —
//!    which states nothing about how many fields a parser expected;
//! 3. a well-formed ARN of this service that names a state machine rather than one of its
//!    ALIASES, on a member that addresses an alias, is refused with a plain sentence about
//!    the reference the member wanted — with no `Invalid Arn: '...'` envelope around it,
//!    because what is wrong is the resource the ARN names and not the ARN's shape. WHICH
//!    sentence is the operation's own: the read and the delete of an alias name the
//!    qualifier the ARN does not carry (`State machine alias ARN must contain an alias
//!    qualifier: <arn>`), the update names the reference it would not take (`Invalid state
//!    machine alias ARN was specified for the resource: <arn>`).
//!
//! The controls under them are the neighbouring branches the three must not swallow: an
//! ARN whose region names ANOTHER region keeps the region-mismatch clause, a well-formed
//! alias ARN is still served, and an unqualified ARN where a VERSION is wanted keeps its
//! own missing-qualifier sentence.
//!
//! The harness (`Emulator`, `error_code`, `string`) is the one `state_machine_lifecycle`
//! builds, the published versions come from `state_machine_versions`' own
//! `machine_with_versions` and the aliases from `state_machine_aliases`' `create_alias`;
//! `tests/all/main.rs` is this binary's crate root, so each is reached through `crate::`.

use serde_json::{json, Value};

use crate::state_machine_aliases::{create_alias, route};
use crate::state_machine_lifecycle::{error_code, string, Emulator, ACCOUNT, REGION};
use crate::state_machine_versions::machine_with_versions;

/// The error code every refusal in this suite carries: the modelled
/// `com.amazonaws.sfn#InvalidArn`, `@error("client")` with `@httpError(400)`
/// (`smithy_query(query="operation",operation="PublishStateMachineVersion,StopExecution,TagResource,DescribeStateMachineAlias,UpdateStateMachineAlias")`).
const INVALID_ARN: &str = "InvalidArn";

/// The message an ARN whose region field is empty earns.
fn empty_region_message(arn: &str) -> String {
    format!("Invalid Arn: 'Region can not be empty: {arn}'")
}

/// The message text that carries fewer fields than an ARN is written in earns.
fn invalid_format_message(arn: &str) -> String {
    format!("Invalid Arn: 'Invalid ARN format: {arn}'")
}

/// The message an ARN that names no state machine alias earns on the member the UPDATE of
/// an alias addresses one by — a plain sentence, with no ARN-diagnosis envelope.
fn not_an_alias_message(arn: &str) -> String {
    format!("Invalid state machine alias ARN was specified for the resource: {arn}")
}

/// The message the same ARN earns on the members the READ and the DELETE of an alias
/// address one by: the alias qualifier the ARN does not carry.
fn missing_alias_qualifier_message(arn: &str) -> String {
    format!("State machine alias ARN must contain an alias qualifier: {arn}")
}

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
        "UntagResource" => body["tagKeys"] = json!(["k"]),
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
    assert_eq!(
        (status, code.as_str()),
        (400, INVALID_ARN),
        "case {case:?} on {operation}.{member}: expected 400 {INVALID_ARN}, got {status} {code} \
         with body {body:?}"
    );
    let stated = message(&body);
    assert_eq!(
        stated, expected,
        "case {case:?} on {operation}.{member}: expected {expected:?}, got {stated:?}"
    );
    stated
}

// ---------------------------------------------------------------------------
// 1. An ARN whose region field is empty
// ---------------------------------------------------------------------------

/// RULE: an ARN written with an EMPTY region field is refused for that field, on every
/// operation and every ARN member — not as a region that does not match the endpoint's.
///
/// The rows span what the rule generalises over: the operation and the member the ARN
/// sits in, the resource TYPE the ARN names (a state machine, a qualified state machine —
/// a version and an alias —, an execution, a Map Run child's Express execution, an
/// activity and a Map Run), the ARN's partition, and whether the ACCOUNT field beside the
/// empty region is filled in or empty too.
#[tokio::test]
async fn an_arn_with_an_empty_region_field_is_refused_for_the_empty_field() {
    let emulator = Emulator::new();

    // (case, operation, member, the ARN — every one of them written with no region)
    let cases: Vec<(&str, &str, &str, String)> = vec![
        (
            "a state machine ARN on a publish",
            "PublishStateMachineVersion",
            "stateMachineArn",
            format!("arn:aws:states::{ACCOUNT}:stateMachine:region-rule"),
        ),
        (
            "a state machine ARN on a describe",
            "DescribeStateMachine",
            "stateMachineArn",
            format!("arn:aws:states::{ACCOUNT}:stateMachine:region-rule"),
        ),
        (
            "a state machine ARN on a start",
            "StartExecution",
            "stateMachineArn",
            format!("arn:aws:states::{ACCOUNT}:stateMachine:region-rule"),
        ),
        (
            "an execution ARN on a stop",
            "StopExecution",
            "executionArn",
            format!("arn:aws:states::{ACCOUNT}:execution:region-rule:halt-edge"),
        ),
        (
            "an execution ARN on a describe",
            "DescribeExecution",
            "executionArn",
            format!("arn:aws:states::{ACCOUNT}:execution:region-rule:run-1"),
        ),
        (
            "a Map Run child's Express execution ARN",
            "DescribeExecution",
            "executionArn",
            format!("arn:aws:states::{ACCOUNT}:express:region-rule/mapLabel:run-1:abcd"),
        ),
        (
            "a state machine ARN on a tagging call, with no account either",
            "TagResource",
            "resourceArn",
            "arn:aws:states:::stateMachine:region-rule".to_string(),
        ),
        (
            "an activity ARN on a tag listing, with no account either",
            "ListTagsForResource",
            "resourceArn",
            "arn:aws:states:::activity:an-activity".to_string(),
        ),
        (
            "an activity ARN on an untag",
            "UntagResource",
            "resourceArn",
            format!("arn:aws:states::{ACCOUNT}:activity:an-activity"),
        ),
        (
            "a Map Run ARN",
            "DescribeMapRun",
            "mapRunArn",
            format!("arn:aws:states::{ACCOUNT}:mapRun:region-rule/mapLabel:abcd"),
        ),
        (
            "a version-qualified state machine ARN",
            "DeleteStateMachineVersion",
            "stateMachineVersionArn",
            format!("arn:aws:states::{ACCOUNT}:stateMachine:region-rule:1"),
        ),
        (
            "an alias-qualified state machine ARN on a describe",
            "DescribeStateMachineAlias",
            "stateMachineAliasArn",
            format!("arn:aws:states::{ACCOUNT}:stateMachine:region-rule:PROD"),
        ),
        (
            "an alias-qualified state machine ARN on an update",
            "UpdateStateMachineAlias",
            "stateMachineAliasArn",
            format!("arn:aws:states::{ACCOUNT}:stateMachine:region-rule:PROD"),
        ),
        (
            // The rule is about the empty FIELD, so the partition it is written in makes
            // no difference: these are two more published AWS partitions.
            "a China-partition ARN with no region",
            "DescribeStateMachine",
            "stateMachineArn",
            format!("arn:aws-cn:states::{ACCOUNT}:stateMachine:region-rule"),
        ),
        (
            "a GovCloud-partition ARN with no region",
            "DeleteStateMachine",
            "stateMachineArn",
            format!("arn:aws-us-gov:states::{ACCOUNT}:stateMachine:region-rule"),
        ),
    ];

    for (case, operation, member, arn) in &cases {
        let stated = expect_refusal(
            &emulator,
            case,
            operation,
            member,
            arn,
            &empty_region_message(arn),
        )
        .await;
        // And the refusal is about the caller's value alone: the endpoint's own region is
        // nowhere in it.
        assert!(
            !stated.contains(REGION),
            "case {case:?} on {operation}.{member}: the refusal must not state the endpoint's \
             region, got {stated:?}"
        );
    }
}

/// The control BESIDE the rule: a region field that carries text is still compared with
/// the endpoint's, so an ARN of another region keeps the region-mismatch clause and an
/// ARN of the endpoint's own region is served.
#[tokio::test]
async fn a_region_that_is_present_is_still_matched_against_the_endpoint() {
    let emulator = Emulator::new();
    let machine = machine_with_versions(&emulator, "region-control", 1).await;

    for foreign in ["us-east-1", "eu-west-1", "ap-southeast-2", "us-gov-west-1"] {
        let arn = format!("arn:aws:states:{foreign}:{ACCOUNT}:stateMachine:region-control");
        let expected =
            format!("Invalid Arn: 'Expected the ARN {arn} to be within region ({REGION}).'");
        expect_refusal(
            &emulator,
            &format!("an ARN of {foreign}"),
            "DescribeStateMachine",
            "stateMachineArn",
            &arn,
            &expected,
        )
        .await;
    }

    let described = emulator
        .ok("DescribeStateMachine", &json!({ "stateMachineArn": &machine }))
        .await;
    assert_eq!(
        string(&described, "stateMachineArn"),
        machine,
        "the endpoint's own region must still be served, got {described:?}"
    );
}

// ---------------------------------------------------------------------------
// 2. Text that does not carry an ARN's fields
// ---------------------------------------------------------------------------

/// RULE: text that stops short of the fields an ARN is written in is refused with one
/// generic format clause naming the value, on every operation and every ARN member — the
/// refusal states nothing about which field was missing or how many a parser expected.
///
/// The rows span the number of fields the value does carry, the length of the field it
/// stops in (a region of 1, 12 and 200 characters, all inside `Arn`'s modelled 1..256
/// maximum) and the member the value sits in.
#[tokio::test]
async fn a_value_short_of_an_arns_fields_reports_one_format_clause() {
    let emulator = Emulator::new();

    // Values that carry this service's partition and service fields and then stop. A
    // long region field is the recorded shape of this class; 200 characters keeps the
    // whole value inside `Arn`'s modelled maximum, so the bound is not what answers.
    let long_region: String = std::iter::repeat_n('r', 200).collect();
    let values = [
        ("three fields", "arn:aws:states".to_string()),
        ("four fields", format!("arn:aws:states:{REGION}")),
        ("four fields, a one-character region", "arn:aws:states:r".to_string()),
        (
            "four fields, a 200-character region",
            format!("arn:aws:states:{long_region}"),
        ),
        (
            "five fields",
            format!("arn:aws:states:{REGION}:{ACCOUNT}"),
        ),
        (
            "five fields and a trailing colon-less account",
            format!("arn:aws:states:{REGION}:9"),
        ),
    ];

    // Every ARN member reached here is a member of an implemented operation, spanning the
    // resource kinds this service addresses.
    let members = [
        ("PublishStateMachineVersion", "stateMachineArn"),
        ("DescribeStateMachine", "stateMachineArn"),
        ("StopExecution", "executionArn"),
        ("DescribeExecution", "executionArn"),
        ("TagResource", "resourceArn"),
        ("UntagResource", "resourceArn"),
        ("DescribeMapRun", "mapRunArn"),
        ("DeleteStateMachineVersion", "stateMachineVersionArn"),
        ("DescribeStateMachineAlias", "stateMachineAliasArn"),
        ("UpdateStateMachineAlias", "stateMachineAliasArn"),
    ];

    for (case, value) in &values {
        for (operation, member) in members {
            expect_refusal(
                &emulator,
                case,
                operation,
                member,
                value,
                &invalid_format_message(value),
            )
            .await;
        }
    }
}

// ---------------------------------------------------------------------------
// 3. An ARN that names no alias, where an alias is addressed
// ---------------------------------------------------------------------------

/// RULE: a well-formed ARN of this service that does not name a state machine ALIAS is
/// refused, on every member that addresses an alias, with a plain sentence about the
/// reference the member wanted — and with no `Invalid Arn: '...'` envelope, which is the
/// envelope reserved for a diagnosis of an ARN's own shape. Which sentence it is, is the
/// calling operation's own.
///
/// The rows span the three operations that address an alias and the ways a well-formed
/// state machine ARN fails to name one: no qualifier at all, a Distributed Map label, a
/// VERSION qualifier, and a qualifier outside the alias-name rule.
#[tokio::test]
async fn an_arn_that_names_no_alias_reports_the_resource_sentence() {
    let emulator = Emulator::new();
    let machine = machine_with_versions(&emulator, "alias-wording", 1).await;
    create_alias(
        &emulator,
        "PROD",
        Some("the served alias"),
        &[route(&format!("{machine}:1"), 100)],
    )
    .await;
    let absent = format!("arn:aws:states:{REGION}:{ACCOUNT}:stateMachine:never-created");

    let arns = [
        ("a state machine's own ARN", machine.clone()),
        (
            "the ARN of a state machine that does not exist",
            absent.clone(),
        ),
        (
            "a Distributed Map labeled ARN",
            format!("{machine}/mapLabel:PROD"),
        ),
        ("a version-qualified ARN", format!("{machine}:1")),
        (
            "a qualifier outside the alias-name rule",
            format!("{machine}:PR OD"),
        ),
    ];

    for (case, arn) in &arns {
        for (operation, member) in [
            ("DescribeStateMachineAlias", "stateMachineAliasArn"),
            ("UpdateStateMachineAlias", "stateMachineAliasArn"),
            ("DeleteStateMachineAlias", "stateMachineAliasArn"),
        ] {
            let expected = match operation {
                "UpdateStateMachineAlias" => not_an_alias_message(arn),
                _ => missing_alias_qualifier_message(arn),
            };
            let stated =
                expect_refusal(&emulator, case, operation, member, arn, &expected).await;
            assert!(
                !stated.starts_with("Invalid Arn: '"),
                "case {case:?} on {operation}.{member}: this class carries no ARN-diagnosis \
                 envelope, got {stated:?}"
            );
        }
    }

    // The control: the alias ARN that DOES name an alias is still served, so the sentence
    // above is about the ARN the request carried and not about the operation.
    let served = emulator
        .ok(
            "DescribeStateMachineAlias",
            &json!({ "stateMachineAliasArn": format!("{machine}:PROD") }),
        )
        .await;
    assert_eq!(
        string(&served, "name"),
        "PROD",
        "the well-formed alias ARN must still be served, got {served:?}"
    );

    // And the control from the OTHER qualified form: an unqualified ARN where a VERSION
    // is addressed keeps its own missing-qualifier sentence, which is a different
    // condition from naming no alias.
    let (status, body) = emulator
        .call(
            "DeleteStateMachineVersion",
            &json!({ "stateMachineVersionArn": &machine }),
        )
        .await;
    let code = error_code(&body);
    assert_eq!(
        (status, code.as_str()),
        (400, INVALID_ARN),
        "an unqualified ARN where a version is addressed must be {INVALID_ARN}, got {status} \
         {code} with body {body:?}"
    );
    let stated = message(&body);
    assert_eq!(
        stated,
        format!("Arn missing version qualifier: {machine}"),
        "the version member keeps its own sentence, got {stated:?}"
    );
}
