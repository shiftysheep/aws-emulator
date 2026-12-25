// SPDX-License-Identifier: CC0-1.0

//! Which expression a `@pattern` clause of this service QUOTES.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the served emulator
//! uses (the harness is the `resource_group_lifecycle` suite's `Emulator`), so these exercise
//! the whole restJson1 path: routing, boundary validation, and serialization.
//!
//! The rule under test, asserted over a TABLE of operations, members and expressions rather
//! than one row: a clause quotes the expression this service PUBLISHES for the member's
//! shape.
//!
//! * The character-class expression its tag-style members share is published as the model
//!   writes it, anchors included — so a clause about `Owner`, `DisplayName`, `TagKey` or
//!   `TagValue` quotes that text byte for byte, on whatever operation carried the value, and
//!   quotes the same text in the bracketed set stated about a tag MAP's values.
//! * Every other expression of this model is published as the text INSIDE the whole-value
//!   `^`…`$` pair the model wraps it in, with a top-level alternation left grouped — the form
//!   the recorded refusals of a group identifier and a tag-sync task ARN quote (the sibling
//!   `boundary_refusal_message` and `whole_value_pattern_refusals` suites pin those).
//!
//! Which of the two a shape takes cannot be read off the text — both are spelled `^…$` in
//! the model — so the rows below span both halves of the rule, and the expression a row
//! expects is quoted from this model's own `@pattern` rather than built by the suite.

use serde_json::{json, Value};

use super::group_tags::{group_arn, tag, tag_json};
use super::resource_group_lifecycle::{error_code, queried_group, Emulator, ACCOUNT};

/// The `@pattern` the tag-style members of this model share, as the model declares it.
///
/// Source: `smithy_query(query="shape",shape="Owner,DisplayName,TagKey,TagValue")` — one
/// expression over the Unicode general categories L, Z and N plus eight punctuation
/// characters, declared on all four shapes.
const TAG_CHARACTER_CLASS: &str = r"^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$";

/// The modelled `Description` expression as a clause quotes it: the text inside the model's
/// whole-value pair. Source: `smithy_query(query="shape",shape="Description")`
/// (`^[\sa-zA-Z0-9_\.-]*$`, `@length 0..1024`).
const DESCRIPTION: &str = r"[\sa-zA-Z0-9_\.-]*";

/// The modelled `NextToken` expression, quoted the same way.
/// Source: `smithy_query(query="shape",shape="NextToken")` (`^[a-zA-Z0-9+/]*={0,2}$`).
const NEXT_TOKEN: &str = "[a-zA-Z0-9+/]*={0,2}";

/// The modelled `CreateGroupName` expression, quoted the same way.
/// Source: `smithy_query(query="shape",shape="CreateGroupName")` (`^[a-zA-Z0-9_\.-]+$`).
const CREATE_GROUP_NAME: &str = r"[a-zA-Z0-9_\.-]+";

/// A `RoleArn` the model admits, so a row about another member of `StartTagSyncTask` breaks
/// exactly one constraint. Source: `smithy_query(query="shape",shape="RoleArn")`.
fn admitted_role_arn() -> String {
    format!("arn:aws:iam::{ACCOUNT}:role/ResourceGroupsTagSync")
}

/// The whole `Message` a refusal of one value states: the envelope, the member path as the
/// API spells it, and the expression the service publishes.
fn one_pattern_error(member: &str, expression: &str) -> String {
    format!(
        "1 validation error detected: Value at '{member}' failed to satisfy constraint: \
         Member must satisfy regular expression pattern: {expression}"
    )
}

/// One row: a request breaking exactly one `@pattern`, and the expression its clause quotes.
struct Row {
    case: String,
    path: &'static str,
    body: Value,
    member: &'static str,
    expression: &'static str,
}

