// SPDX-License-Identifier: CC0-1.0

//! What a pipe's `Description` is worth storing, end to end over the wire.
//!
//! `PipeDescription` is `@length(min: 0, max: 512)`, so the EMPTY STRING is a value a
//! request may carry — and it is not a description: a pipe holds one or holds none, and the
//! empty string is how a caller says "none". Recorded behaviour: `Description=""` is stored
//! exactly as an omitted `Description` is, so the pipe reports NO `Description` member at
//! all for it, while any non-empty description is preserved byte for byte.
//!
//! Both writes that can set a description are covered, and the rows span what the rule
//! generalises over: absent, empty, whitespace (which is NOT empty), one character, unicode
//! text, and the longest `PipeDescription` allows. Every assertion goes through
//! `MultiServiceRouter::dispatch` — the one path a socket-served request takes — reusing the
//! harness `pipe_lifecycle` and `pipe_update` already own.
//!
//! A second rule about the same member is here: the `@pattern` `PipeDescription` declares is a
//! repetition of the atom that matches every character EXCEPT a line terminator, so a
//! description carrying one is no value that member admits and both writes refuse it.

use serde_json::{json, Value};

use crate::pipe_lifecycle::{create, describe, minimal_body, resting, router, PAST_SETTLE};
use crate::pipe_update::update;

const ROLE: &str = "arn:aws:iam::000000000000:role/pipes-role";
const SOURCE: &str = "arn:aws:sqs:us-west-2:000000000000:orders";
const TARGET: &str = "arn:aws:lambda:us-west-2:000000000000:function:handler";

/// `PipeDescription`'s published maximum. Source: the `PipeDescription` shape of
/// `smithy-model/com-amazonaws-pipes-pipes.json` (`@length(min: 0, max: 512)`).
const MAX_DESCRIPTION: usize = 512;

/// One row: the description a request carries, and what a read must report for it —
/// `Value::Null` for the member being absent.
struct Row {
    case: &'static str,
    /// `None` for a request that carries no `Description` member at all.
    sent: Option<String>,
    reported: Value,
}

fn rows() -> Vec<Row> {
    let longest = "d".repeat(MAX_DESCRIPTION);
    vec![
        Row {
            case: "absent",
            sent: None,
            reported: Value::Null,
        },
        Row {
            case: "empty",
            sent: Some(String::new()),
            reported: Value::Null,
        },
        Row {
            // Whitespace is not the empty string: it is a description, so it is kept.
            case: "one-space",
            sent: Some(" ".to_string()),
            reported: json!(" "),
        },
        Row {
            case: "one-character",
            sent: Some("d".to_string()),
            reported: json!("d"),
        },
        Row {
            case: "unicode",
            sent: Some("données — 日本語 ✅ 🚀".to_string()),
            reported: json!("données — 日本語 ✅ 🚀"),
        },
        Row {
            case: "longest-allowed",
            sent: Some(longest.clone()),
            reported: json!(longest),
        },
    ]
}

/// RULE: `CreatePipe` stores an empty `Description` exactly as an omitted one — the pipe
/// reports no `Description` at all — and stores every other description as sent.
#[tokio::test]
async fn create_pipe_stores_an_empty_description_as_no_description() {
    for (index, row) in rows().into_iter().enumerate() {
        let router = router();
        let name = format!("createdesc{index}");
        let mut body = minimal_body(SOURCE, TARGET);
        if let Some(sent) = &row.sent {
            body["Description"] = json!(sent);
        }
        let created = create(&router, &name, body).await;
        assert_eq!(
            created.status,
            200,
            "case {:?}: CreatePipe must succeed, got {created:?}",
            row.case
        );

        let described = describe(&router, &name).await;
        assert_eq!(
            described.member("Description"),
            &row.reported,
            "case {:?}: DescribePipe must report Description as {}, got {:?}",
            row.case,
            row.reported,
            described.member("Description")
        );
    }
}

/// Every line terminator the expression grammar AWS validates with names, each with the name a
/// case reads by. Source: the grammar's own LineTerminator production — a line feed, a carriage
/// return, a line separator and a paragraph separator — which is what an expression's `.`
/// matches none of.
const LINE_TERMINATORS: &[(&str, char)] = &[
    ("line-feed", '\n'),
    ("carriage-return", '\r'),
    ("line-separator", '\u{2028}'),
    ("paragraph-separator", '\u{2029}'),
];

/// Whitespace a reader might take for a line break and that grammar does NOT name: a value
/// carrying one of these stays on one line and is stored as sent.
const NOT_TERMINATORS: &[(&str, char)] = &[
    ("tab", '\t'),
    ("form-feed", '\u{000C}'),
    ("vertical-tab", '\u{000B}'),
    ("next-line", '\u{0085}'),
];

/// The clause a value its member's expression does not account for is refused with: the
/// front-door `@pattern` finding, quoting the expression the model declares and the value the
/// caller submitted. `PipeDescription`'s expression, written out here rather than read off the
/// crate (`smithy_query(query="shape",shape="PipeDescription")`).
fn pattern_clause(value: &str) -> String {
    format!("[ECMA 262 regex \"^.*$\" does not match input string \"{value}\"]")
}

/// The descriptions the rule refuses: each terminator that grammar names, in each place one can
/// sit in a value, paired with the name its case reads by.
fn refused_descriptions() -> Vec<(String, String)> {
    let mut refused = Vec::new();
    for (name, terminator) in LINE_TERMINATORS {
        for (place, value) in [
            ("in-the-middle", format!("orders{terminator}feed")),
            ("at-the-start", format!("{terminator}orders feed")),
            ("at-the-end", format!("orders feed{terminator}")),
            ("as-the-whole-value", terminator.to_string()),
            ("twice", format!("a{terminator}b{terminator}c")),
        ] {
            refused.push((format!("{name}-{place}"), value));
        }
    }
    refused
}

