// SPDX-License-Identifier: CC0-1.0

//! What a constraint refusal of this service QUOTES, and when a session's own value checks are
//! answered.
//!
//! Every call goes over the wire through the shared [`crate::wire`] harness, so what is asserted
//! is HTTP behaviour and not a direct call into a handler.
//!
//! # The rules under test
//!
//! 1. A value past a member's modelled `@length` maximum is refused with HTTP 400
//!    `ValidationException`, whose `message` carries AWS's validation envelope over the one
//!    clause that fired: the value the REQUEST carried, in full and however long it was, the
//!    lowerCamel path of the member it was sent at, and that member's OWN maximum. The rows span
//!    what the rule generalises over — which operation read the request, which member carried the
//!    value, how large that member's maximum is, and how far past the maximum (and past the
//!    byte-bounded rendering the framework's own constraint walk writes) the value went.
//!
//! 2. A session create states the refusals that read nothing but the request — the `GlueVersion`
//!    restriction the model carries — BEFORE it resolves the role the session would be
//!    provisioned as, and words that refusal as the service does: the version that was asked for
//!    named inside a fixed sentence. A role the account's IAM says Glue cannot assume is still
//!    refused for the role when the rest of the request is well formed, so this is about
//!    precedence rather than about the role check having gone away.

use serde_json::{json, Value};

use crate::crawler_role_trust::{emulator_with_iam, glue_trust, seed_role, trust};
use crate::wire::{call, constraint_message, emulator, error_code, error_message, ok};

/// A `Role` every row that is not about the role itself names: an ARN inside
/// `OrchestrationRoleArn`'s own expression, so no row is refused for a second member.
const ROLE: &str = "arn:aws:iam::000000000000:role/quoted-value-role";

/// The ceiling the framework's own constraint walk renders a clause's value up to
/// (`MAX_ECHOED_VALUE` in `vendor/smithy-schema-server/src/constraints.rs`): a longer value was
/// stored on the violation already cut to a prefix plus `... [<n> bytes]`, which is the text this
/// rule replaces with the caller's own bytes. Named here so the table can carry a value on each
/// side of it.
const FRAMEWORK_ECHO_CEILING: usize = 256;

/// The refusal a value past `maximum` at `member` must carry: AWS's validation envelope over the
/// one clause that fired, quoting the value as the request sent it.
fn expected_clause(value: &str, member: &str, maximum: usize) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy constraint: \
         Member must have length less than or equal to {maximum}"
    )
}

/// A value of `length` bytes built from `filler`, so a row states the length it means rather
/// than a literal.
fn value_of(length: usize, filler: char) -> String {
    filler.to_string().repeat(length)
}

// ---------------------------------------------------------------------------
// The value a constraint clause quotes
// ---------------------------------------------------------------------------

