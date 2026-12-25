// SPDX-License-Identifier: CC0-1.0

//! A member whose modelled `@pattern` writes a `.`, and a value carrying a LINE TERMINATOR.
//!
//! The rule under test: **a Smithy `@pattern` is an ECMA-262 regular expression, where a `.`
//! matches every character EXCEPT a line terminator (a line feed, a carriage return, a line
//! separator or a paragraph separator), so a value carrying one of those does not satisfy an
//! expression whose `.` would have to match it and is refused before the value reaches the
//! plane that would otherwise interpret it — HTTP 400 `ValidationException`, by the layer that
//! judges that member: the input-validation plane for a member the constraint report states a
//! clause about, naming the member and quoting its own expression, and the role-authorization
//! step for the role a resource operation is carried out under, which is resolved rather than
//! judged at the door (`role_authorization_step`).**
//!
//! Why it matters here: the engines behind this emulator's constraint boundary read that `.`
//! more widely — the `regex` crate excludes the line feed alone — so a carriage return, a
//! line separator and a paragraph separator used to travel past the door and be answered by
//! whatever plane consumed the member: a continuation-token error for a `NextToken` that no
//! listing could ever accept, a state lookup for an `Identifier`. The two mean different
//! things to a client, and only one of them names the member that was wrong.
//!
//! The rows span what the rule generalises over: each line terminator ECMA-262 names, each
//! place one can sit in an otherwise admitted value, and each member of this model whose
//! expression writes a `.` — an `Identifier` on the three operations that address a resource
//! by one, a resource listing's `NextToken`, and the `RoleArn` of a create and of a read. The
//! controls are the other side of the same rule: a character a reader might take for a line
//! break and ECMA-262 does not is admitted, and a syntactically valid token that is simply
//! not this listing's is still answered by the pagination plane.

use serde_json::{json, Value};

use super::emulator::{code, message, Emulator};

/// The error code the input-validation plane refuses with, which is NOT the modelled
/// `InvalidRequestException` a handler verdict carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// A registered resource type whose resources live in this service's own store, so a row is
/// about the member it carries rather than about an owning service.
const TYPE_NAME: &str = "AWS::KinesisVideo::Stream";

/// The expression `Identifier` and `HandlerNextToken` declare, as a clause quotes one: the
/// model writes `^.+$` and a clause drops the anchors that make the match total
/// (`smithy_query(query="shape",shape="Identifier,HandlerNextToken")`).
const ANY_NON_EMPTY_VALUE: &str = ".+";

/// The expression `RoleArn` declares, quoted the same way
/// (`smithy_query(query="shape",shape="RoleArn")`).
const ROLE_ARN: &str = "arn:.+:iam::[0-9]{12}:role/.+";

/// A role ARN of this account that the expression admits, for the rows that plant a line
/// terminator in one.
const ROLE: &str = "arn:aws:iam::123456789012:role/cloud-control";

/// Which member of which operation a row is about: the operation's wire name, the member path
/// a clause blames, the expression that member declares, and how a request carrying `value`
/// for it is built.
struct Member {
    operation: &'static str,
    path: &'static str,
    pattern: &'static str,
    request: fn(&str) -> Value,
}

/// Every member of this model whose declared expression writes a `.`, with the operations
/// that carry it: the resource reference the three addressing operations take, the
/// continuation token of a resource listing, and the role a resource operation is carried out
/// under.
const MEMBERS: &[Member] = &[
    Member {
        operation: "GetResource",
        path: "identifier",
        pattern: ANY_NON_EMPTY_VALUE,
        request: |value| json!({ "TypeName": TYPE_NAME, "Identifier": value }),
    },
    Member {
        operation: "DeleteResource",
        path: "identifier",
        pattern: ANY_NON_EMPTY_VALUE,
        request: |value| json!({ "TypeName": TYPE_NAME, "Identifier": value }),
    },
    Member {
        operation: "UpdateResource",
        path: "identifier",
        pattern: ANY_NON_EMPTY_VALUE,
        request: |value| json!({
            "TypeName": TYPE_NAME,
            "Identifier": value,
            "PatchDocument": "[]",
        }),
    },
    Member {
        operation: "ListResources",
        path: "nextToken",
        pattern: ANY_NON_EMPTY_VALUE,
        request: |value| json!({ "TypeName": TYPE_NAME, "NextToken": value }),
    },
    Member {
        operation: "CreateResource",
        path: "roleArn",
        pattern: ROLE_ARN,
        request: |value| json!({
            "TypeName": TYPE_NAME,
            "DesiredState": "{\"Name\":\"whatever\"}",
            "RoleArn": value,
        }),
    },
    Member {
        operation: "GetResource",
        path: "roleArn",
        pattern: ROLE_ARN,
        request: |value| json!({
            "TypeName": TYPE_NAME,
            "Identifier": "whatever",
            "RoleArn": value,
        }),
    },
];

/// The line terminators an ECMA-262 `.` does not match, each with the name a case reads by.
///
/// Source: the `LineTerminator` production of ECMA-262, which a Smithy `@pattern` is written
/// against — line feed, carriage return, line separator and paragraph separator.
const LINE_TERMINATORS: &[(&str, char)] = &[
    ("a line feed", '\n'),
    ("a carriage return", '\r'),
    ("a line separator", '\u{2028}'),
    ("a paragraph separator", '\u{2029}'),
];