/// RULE: a `Description` is held to its member's modelled expression as the engine AWS
/// validates with reads it — the expression has to account for the WHOLE value, and its `.`
/// matches every character EXCEPT a line terminator — so a description carrying one is refused
/// 400 `ValidationException` quoting the expression and the value, and no pipe is written for
/// it.
///
/// The rows span what the rule generalises over: each terminator that grammar names, and each
/// place one can sit in a value (its start, its middle, its end, the whole value, a pair of
/// them).
#[tokio::test]
async fn create_pipe_refuses_a_description_carrying_a_line_terminator() {
    let router = router();
    for (index, (case, sent)) in refused_descriptions().into_iter().enumerate() {
        let name = format!("refuseddesc{index}");
        let mut body = minimal_body(SOURCE, TARGET);
        body["Description"] = json!(sent);
        let created = create(&router, &name, body).await;
        assert_eq!(
            (created.status, created.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: CreatePipe must refuse the description {sent:?}, got {created:?}"
        );
        assert_eq!(
            created.message(),
            pattern_clause(&sent),
            "case {case:?}: expected the pattern clause for {sent:?}, got {created:?}"
        );
        let described = describe(&router, &name).await;
        assert_eq!(
            described.status, 404,
            "case {case:?}: a refused CreatePipe must have stored no pipe, got {described:?}"
        );
    }
}

/// RULE: the same requirement on the OTHER write that carries a description — `UpdatePipe`
/// refuses one carrying a line terminator in the same words, and the description the pipe
/// already holds is left exactly as it was.
#[tokio::test]
async fn update_pipe_refuses_a_description_carrying_a_line_terminator() {
    let router = router();
    let name = "updaterefuseddesc";
    let mut body = minimal_body(SOURCE, TARGET);
    body["Description"] = json!("before");
    let created = create(&router, name, body).await;
    assert_eq!(
        created.status, 200,
        "the fixture pipe must be created, got {created:?}"
    );
    // The pipe has to be RESTING before an update, or the move already in flight answers the
    // modelled conflict instead; the condition is polled rather than a span waited out.
    resting(&router, name).await;

    for (case, sent) in refused_descriptions() {
        let updated = update(
            &router,
            name,
            json!({"RoleArn": ROLE, "Description": sent}),
        )
        .await;
        assert_eq!(
            (updated.status, updated.error_code.as_str()),
            (400, "ValidationException"),
            "case {case:?}: UpdatePipe must refuse the description {sent:?}, got {updated:?}"
        );
        assert_eq!(
            updated.message(),
            pattern_clause(&sent),
            "case {case:?}: expected the pattern clause for {sent:?}, got {updated:?}"
        );
        let described = describe(&router, name).await;
        assert_eq!(
            described.member("Description"),
            &json!("before"),
            "case {case:?}: a refused UpdatePipe must have left the stored description, got \
             {described:?}"
        );
    }
}

/// RULE: the converse — whitespace that is no line terminator keeps the value on one line, so
/// such a description is accepted and read back byte for byte.
#[tokio::test]
async fn a_description_carrying_other_whitespace_is_stored_as_sent() {
    let router = router();
    for (index, (case, blank)) in NOT_TERMINATORS.iter().enumerate() {
        let name = format!("blankdesc{index}");
        let sent = format!("orders{blank}feed");
        let mut body = minimal_body(SOURCE, TARGET);
        body["Description"] = json!(sent);
        let created = create(&router, &name, body).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreatePipe must accept the description {sent:?}, got {created:?}"
        );
        let described = describe(&router, &name).await;
        assert_eq!(
            described.member("Description"),
            &json!(sent),
            "case {case:?}: DescribePipe must report the description as sent, got {described:?}"
        );
    }
}

/// RULE: the same holds for `UpdatePipe` — an empty `Description` CLEARS the one the pipe
/// carried (leaving it reporting none, exactly as a pipe created without one), any other
/// description replaces it, and an update that carries no `Description` leaves the stored
/// one alone.
#[tokio::test]
async fn update_pipe_clears_the_description_with_an_empty_one() {
    for (index, row) in rows().into_iter().enumerate() {
        let router = router();
        let name = format!("updatedesc{index}");
        let mut body = minimal_body(SOURCE, TARGET);
        body["Description"] = json!("before");
        let created = create(&router, &name, body).await;
        assert_eq!(
            created.status,
            200,
            "case {:?}: the fixture pipe must be created, got {created:?}",
            row.case
        );
        tokio::time::sleep(PAST_SETTLE).await;

        let mut update_body = json!({"RoleArn": ROLE});
        if let Some(sent) = &row.sent {
            update_body["Description"] = json!(sent);
        }
        let updated = update(&router, &name, update_body).await;
        assert_eq!(
            updated.status,
            200,
            "case {:?}: UpdatePipe must succeed, got {updated:?}",
            row.case
        );
        tokio::time::sleep(PAST_SETTLE).await;

        // An update carrying no `Description` leaves the stored one; every other row
        // reports what the rule says of the value it sent.
        let expected = if row.sent.is_none() {
            json!("before")
        } else {
            row.reported.clone()
        };
        let described = describe(&router, &name).await;
        assert_eq!(
            described.member("Description"),
            &expected,
            "case {:?}: DescribePipe must report Description as {expected}, got {:?}",
            row.case,
            described.member("Description")
        );
    }
}
