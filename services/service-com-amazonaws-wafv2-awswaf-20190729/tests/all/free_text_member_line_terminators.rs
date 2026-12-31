// SPDX-License-Identifier: CC0-1.0

//! The FREE-TEXT members of this model, held to the class WAF's request validator applies to
//! them, end to end over the wire.
//!
//! The rule asserted here: a member whose modelled `@pattern` is the open expression — the one
//! this model gives a value whose text is free, a header WAF inserts or returns and a regular
//! expression a pattern set holds
//! (`smithy_query(query="shape",shape="CustomHTTPHeaderValue,RegexPatternString")` → both
//! `@pattern(".*")`) — is measured against the WHOLE value with a `.` matching no line
//! terminator, so a value carrying one is refused as invalid input: HTTP 400,
//! `ValidationException`, and the validator's own clause naming the member path, quoting the
//! value as sent and quoting the expression the model declares. The requirement is about the
//! REQUEST, so it is answered wherever the request puts such a member and before anything the
//! operation would decide from this service's state.
//!
//! A member whose expression states a grammar of its own is NOT this rule: `ResponseContent`
//! is declared `^[\s\S]*$` (`smithy_query(query="shape",shape="ResponseContent")`), which
//! admits a line terminator, and a custom response body carrying one is accepted below.
//!
//! Every call goes through the router's front door with the harness in
//! [`crate::web_acl_lifecycle`], so what these tests observe is what an SDK observes.

use serde_json::{json, Value};

use crate::web_acl_lifecycle::{visibility, Waf};

/// The namespace every call below is made in.
const SCOPE: &str = "REGIONAL";

/// The expression the model declares for a free-text member, which the clause quotes.
const OPEN_EXPRESSION: &str = ".*";

/// The line terminators a `.` does not match, each named for the case it stands for.
///
/// Source: the terminators of the expression grammar AWS validates its requests with — the
/// line feed and carriage return, the next-line character, and the line and paragraph
/// separators.
const LINE_TERMINATORS: &[(&str, char)] = &[
    ("a line feed", '\n'),
    ("a carriage return", '\r'),
    ("the next-line character", '\u{0085}'),
    ("the line separator", '\u{2028}'),
    ("the paragraph separator", '\u{2029}'),
];

/// The clause WAF's validator states for `value` at `path`: the one requirement sentence it
/// words a broken member expression with.
fn pattern_clause(value: &str, path: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy \
         constraint: Member must satisfy regular expression pattern: {OPEN_EXPRESSION}"
    )
}

/// A rule running one statement WAF can price without resolving anything, with `action` as the
/// action it takes.
fn rule_with_action(name: &str, priority: usize, action: Value) -> Value {
    json!({
        "Name": name,
        "Priority": priority,
        "Statement": {
            "SqliMatchStatement": {
                "FieldToMatch": { "QueryString": {} },
                "TextTransformations": [{ "Priority": 0, "Type": "NONE" }],
            }
        },
        "Action": action,
        "VisibilityConfig": visibility(name),
    })
}

/// A `Block` action returning `headers` as the headers of its custom response.
fn block_returning(headers: Value) -> Value {
    json!({ "Block": { "CustomResponse": { "ResponseCode": 403, "ResponseHeaders": headers } } })
}

/// An `Allow` action inserting `headers` into the request it allows.
fn allow_inserting(headers: Value) -> Value {
    json!({ "Allow": { "CustomRequestHandling": { "InsertHeaders": headers } } })
}

/// One header, named `name`, carrying `value`.
fn header(name: &str, value: &str) -> Value {
    json!({ "Name": name, "Value": value })
}

/// One request carrying one free-text value, and the member path the validator reports that
/// value at.
struct Case {
    /// What the row stands for.
    what: &'static str,
    /// The operation the request is made to.
    operation: &'static str,
    /// The request body, with `value` at the position `path` names.
    body: Value,
    /// The member path the validating walk reports that position at, in the lowerCamel
    /// spelling and with 1-based list positions.
    path: String,
    /// The output member the operation answers a SERVED request with, so the control row
    /// asserts the call was answered rather than merely not refused.
    answers: &'static str,
}

/// Every position a free-text value is driven at, each carrying `value`.
///
/// The rows differ in WHICH free-text member carries the value, how deep in the request it
/// sits, which 1-based position it holds in the lists on the way to it, and which operation
/// the request is made to — the four things the rule generalises over. None of them is the
/// member, the operation or the position a report names together.
fn cases(value: &str) -> Vec<Case> {
    vec![
        Case {
            what: "a header a rule's Block action returns",
            operation: "CheckCapacity",
            body: json!({
                "Scope": SCOPE,
                "Rules": [rule_with_action(
                    "r1",
                    0,
                    block_returning(json!([header("reason", value)])),
                )],
            }),
            path: "rules.1.member.action.block.customResponse.responseHeaders.1.member.value"
                .to_string(),
            answers: "Capacity",
        },
        Case {
            what: "the second header of the second rule's Allow action",
            operation: "CheckCapacity",
            body: json!({
                "Scope": SCOPE,
                "Rules": [
                    rule_with_action("r1", 0, json!({ "Count": {} })),
                    rule_with_action(
                        "r2",
                        1,
                        allow_inserting(json!([
                            header("first", "single-line"),
                            header("second", value),
                        ])),
                    ),
                ],
            }),
            path: "rules.2.member.action.allow.customRequestHandling.insertHeaders.2.member.value"
                .to_string(),
            answers: "Capacity",
        },
        Case {
            what: "a header the web ACL's own default action returns",
            operation: "CreateWebACL",
            body: json!({
                "Name": "default-action-header",
                "Scope": SCOPE,
                "DefaultAction": block_returning(json!([header("reason", value)])),
                "VisibilityConfig": visibility("default-action-header"),
            }),
            path: "defaultAction.block.customResponse.responseHeaders.1.member.value".to_string(),
            answers: "Summary",
        },
        Case {
            what: "a regular expression a pattern set holds",
            operation: "CreateRegexPatternSet",
            body: json!({
                "Name": "line-break-pattern-set",
                "Scope": SCOPE,
                "RegularExpressionList": [{ "RegexString": value }],
            }),
            path: "regularExpressionList.1.member.regexString".to_string(),
            answers: "Summary",
        },
    ]
}

