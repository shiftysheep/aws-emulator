// SPDX-License-Identifier: CC0-1.0

//! The expression a refusal of a pool's SMS MESSAGE TEMPLATE quotes, over the wire (`POST /`
//! with `X-Amz-Target: AWSCognitoIdentityProviderService.<Op>`).
//!
//! RULE under test: every member carrying a pool's SMS message template targets
//! `SmsVerificationMessageType` (`@length` 6..140, `@pattern` `\{####\}`;
//! `smithy_query(query="shape",shape="SmsVerificationMessageType")`), and a clause about one
//! quotes the expression Amazon Cognito's own validation layer holds such a template to — the
//! code placeholder with the newline-spanning run written either side of it — rather than the
//! bare placeholder the model declares. That is the same class this endpoint states for the
//! pool's invite-message template, so one grammar is advertised for every message template of a
//! pool. Everything else about the refusal is unchanged: the counted envelope, the member path,
//! the value the request carried and the `@length` clauses beside it.
//!
//! The rendering follows the SHAPE, so the rows span the members that target it (the pool's two
//! message members, the one inside its verification template and the one inside its SMS MFA
//! configuration) across the operations that write them, the number of rules one value breaks
//! (the floor and the expression, the expression alone, the expression and the ceiling), and the
//! bounds of the declared length either side. The pool's EMAIL template is the control: its own
//! shape declares its own text, and its clause still states that one.
//!
//! A template the class admits is accepted, placeholder on a line of its own included, so the
//! rows are about the VALUE rather than a blanket refusal of the member.
//!
//! The harness is the one `error_wire.rs` builds for this service, reached through the test
//! crate root rather than copied.

use serde_json::{json, Value};

use super::error_wire::{call, error_code, ok, router, UNMINTED_POOL};

/// The class a request this endpoint reads as malformed is refused with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The status this endpoint answers a refusal of the caller with.
const REFUSED: u16 = 400;

/// The expression Amazon Cognito publishes for a pool's SMS message template, as a clause quotes
/// one.
const SMS_MESSAGE_EXPRESSION: &str = r"(?s).*\{####\}(?s).*";

/// The expression `EmailVerificationMessageType` declares, as a clause quotes one: the modelled
/// text without the whole-value anchors
/// (`smithy_query(query="shape",shape="EmailVerificationMessageType")`).
const EMAIL_MESSAGE_EXPRESSION: &str =
    r"[\p{L}\p{M}\p{S}\p{N}\p{P}\s*]*\{####\}[\p{L}\p{M}\p{S}\p{N}\p{P}\s*]*";

/// The `message` of an error body, under either casing the protocol admits.
fn message(payload: &Value) -> &str {
    payload
        .get("message")
        .or_else(|| payload.get("Message"))
        .and_then(Value::as_str)
        .unwrap_or("<no message>")
}

/// The envelope this endpoint states `clauses` in: the count it announces, and the clauses
/// joined the way it joins them.
fn validation_errors(clauses: &[String]) -> String {
    match clauses {
        [one] => format!("1 validation error detected: {one}"),
        many => format!(
            "{} validation errors detected: {}",
            many.len(),
            many.join("; ")
        ),
    }
}

/// The clause a refused member earns: the value the request carried, the member, the
/// requirement.
fn clause(value: &str, path: &str, requirement: &str) -> String {
    format!("Value '{value}' at '{path}' failed to satisfy constraint: {requirement}")
}

/// The requirement half of a `@pattern` clause.
fn must_match(expression: &str) -> String {
    format!("Member must satisfy regular expression pattern: {expression}")
}