/// The values a member is given for one line terminator: the terminator as the WHOLE value,
/// at the end of a value the expression would otherwise admit, and inside one.
///
/// The whole-value row is only for a member whose other constraints a single character
/// satisfies; a `RoleArn` carries its own 20-character minimum, so its rows plant the
/// terminator in an ARN the expression admits instead — one broken requirement per row, so
/// every case states exactly one clause.
fn planted(member: &Member, terminator: char) -> Vec<(String, String)> {
    if member.pattern == ROLE_ARN {
        return vec![
            ("at the end".to_string(), format!("{ROLE}{terminator}")),
            (
                "inside".to_string(),
                format!("arn:aws:iam::123456789012:role/cloud{terminator}control"),
            ),
        ];
    }
    vec![
        ("as the whole value".to_string(), terminator.to_string()),
        ("at the end".to_string(), format!("orders-v2{terminator}")),
        ("inside".to_string(), format!("orders{terminator}v2")),
    ]
}

/// The one clause a refusal of `value` at `path` states, as AWS words it.
fn pattern_clause(value: &str, path: &str, pattern: &str) -> String {
    format!(
        "1 validation error detected: Value '{value}' at '{path}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {pattern}"
    )
}

/// How the role-authorization step refuses a `RoleArn` that names no role — the refusal that
/// member is judged by instead of a constraint clause (`role_authorization_step` holds the
/// rule).
fn failed_authorization(value: &str) -> String {
    format!("Failed to perform authorization on role [{value}]")
}

/// The refusal `member` states for `value`: the role member's own, and every other member's
/// constraint clause.
fn refusal(member: &Member, value: &str) -> String {
    if member.pattern == ROLE_ARN {
        return failed_authorization(value);
    }
    pattern_clause(value, member.path, member.pattern)
}

#[tokio::test]
async fn a_value_carrying_a_line_terminator_is_refused_at_the_member_that_carried_it() {
    let emulator = Emulator::new();
    for member in MEMBERS {
        for (name, terminator) in LINE_TERMINATORS {
            for (place, value) in planted(member, *terminator) {
                let case = format!(
                    "{} {} carrying {name} {place}",
                    member.operation, member.path
                );
                let (status, body) = emulator
                    .cc(member.operation, (member.request)(&value))
                    .await;
                assert_eq!(
                    status, 400,
                    "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
                );
                assert!(
                    code(&body).contains(VALIDATION_EXCEPTION),
                    "case {case:?}: expected {VALIDATION_EXCEPTION}, got {:?}",
                    code(&body)
                );
                assert_eq!(
                    message(&body),
                    refusal(member, &value),
                    "case {case:?}: unexpected wording"
                );
                assert!(
                    body["ProgressEvent"].is_null(),
                    "case {case:?}: a refused request mints no resource operation, got {body:?}"
                );
            }
        }
    }

    // And nothing was minted for any of them.
    let listed = emulator.cc_ok("ListResourceRequests", json!({})).await;
    let summaries = listed["ResourceRequestStatusSummaries"]
        .as_array()
        .map_or(0, Vec::len);
    assert_eq!(
        summaries, 0,
        "a refused request must mint no resource operation, got {listed:?}"
    );
}

#[tokio::test]
async fn a_character_that_is_no_line_terminator_reaches_the_plane_behind_the_door() {
    let emulator = Emulator::new();
    // The characters a reader might take for a line break and ECMA-262 does not name as line
    // terminators: a tab, a vertical tab, a form feed and the next-line character U+0085. An
    // identifier carrying one is admitted by the door, so the answer is the one the plane
    // behind it gives — a resource of that identifier does not exist.
    for (case, held) in [
        ("a tab", '\t'),
        ("a vertical tab", '\u{000B}'),
        ("a form feed", '\u{000C}'),
        ("the next-line character", '\u{0085}'),
    ] {
        let identifier = format!("orders{held}v2");
        let (status, body) = emulator.get(TYPE_NAME, &identifier).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected the handler's own verdict, got {status} with body {body:?}"
        );
        assert!(
            code(&body).contains("ResourceNotFoundException"),
            "case {case:?}: expected the resource to be reported as absent, got {:?} with \
             message {:?}",
            code(&body),
            message(&body)
        );
    }

    // ...and a continuation token the expression ADMITS is still the pagination plane's to
    // answer: it is not a token of this listing, which is a different fact about the request
    // from a value the member's expression excludes.
    let (status, body) = emulator
        .cc(
            "ListResources",
            Emulator::list_request(TYPE_NAME, None, Some("deadbeef"), None),
        )
        .await;
    assert_eq!(
        status, 400,
        "a token of another listing: expected HTTP 400, got {status} with body {body:?}"
    );
    assert!(
        code(&body).contains("InvalidRequestException"),
        "a token of another listing: expected the pagination plane's refusal, got {:?}",
        code(&body)
    );
    assert_eq!(
        message(&body),
        "Invalid request provided: NextToken is not a continuation token of this listing",
        "a token of another listing: unexpected wording"
    );
}