/// A free-text value carrying a line terminator is refused wherever the request puts it, with
/// the validator's own clause naming that position and quoting the value as sent.
///
/// The table is every position above crossed with every terminator of the grammar, plus the
/// terminator at the start, in the middle and at the end of the value: the rule is about the
/// character, not about where in the value it falls.
#[tokio::test]
async fn a_free_text_value_carrying_a_line_terminator_is_refused() {
    let waf = Waf::new();
    for (named, terminator) in LINE_TERMINATORS {
        for (placed, value) in [
            ("in the middle", format!("blocked{terminator}by rule")),
            ("at the end", format!("blocked by rule{terminator}")),
            ("at the start", format!("{terminator}blocked by rule")),
        ] {
            for case in cases(&value) {
                let what = format!("{} with {named} {placed}", case.what);
                let response = waf
                    .refused(
                        case.operation,
                        case.body.clone(),
                        "ValidationException",
                        &what,
                    )
                    .await;
                let expected = pattern_clause(&value, &case.path);
                assert_eq!(
                    response["message"].as_str(),
                    Some(expected.as_str()),
                    "case {what:?}: expected {expected:?}, got {response}"
                );
            }
        }
    }
}

/// The same requests with a single-line value are served: the class refuses a line terminator
/// and nothing else, so the control row for every position above is answered with the
/// operation's own output — a capacity figure for the pre-flight call, the summary of the
/// resource a create minted.
#[tokio::test]
async fn a_single_line_free_text_value_is_served() {
    let waf = Waf::new();
    for case in cases("blocked by rule") {
        let answered = waf.ok(case.operation, case.body.clone()).await;
        assert!(
            !answered[case.answers].is_null(),
            "case {:?}: a single-line value is admitted and the call answers its {}, got \
             {answered}",
            case.what,
            case.answers
        );
    }
}

/// A refused request leaves NOTHING behind: the pattern is a requirement about the request, so
/// it is answered before the operation writes, and the set the refused `CreateRegexPatternSet`
/// named does not exist.
#[tokio::test]
async fn a_refused_free_text_value_stores_nothing() {
    let waf = Waf::new();
    let name = "unstored-pattern-set";
    let refused = waf
        .refused(
            "CreateRegexPatternSet",
            json!({
                "Name": name,
                "Scope": SCOPE,
                "RegularExpressionList": [{ "RegexString": "^order\nid=[0-9]+$" }],
            }),
            "ValidationException",
            "a regex string carrying a line break",
        )
        .await;
    assert_eq!(
        refused["message"].as_str(),
        Some(
            pattern_clause("^order\nid=[0-9]+$", "regularExpressionList.1.member.regexString")
                .as_str()
        ),
        "the refusal names the member and quotes the pattern as sent, got {refused}"
    );

    let listed = waf
        .ok("ListRegexPatternSets", json!({ "Scope": SCOPE }))
        .await;
    let names: Vec<&str> = listed["RegexPatternSets"]
        .as_array()
        .map(|sets| {
            sets.iter()
                .filter_map(|set| set["Name"].as_str())
                .collect()
        })
        .unwrap_or_default();
    assert!(
        !names.contains(&name),
        "a refused create stores nothing, got {listed}"
    );
}

/// A member whose expression states a grammar that ADMITS a line terminator keeps it: the
/// class applies to the open expression alone, so a custom response BODY — declared
/// `^[\s\S]*$` — carrying a line break is stored and reads back verbatim.
#[tokio::test]
async fn a_member_whose_expression_admits_a_line_terminator_keeps_it() {
    let waf = Waf::new();
    let name = "multi-line-response-body";
    let content = "<html>\n  <body>blocked</body>\n</html>";
    waf.ok(
        "CreateWebACL",
        json!({
            "Name": name,
            "Scope": SCOPE,
            "DefaultAction": { "Allow": {} },
            "VisibilityConfig": visibility(name),
            "CustomResponseBodies": {
                "blocked": { "ContentType": "TEXT_HTML", "Content": content },
            },
        }),
    )
    .await;

    let listed = waf.ok("ListWebACLs", json!({ "Scope": SCOPE })).await;
    let id = listed["WebACLs"]
        .as_array()
        .and_then(|acls| {
            acls.iter()
                .find(|acl| acl["Name"].as_str() == Some(name))
                .and_then(|acl| acl["Id"].as_str())
        })
        .unwrap_or_else(|| panic!("the web ACL must be listed, got {listed}"))
        .to_string();
    let read = waf
        .ok(
            "GetWebACL",
            json!({ "Name": name, "Scope": SCOPE, "Id": id }),
        )
        .await;
    assert_eq!(
        read["WebACL"]["CustomResponseBodies"]["blocked"]["Content"].as_str(),
        Some(content),
        "a multi-line response body is admitted and reads back verbatim, got {read}"
    );
}