/// A value past a member's modelled maximum is refused with the clause quoting that value whole,
/// at the member's own path and against the member's own maximum.
///
/// The rows differ along the operation, the member, the member's maximum and how far past the
/// maximum — and past [`FRAMEWORK_ECHO_CEILING`] — the value reaches: one row sits exactly at
/// that ceiling, one a single byte past it, and one past the 16 KiB a clause of a service that
/// states no ceiling of its own may quote.
#[tokio::test]
async fn a_length_refusal_quotes_the_value_the_request_carried() {
    let router = emulator();

    // (case, operation, the member path a clause names, the member's modelled maximum, the
    // value the request carries, the rest of the request)
    let rows: Vec<(&str, &str, &str, usize, String, Value)> = vec![
        (
            // `NameString`, len 1..255 (`smithy_query operation=CreateWorkflow`): a value at
            // the framework's own echo ceiling, which that walk still renders in full.
            "a workflow name exactly at the framework's echo ceiling",
            "CreateWorkflow",
            "name",
            255,
            value_of(FRAMEWORK_ECHO_CEILING, 'w'),
            json!({}),
        ),
        (
            // The same member one byte further on, which that walk elides.
            "a workflow name one byte past the framework's echo ceiling",
            "CreateWorkflow",
            "name",
            255,
            value_of(FRAMEWORK_ECHO_CEILING + 1, 'w'),
            json!({}),
        ),
        (
            // `DescriptionString`, len 0..2048 (`smithy_query operation=CreateCrawler`).
            "a crawler description one character past its maximum",
            "CreateCrawler",
            "description",
            2048,
            value_of(2049, 'c'),
            json!({
                "Name": "quoted_value_crawler",
                "Role": ROLE,
                "Targets": { "S3Targets": [ { "Path": "s3://quoted-value/bucket/" } ] },
            }),
        ),
        (
            // The same shape on another operation, with a value well past the maximum rather
            // than one character past it.
            "a job description far past its maximum",
            "CreateJob",
            "description",
            2048,
            value_of(5000, 'j'),
            json!({
                "Name": "quoted_value_job",
                "Role": ROLE,
                "Command": { "Name": "glueetl" },
            }),
        ),
        (
            // The same shape again, on the operation whose other members are a session's.
            "a session description past its maximum",
            "CreateSession",
            "description",
            2048,
            value_of(3000, 's'),
            json!({
                "Id": "quoted_value_session",
                "Role": ROLE,
                "Command": { "Name": "glueetl" },
            }),
        ),
        (
            // `WorkflowDescriptionString`, len 0..120000
            // (`smithy_query(query="shape",shape="WorkflowDescriptionString")`): a maximum far
            // above the other descriptions', so the clause states 120000 and quotes a value no
            // flat 16 KiB ceiling could carry.
            "a workflow description one character past its own, much larger maximum",
            "CreateWorkflow",
            "description",
            120_000,
            value_of(120_001, 'o'),
            json!({ "Name": "quoted_value_workflow" }),
        ),
        (
            // `GlueResourceArn`, len 1..10240 with the expression `^arn:aws(…)?:glue:`
            // (`smithy_query operation=GetResourcePolicy`), so the value opens with that prefix
            // and breaks the length alone.
            "a resource policy ARN one character past its maximum",
            "GetResourcePolicy",
            "resourceArn",
            10_240,
            format!("arn:aws:glue:{}", value_of(10_241 - "arn:aws:glue:".len(), 'r')),
            json!({}),
        ),
    ];

    for (case, operation, member, maximum, value, rest) in &rows {
        let mut body = rest.clone();
        body[name_of(member)] = json!(value);
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            status, 400,
            "case {case}: a value past the member's maximum must be refused, got {status} with \
             the body's own wording {:?}",
            constraint_message(&response)
        );
        assert!(
            error_code(&response).ends_with("ValidationException"),
            "case {case}: expected ValidationException, got {:?}",
            error_code(&response)
        );
        assert_eq!(
            constraint_message(&response),
            expected_clause(value, member, *maximum),
            "case {case}: expected the clause to quote the submitted value whole, got {:?}",
            constraint_message(&response)
        );
    }
}

/// The wire member name a clause's lowerCamel member path is sent under: this protocol's
/// requests spell the member as the model declares it (upper camel), and a clause names it in
/// lower camel.
fn name_of(member_path: &str) -> String {
    let mut characters = member_path.chars();
    match characters.next() {
        Some(first) => first.to_uppercase().collect::<String>() + characters.as_str(),
        None => String::new(),
    }
}

/// A value the member's maximum admits is NOT refused for that member, so the rows above are
/// about the bound and not about the member being rejected whatever it carries.
///
/// The rows differ along the member and the length: each sits exactly at its own maximum.
#[tokio::test]
async fn a_value_at_the_members_maximum_is_not_refused_for_its_length() {
    let router = emulator();

    // (case, operation, the member, the value at that member's maximum, the rest of the request)
    let rows: Vec<(&str, &str, &str, String, Value)> = vec![
        (
            "a crawler description exactly at its maximum",
            "CreateCrawler",
            "Description",
            value_of(2048, 'c'),
            json!({
                "Name": "at_bound_crawler",
                "Role": ROLE,
                "Targets": { "S3Targets": [ { "Path": "s3://quoted-value/bucket/" } ] },
            }),
        ),
        (
            "a workflow description exactly at its much larger maximum",
            "CreateWorkflow",
            "Description",
            value_of(120_000, 'o'),
            json!({ "Name": "at_bound_workflow" }),
        ),
        (
            "a workflow name exactly at its maximum",
            "CreateWorkflow",
            "Name",
            value_of(255, 'w'),
            json!({}),
        ),
    ];

    for (case, operation, member, value, rest) in &rows {
        let mut body = rest.clone();
        body[*member] = json!(value);
        let (status, response) = call(&router, operation, &body).await;
        assert_eq!(
            status, 200,
            "case {case}: a value at the maximum must be accepted, got {status} with {response}"
        );
    }
}