/// The rows, spanning both halves of the rule: every operation and member of this model that
/// carries the tag-style expression, and the other expressions of the model, which are
/// published without the model's pair.
///
/// The offending texts differ along the Unicode general category that puts them outside the
/// class (punctuation, a symbol, a control character) and along their position in the value,
/// so no row depends on one spelling.
fn rows() -> Vec<Row> {
    let mut rows: Vec<Row> = Vec::new();
    // The tag-style expression, over every member of every operation that declares a shape
    // carrying it: the clause quotes the model's text as declared.
    for (operation, path, group_member) in [
        ("CreateGroup", "/groups", "Name"),
        ("UpdateGroup", "/update-group", "Group"),
    ] {
        for (member, at) in [("Owner", "owner"), ("DisplayName", "displayName")] {
            for (label, text) in [
                ("punctuation outside the eight the class lists", "team(a)"),
                ("a currency symbol", "price€"),
                ("a control character", "owner\u{0007}name"),
                ("an offending character at the very end", "owner*"),
            ] {
                let mut body = json!({});
                body[group_member] = json!("a-group");
                body[member] = json!(text);
                rows.push(Row {
                    case: format!("{operation} with a {member} carrying {label}"),
                    path,
                    body,
                    member: at,
                    expression: TAG_CHARACTER_CLASS,
                });
            }
        }
    }
    for (member, at, other, other_value) in [
        ("TagKey", "tagKey", "TagValue", "admitted"),
        ("TagValue", "tagValue", "TagKey", "Stage"),
    ] {
        let mut body = json!({
            "Group": "a-group",
            "RoleArn": admitted_role_arn(),
        });
        body[other] = json!(other_value);
        body[member] = json!("star*text");
        rows.push(Row {
            case: format!("StartTagSyncTask with a {member} outside the class"),
            path: "/start-tag-sync-task",
            body,
            member: at,
            expression: TAG_CHARACTER_CLASS,
        });
    }
    // The other expressions of this model, which the service publishes without the model's
    // whole-value pair — the half of the rule the rows above must not change.
    rows.push(Row {
        case: "UpdateGroup with a Description outside its pattern".to_string(),
        path: "/update-group",
        body: json!({ "Group": "a-group", "Description": "not allowed: a colon" }),
        member: "description",
        expression: DESCRIPTION,
    });
    rows.push(Row {
        case: "CreateGroup with a Description outside its pattern".to_string(),
        path: "/groups",
        body: json!({ "Name": "a-group", "Description": "not allowed: a colon" }),
        member: "description",
        expression: DESCRIPTION,
    });
    rows.push(Row {
        case: "ListGroupingStatuses with a NextToken outside its pattern".to_string(),
        path: "/list-grouping-statuses",
        body: json!({ "Group": "a-group", "NextToken": "not a token!" }),
        member: "nextToken",
        expression: NEXT_TOKEN,
    });
    rows.push(Row {
        case: "CreateGroup with a Name outside its pattern".to_string(),
        path: "/groups",
        body: json!({ "Name": "has a space" }),
        member: "name",
        expression: CREATE_GROUP_NAME,
    });
    rows
}

/// RULE: a `@pattern` clause quotes the expression this service publishes for the member's
/// shape — the model's text as declared for the tag-style character class, and the text
/// inside the model's whole-value pair for every other expression — with the refusal's class,
/// status and envelope unchanged.
#[tokio::test]
async fn a_pattern_clause_quotes_the_expression_the_service_publishes() {
    let emulator = Emulator::new();
    emulator.ok("/groups", &queried_group("a-group")).await;
    for Row {
        case,
        path,
        body,
        member,
        expression,
    } in rows()
    {
        let expected = one_pattern_error(member, expression);
        let (status, answered) = emulator.call(path, &body).await;
        assert_eq!(
            (status, error_code(&answered)),
            (400, "BadRequestException"),
            "case {case:?}: expected 400 BadRequestException, got {status} {answered}",
        );
        assert_eq!(
            answered.get("Message").and_then(Value::as_str),
            Some(expected.as_str()),
            "case {case:?}: expected the Message {expected:?}, got {answered}",
        );
    }
}

/// What a message states after the requirement's marker, with the bracket a grouped
/// constraint set closes with dropped — the expression the clause quoted.
fn quoted_expression(case: &str, message: &str) -> String {
    let stated = message
        .rsplit("Member must satisfy regular expression pattern: ")
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: expected a pattern clause in {message:?}"));
    stated.trim_end_matches(']').to_string()
}

/// RULE: ONE expression is quoted ONE way wherever a refusal states it — in a clause about a
/// scalar member and in the bracketed set stated about a tag MAP's values alike — since what
/// is published belongs to the shape and not to the binding the value arrived in.
#[tokio::test]
async fn one_expression_is_quoted_the_same_way_wherever_it_is_stated() {
    let emulator = Emulator::new();
    emulator.ok("/groups", &queried_group("quoted-once")).await;
    let arn = group_arn("us-east-1", "quoted-once");

    // The same character class, reached through three different bindings: a scalar member of
    // an update, a scalar member of a task start, and a VALUE of a tag map.
    let (update_status, updated) = emulator
        .call(
            "/update-group",
            &json!({ "Group": "quoted-once", "Owner": "owner*name" }),
        )
        .await;
    let (task_status, task) = emulator
        .call(
            "/start-tag-sync-task",
            &json!({
                "Group": "quoted-once",
                "RoleArn": admitted_role_arn(),
                "TagKey": "star*key",
                "TagValue": "admitted",
            }),
        )
        .await;
    let (tag_status, tagged) = tag(
        &emulator,
        "us-east-1",
        &arn,
        &tag_json(&[("Carrier".to_string(), "bell\u{0007}".to_string())]),
    )
    .await;

    for (case, status, body) in [
        ("UpdateGroup Owner", update_status, &updated),
        ("StartTagSyncTask TagKey", task_status, &task),
        ("Tag with an offending value", tag_status, &tagged),
    ] {
        assert_eq!(
            (status, error_code(body)),
            (400, "BadRequestException"),
            "case {case:?}: expected 400 BadRequestException, got {status} {body}",
        );
        let message = body
            .get("Message")
            .and_then(Value::as_str)
            .unwrap_or_else(|| panic!("case {case:?}: expected a Message, got {body}"));
        let quoted = quoted_expression(case, message);
        assert_eq!(
            quoted, TAG_CHARACTER_CLASS,
            "case {case:?}: expected the published expression {TAG_CHARACTER_CLASS:?}, \
             got {quoted:?} in {message:?}",
        );
    }
}
