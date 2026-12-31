// SPDX-License-Identifier: CC0-1.0

//! WHICH refused values this endpoint quotes back and which it withholds, and which layer
//! answers a constraint broken inside a message template's ATTRIBUTES document — driven over
//! HTTP through the same router the production emulator mounts.
//!
//! The rules under test:
//!
//! * RULE 1 — a constraint clause about a member carrying a message template's own CONTENT
//!   (anything under `content.<channel>`), or about the CHECKSUM computed over that content
//!   (`messageTemplateContentSha256`), names the member path and the requirement and states NO
//!   value: the content is the message text its caller wrote, and no part of it travels back in
//!   a refusal. Every OTHER member keeps the value half an AWS constraint clause quotes, which
//!   the rows assert on a member of the SAME operation sitting outside that document.
//! * RULE 2 — a value in a message-template ATTRIBUTES document outside the `@length` maximum
//!   its attribute shape declares is refused by the operation's own modelled
//!   `ValidationException` carrying AWS's constraint-violation sentence — the violation count,
//!   the member path the value sat at and the requirement it broke, and no value, those members
//!   being `@sensitive` — and not by the fixed sentence of the layer ahead of the handlers. The
//!   bound belongs to the attribute shape, so the rule holds wherever such a document travels:
//!   the create, the update and the render all carry one.
//!
//! The rows differ along what each rule generalises over: the channel branch the content was
//! written under (email, push, SMS), the member's depth (the branch itself, a structure inside
//! it, a list element inside that), WHICH element of a list carried the value, the constraint
//! class broken (a `@pattern`, a `@length` maximum, a `@length` minimum), the operation (the
//! template create, the version create, the update, the render), and which document the value
//! sat in (the content tree, the attributes tree, neither).
//!
//! Every bound, pattern and member path below is read off the model, with the `smithy_query`
//! call that reads it named beside it; nothing here is a value copied out of one recorded run.
//! The harness — the router, the signed call and the two error codes — is
//! `tests/all/body_schema_refusal.rs`'s.

use serde_json::{json, Value};

use super::body_schema_refusal::{call, router, BAD_REQUEST, ID, INVALID_REQUEST_BODY, VALIDATION};

/// The published bounds and expressions of the members these rows sit on
/// (`smithy_query(query="shape",shape="EmailHeaderKey,MessageTemplateContentSha256,NonEmptyUnlimitedString,MessageTemplateAttributeValue,Description")`):
/// an email header's `name` is `len 1..126` with pattern `^[!-9;-@A-~]+$`, the content checksum
/// `len 1..64` with pattern `^[a-zA-Z0-9]+$`, a push or SMS content member `len 1..` and
/// `@sensitive`, an attribute value `len 1..32767` and `@sensitive`, and a `description`
/// `len 1..255` with pattern `^[a-zA-Z0-9\s_.,-]+`.
///
/// The expressions are written as this endpoint PUBLISHES them: an expression anchored at both
/// ends describes the whole value, so the anchors are the model's own framing and are dropped,
/// while a single anchor is part of the expression and is quoted as the model writes it
/// (`service_common::validation::unanchored`).
const HEADER_NAME_MAX: usize = 126;
const HEADER_NAME_PUBLISHED_PATTERN: &str = "[!-9;-@A-~]+";
const CHECKSUM_PUBLISHED_PATTERN: &str = "[a-zA-Z0-9]+";
const CONTENT_MEMBER_MIN: usize = 1;
const ATTRIBUTE_VALUE_MAX: usize = 32767;
const DESCRIPTION_PUBLISHED_PATTERN: &str = r"^[a-zA-Z0-9\s_.,-]+";

/// A `channelSubtype` for each content branch a row writes
/// (`smithy_query(query="shape",shape="ChannelSubtype")`), since the create holds the two to
/// one another.
const CHANNEL_EMAIL: &str = "EMAIL";
const CHANNEL_PUSH: &str = "PUSH";

/// A run of `len` characters every expression these members declare admits, so a row's only
/// fault is the bound it was built to break.
fn filler(character: char, len: usize) -> String {
    std::iter::repeat_n(character, len).collect()
}

/// AWS's envelope over one clause that states no value: the count, the member path and the
/// requirement.
fn valueless(member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         {requirement}"
    )
}

/// AWS's envelope over one clause that QUOTES the value the request carried.
fn quoting(value: &str, member: &str, requirement: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{member}' failed to satisfy \
         constraint: {requirement}"
    )
}

/// The requirement half for a value outside a `@pattern`, as this endpoint quotes an
/// expression: without the whole-value anchors the model wraps it in.
fn must_match(pattern: &str) -> String {
    format!("Member must satisfy regular expression pattern: {pattern}")
}