// ---------------------------------------------------------------------------
// What a session create judges before it resolves the role
// ---------------------------------------------------------------------------

/// A session create answers the `GlueVersion` restriction — a check that reads nothing but the
/// request — before it resolves the role the session would run as, and words it by naming the
/// version that was asked for.
///
/// The rows differ along the version the request names and whether the role it names can be
/// assumed, which is the pair the precedence is about.
#[tokio::test]
async fn a_session_states_its_glue_version_refusal_before_resolving_the_role() {
    let (router, engine) = emulator_with_iam();
    let assumable = seed_role(&engine, "session-order-glue-role", Some(glue_trust()));
    let unassumable = seed_role(
        &engine,
        "session-order-ec2-role",
        Some(trust("Allow", "ec2.amazonaws.com", "sts:AssumeRole")),
    );

    // (case, the GlueVersion the request names, whether the role it names is assumable)
    let rows: &[(&str, &str, bool)] = &[
        ("the floor itself, with a role Glue cannot assume", "2.0", false),
        ("a version below the floor, with a role Glue cannot assume", "1.0", false),
        ("the floor itself, with a role Glue can assume", "2.0", true),
        ("a version below the floor, with a role Glue can assume", "1.0", true),
    ];

    for (index, (case, glue_version, assumable_role)) in rows.iter().enumerate() {
        let role = if *assumable_role {
            &assumable
        } else {
            &unassumable
        };
        let (status, body) = call(
            &router,
            "CreateSession",
            &json!({
                "Id": format!("session_order_{index}"),
                "Role": role,
                "Command": { "Name": "glueetl" },
                "GlueVersion": glue_version,
            }),
        )
        .await;
        assert_eq!(
            status, 400,
            "case {case}: a version at or below the floor must be refused, got {status} with {body}"
        );
        assert!(
            error_code(&body).ends_with("InvalidInputException"),
            "case {case}: expected InvalidInputException, got {:?}",
            error_code(&body)
        );
        assert_eq!(
            error_message(&body),
            format!("Glue version {glue_version} is not supported."),
            "case {case}: expected the refusal to name the version asked for, got {:?}",
            error_message(&body)
        );
    }

    // The role check has not gone away: the same create with a version that clears the floor is
    // refused for the role Glue cannot assume, and the role's own sentence names it.
    let (status, body) = call(
        &router,
        "CreateSession",
        &json!({
            "Id": "session_order_role",
            "Role": &unassumable,
            "Command": { "Name": "glueetl" },
            "GlueVersion": "3.0",
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "a role Glue cannot assume must still be refused, got {status} with {body}"
    );
    let stated = error_message(&body);
    assert!(
        stated.contains(&unassumable),
        "the role refusal must name the role the request sent, got {stated:?}"
    );
    assert!(
        !stated.contains("is not supported"),
        "a version that clears the floor must not be refused as unsupported, got {stated:?}"
    );

    // And a create that is well formed in both is served, so neither check refuses everything.
    let created = ok(
        &router,
        "CreateSession",
        &json!({
            "Id": "session_order_ok",
            "Role": &assumable,
            "Command": { "Name": "glueetl" },
            "GlueVersion": "3.0",
        }),
    )
    .await;
    assert_eq!(
        created["Session"]["GlueVersion"].as_str(),
        Some("3.0"),
        "the stored session must report the version it was created with, got {created}"
    );
}