/// RULE: a clause about a pool's SMS message template quotes the published class, whichever
/// member carried the template and whichever operation was called.
#[tokio::test]
async fn every_sms_message_member_states_the_published_expression() {
    let router = router();

    // A template past the declared maximum of 140, carrying no placeholder.
    let over_long = "code ".repeat(29);
    assert!(
        over_long.chars().count() > 140,
        "the over-long row must really pass the declared maximum, got {}",
        over_long.chars().count()
    );

    // (case, operation, body, the clauses the refusal states, in the order it states them)
    let rows: Vec<(&str, &str, Value, Vec<String>)> = vec![
        (
            "the pool's SMS authentication message, under its floor and carrying no placeholder",
            "CreateUserPool",
            json!({ "PoolName": "sms-expression", "SmsAuthenticationMessage": "{###}" }),
            vec![
                clause(
                    "{###}",
                    "smsAuthenticationMessage",
                    "Member must have length greater than or equal to 6",
                ),
                clause(
                    "{###}",
                    "smsAuthenticationMessage",
                    &must_match(SMS_MESSAGE_EXPRESSION),
                ),
            ],
        ),
        (
            "the pool's SMS verification message, long enough and carrying no placeholder",
            "CreateUserPool",
            json!({ "PoolName": "sms-expression", "SmsVerificationMessage": "Your code is here" }),
            vec![clause(
                "Your code is here",
                "smsVerificationMessage",
                &must_match(SMS_MESSAGE_EXPRESSION),
            )],
        ),
        (
            "the SMS template inside the pool's verification-message template",
            "CreateUserPool",
            json!({
                "PoolName": "sms-expression",
                "VerificationMessageTemplate": { "SmsMessage": "Sign in now" },
            }),
            vec![clause(
                "Sign in now",
                "verificationMessageTemplate.smsMessage",
                &must_match(SMS_MESSAGE_EXPRESSION),
            )],
        ),
        (
            "the same member on the UPDATE of a pool, under its floor",
            "UpdateUserPool",
            json!({ "UserPoolId": UNMINTED_POOL, "SmsVerificationMessage": "nope" }),
            vec![
                clause(
                    "nope",
                    "smsVerificationMessage",
                    "Member must have length greater than or equal to 6",
                ),
                clause(
                    "nope",
                    "smsVerificationMessage",
                    &must_match(SMS_MESSAGE_EXPRESSION),
                ),
            ],
        ),
        (
            "the message inside a pool's SMS MFA configuration",
            "SetUserPoolMfaConfig",
            json!({
                "UserPoolId": UNMINTED_POOL,
                "SmsMfaConfiguration": { "SmsAuthenticationMessage": "Sign in with the code" },
            }),
            vec![clause(
                "Sign in with the code",
                "smsMfaConfiguration.smsAuthenticationMessage",
                &must_match(SMS_MESSAGE_EXPRESSION),
            )],
        ),
        (
            "a template at the declared maximum, carrying no placeholder",
            "CreateUserPool",
            json!({
                "PoolName": "sms-expression",
                "SmsAuthenticationMessage": "c".repeat(140),
            }),
            vec![clause(
                &"c".repeat(140),
                "smsAuthenticationMessage",
                &must_match(SMS_MESSAGE_EXPRESSION),
            )],
        ),
        (
            "the pool's EMAIL template, whose own shape declares its own text",
            "CreateUserPool",
            json!({
                "PoolName": "sms-expression",
                "VerificationMessageTemplate": { "EmailMessage": "No placeholder here" },
            }),
            vec![clause(
                "No placeholder here",
                "verificationMessageTemplate.emailMessage",
                &must_match(EMAIL_MESSAGE_EXPRESSION),
            )],
        ),
    ];

    for (case, operation, body, clauses) in &rows {
        let answered = call(&router, operation, body).await;
        let expected = validation_errors(clauses);
        assert_eq!(
            (
                answered.status,
                error_code(&answered.payload),
                message(&answered.payload)
            ),
            (REFUSED, INVALID_PARAMETER, expected.as_str()),
            "case {case:?}: expected HTTP {REFUSED} {INVALID_PARAMETER} {expected:?}, got {} with \
             {}",
            answered.status,
            answered.payload
        );
    }

    // One row for the far bound of the same member, which states the ceiling beside the
    // expression: the rendering is about the EXPRESSION clause alone and leaves every other
    // requirement where it was.
    let answered = call(
        &router,
        "CreateUserPool",
        &json!({ "PoolName": "sms-expression", "SmsAuthenticationMessage": &over_long }),
    )
    .await;
    let stated = message(&answered.payload).to_string();
    assert!(
        stated.contains(&must_match(SMS_MESSAGE_EXPRESSION))
            && stated.contains("Member must have length less than or equal to 140"),
        "case {:?}: expected both the published expression and the ceiling, got {stated:?}",
        "a template past the declared maximum, carrying no placeholder"
    );
}

/// The rule's other side: a template the published class ADMITS is accepted and stored, so the
/// refusals above are decisions about the value rather than about the member.
#[tokio::test]
async fn a_template_carrying_the_placeholder_is_accepted() {
    let router = router();

    // (case, the template submitted) — the placeholder alone, with prose around it, and on a
    // line of its own, which the newline-spanning run admits.
    for (case, template) in [
        ("the placeholder alone", "{####}"),
        ("the placeholder with prose around it", "Your code is {####}."),
        (
            "the placeholder on a line of its own",
            "Your code is\n{####}\nSign in soon.",
        ),
    ] {
        let created = ok(
            &router,
            "CreateUserPool",
            &json!({ "PoolName": "sms-accepted", "SmsAuthenticationMessage": template }),
        )
        .await;
        let user_pool_id = created["UserPool"]["Id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: a minted pool id, got {created}"))
            .to_string();
        let read = ok(
            &router,
            "DescribeUserPool",
            &json!({ "UserPoolId": &user_pool_id }),
        )
        .await;
        assert_eq!(
            read["UserPool"]["SmsAuthenticationMessage"],
            json!(template),
            "case {case:?}: expected the stored template to read back, got {read}"
        );
    }
}