/// The requirement half for a value past a `@length` maximum.
fn at_most(bound: usize) -> String {
    format!("Member must have length less than or equal to {bound}")
}

/// The requirement half for a value under a `@length` minimum.
fn at_least(bound: usize) -> String {
    format!("Member must have length greater than or equal to {bound}")
}

/// The route a message-template create travels on.
fn template_uri() -> String {
    format!("/knowledgeBases/{ID}/messageTemplates")
}

/// An EMAIL content carrying `headers`, each a `name`/`value` pair, beside a body every bound
/// admits.
fn email_content(headers: Vec<Value>) -> Value {
    json!({
        "email": {
            "body": {"plainText": {"content": "hello"}},
            "headers": headers,
        }
    })
}

/// One email header.
fn header(name: &str, value: &str) -> Value {
    json!({ "name": name, "value": value })
}

/// RULE 1: a clause about a member inside a message template's content document, or about the
/// checksum over it, names the member and the requirement and quotes nothing — while a member
/// of the same operation OUTSIDE that document keeps the value half.
#[tokio::test]
async fn a_message_template_contents_refused_value_is_never_quoted_back() {
    let router = router();

    let colon_name = "List:Unsubscribe";
    let long_name = filler('h', HEADER_NAME_MAX + 1);
    let checksum = "abc_123";

    // (case, the request's uri, its body, the message the refusal must carry, the text no part
    // of the answer may contain)
    let rows: Vec<(&str, String, Value, String, Option<String>)> = vec![
        (
            "an email header name carrying a character its pattern excludes",
            template_uri(),
            json!({
                "name": "withheld-email-header",
                "channelSubtype": CHANNEL_EMAIL,
                "content": email_content(vec![header(colon_name, "mailto:a@example.com")]),
            }),
            valueless(
                "content.email.headers.1.member.name",
                &must_match(HEADER_NAME_PUBLISHED_PATTERN),
            ),
            Some(colon_name.to_string()),
        ),
        (
            "the same fault in the SECOND header, after one every bound admits",
            template_uri(),
            json!({
                "name": "withheld-email-header-second",
                "channelSubtype": CHANNEL_EMAIL,
                "content": email_content(vec![
                    header("List-Unsubscribe", "mailto:a@example.com"),
                    header(colon_name, "mailto:b@example.com"),
                ]),
            }),
            valueless(
                "content.email.headers.2.member.name",
                &must_match(HEADER_NAME_PUBLISHED_PATTERN),
            ),
            Some(colon_name.to_string()),
        ),
        (
            "an email header name past its own @length maximum",
            template_uri(),
            json!({
                "name": "withheld-email-header-length",
                "channelSubtype": CHANNEL_EMAIL,
                "content": email_content(vec![header(&long_name, "mailto:a@example.com")]),
            }),
            valueless(
                "content.email.headers.1.member.name",
                &at_most(HEADER_NAME_MAX),
            ),
            Some(long_name.clone()),
        ),
        (
            "an empty push icon URL, one union and two structures deep",
            template_uri(),
            json!({
                "name": "withheld-push-icon",
                "channelSubtype": CHANNEL_PUSH,
                "content": {"push": {"adm": {"imageIconUrl": ""}}},
            }),
            valueless(
                "content.push.adm.imageIconUrl",
                &at_least(CONTENT_MEMBER_MIN),
            ),
            None,
        ),
        (
            "the small icon URL of ANOTHER notification service's structure in the same branch",
            template_uri(),
            json!({
                "name": "withheld-push-small-icon",
                "channelSubtype": CHANNEL_PUSH,
                "content": {"push": {"fcm": {"smallImageIconUrl": ""}}},
            }),
            valueless(
                "content.push.fcm.smallImageIconUrl",
                &at_least(CONTENT_MEMBER_MIN),
            ),
            None,
        ),
        (
            "the checksum of that content, on the version create",
            format!("/knowledgeBases/{ID}/messageTemplates/{ID}/versions"),
            json!({ "messageTemplateContentSha256": checksum }),
            valueless(
                "messageTemplateContentSha256",
                &must_match(CHECKSUM_PUBLISHED_PATTERN),
            ),
            Some(checksum.to_string()),
        ),
    ];

    for (case, uri, body, expected, withheld) in rows {
        let (status, code, message, parsed) = call(&router, "POST", &uri, Some(&body)).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {status} {code:?} ({parsed})"
        );
        assert_eq!(
            message, expected,
            "case {case:?}: expected the clause naming the member and no value, got {message:?}"
        );
        if let Some(withheld) = withheld {
            assert!(
                !parsed.to_string().contains(&withheld),
                "case {case:?}: no part of the answer may carry the refused value, got {parsed}"
            );
        }
    }
}

/// RULE 1, the other half: a member of the SAME operation outside the content document keeps
/// the value half an AWS constraint clause quotes.
#[tokio::test]
async fn a_member_outside_that_document_still_quotes_its_refused_value() {
    let router = router();

    // (case, the uri, the body, the member the clause names, the value it quotes, the
    // requirement it states)
    let rows: Vec<(&str, String, Value, &str, String, String)> = vec![
        (
            "the message-template create's own description, outside its pattern",
            template_uri(),
            json!({
                "name": "quoted-description",
                "channelSubtype": CHANNEL_EMAIL,
                "content": email_content(Vec::new()),
                "description": "@@@",
            }),
            "description",
            "@@@".to_string(),
            must_match(DESCRIPTION_PUBLISHED_PATTERN),
        ),
        (
            "an assistant's name outside the same expression, on another operation",
            "/assistants".to_string(),
            json!({ "name": "!not a name", "type": "AGENT" }),
            "name",
            "!not a name".to_string(),
            must_match(DESCRIPTION_PUBLISHED_PATTERN),
        ),
    ];

    for (case, uri, body, member, value, requirement) in rows {
        let (status, code, message, parsed) = call(&router, "POST", &uri, Some(&body)).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {status} {code:?} ({parsed})"
        );
        assert_eq!(
            message,
            quoting(&value, member, &requirement),
            "case {case:?}: expected the clause to quote the value it refused, got {message:?}"
        );
    }
}

/// RULE 2: an attribute value past the maximum its shape declares is the operation's own
/// modelled refusal naming the member path, on EVERY operation carrying such a document —
/// while a token outside an enumerated type's value set stays the fixed sentence of the layer
/// ahead of them.
#[tokio::test]
async fn an_attribute_past_its_maximum_is_the_operations_own_refusal_on_every_write() {
    let router = router();

    let over_long = filler('a', ATTRIBUTE_VALUE_MAX + 1);
    let template = format!("/knowledgeBases/{ID}/messageTemplates/{ID}");

    // (case, the uri, the body, the member path the clause names)
    let rows: Vec<(&str, String, Value, &str)> = vec![
        (
            "the create's defaultAttributes",
            template_uri(),
            json!({
                "name": "attribute-maximum-create",
                "channelSubtype": CHANNEL_EMAIL,
                "content": email_content(Vec::new()),
                "defaultAttributes": {
                    "customerProfileAttributes": {"birthDate": over_long.as_str()}
                },
            }),
            "defaultAttributes.customerProfileAttributes.birthDate",
        ),
        (
            "the update's defaultAttributes, on the same document shape",
            template.clone(),
            json!({
                "defaultAttributes": {
                    "customerProfileAttributes": {"firstName": over_long.as_str()}
                },
            }),
            "defaultAttributes.customerProfileAttributes.firstName",
        ),
        (
            "the render's own attributes",
            format!("{template}/render"),
            json!({
                "attributes": {"customerProfileAttributes": {"birthDate": over_long.as_str()}},
            }),
            "attributes.customerProfileAttributes.birthDate",
        ),
        (
            "a system attribute of the render, one member shallower",
            format!("{template}/render"),
            json!({ "attributes": {"systemAttributes": {"name": over_long.as_str()}} }),
            "attributes.systemAttributes.name",
        ),
    ];

    for (case, uri, body, member) in rows {
        let (status, code, message, parsed) = call(&router, "POST", &uri, Some(&body)).await;
        assert_eq!(
            (status, code.as_str()),
            (400, VALIDATION),
            "case {case:?}: expected HTTP 400 {VALIDATION:?}, got {status} {code:?} ({parsed})"
        );
        assert_eq!(
            message,
            valueless(member, &at_most(ATTRIBUTE_VALUE_MAX)),
            "case {case:?}: expected the clause naming the member and no value, got {message:?}"
        );
        assert!(
            !parsed.to_string().contains("aaa"),
            "case {case:?}: the value of a @sensitive member reaches no part of the answer, got \
             {parsed}"
        );
    }

    // The other half: the enumerated class of the same operations is still the body layer's.
    let (status, code, message, parsed) = call(
        &router,
        "POST",
        &template_uri(),
        Some(&json!({
            "name": "attribute-maximum-channel",
            "channelSubtype": "TELEPATHY",
            "content": email_content(Vec::new()),
        })),
    )
    .await;
    assert_eq!(
        (status, code.as_str(), message.as_str()),
        (400, BAD_REQUEST, INVALID_REQUEST_BODY),
        "case \"a channelSubtype outside ChannelSubtype\": expected the body layer's refusal, \
         got {status} {code:?} ({parsed})"
    );
}
