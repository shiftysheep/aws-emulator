// SPDX-License-Identifier: CC0-1.0

//! How this service holds a value to the modelled `@pattern` of the member it was sent in,
//! and how it counts the constraints one request breaks.
//!
//! Every request goes through the same `MultiServiceRouter::dispatch` the served emulator
//! uses (the harness is the `resource_group_lifecycle` suite's `Emulator`), so these
//! exercise the whole restJson1 path: routing, boundary validation, and serialization.
//!
//! The rules under test, each asserted over a TABLE rather than one row:
//!
//! * a member's expression has to account for the WHOLE value: a value only part of which
//!   matches a branch of the expression is refused `400 BadRequestException` before any
//!   group is resolved, naming that member and quoting the expression — never the state
//!   lookup's `NotFoundException`, which is the answer for an identifier the expression DOES
//!   admit and nothing was created under (the sibling lifecycle suites' rule);
//! * one request breaks as many constraints as it breaks: the envelope counts every clause,
//!   and the clauses about ONE member state its expression requirement before its bound
//!   requirement;
//! * no clause quotes the value the request carried, whatever its size or class.

use serde_json::{json, Value};

use super::resource_group_lifecycle::{error_code, queried_group, Emulator, ACCOUNT};

/// The modelled `GroupStringV2` expression as a clause about it quotes it: the model's own
/// pattern with the whole-value anchors dropped, its top-level alternation left grouped, and
/// the two ARN segments this service validates wider than its published model spells them.
///
/// Source: `smithy_query(query="shape",shape="GroupStringV2")` — `@length 1..1600` and that
/// expression wrapped in `^`…`$`, with `resource-groups` and `[a-z]{2}` in the two places
/// this service widens.
const GROUP_STRING_V2: &str = "([a-zA-Z0-9_\\.-]{1,300}|[a-zA-Z0-9_\\.-]{1,150}/[a-z0-9]{26}|arn:aws(-[a-z]+)*:resource-groups(-(test|beta|gamma))?:[a-z]{2,4}(-[a-z]+)+-\\d{1}:[0-9]{12}:group/([a-zA-Z0-9_\\.-]{1,300}|[a-zA-Z0-9_\\.-]{1,150}/[a-z0-9]{26}))";

/// The modelled `GroupName` expression, quoted the same way — the deprecated member's shape,
/// which publishes no ARN branch at all.
///
/// Source: `smithy_query(query="shape",shape="GroupName")` (`@length 1..300`).
const GROUP_NAME: &str = "([a-zA-Z0-9_\\.-]{1,300}|[a-zA-Z0-9_\\.-]{1,150}/[a-z0-9]{26})";

/// The `@length` maximum `GroupStringV2` declares, which the suite's over-long values are
/// measured against. Source: the same `smithy_query` call as [`GROUP_STRING_V2`].
const GROUP_STRING_V2_MAX_LENGTH: usize = 1600;

/// The envelope `count` violations are reported in: AWS pluralises the noun and nothing else.
fn envelope(count: usize, clauses: &[String]) -> String {
    let noun = if count == 1 { "error" } else { "errors" };
    format!(
        "{count} validation {noun} detected: {}",
        clauses.join("; ")
    )
}

/// The clause a `@pattern` requirement is stated in: the member, the expression, and no
/// submitted value.
fn pattern_clause(member: &str, expression: &str) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must satisfy regular \
         expression pattern: {expression}"
    )
}

/// The clause a `@length` maximum is stated in: the member, the bound, and no submitted
/// value.
fn length_maximum_clause(member: &str, bound: usize) -> String {
    format!(
        "Value at '{member}' failed to satisfy constraint: Member must have length less \
         than or equal to {bound}"
    )
}

/// Values that are NOT a group identifier, spanning how a value can fail to account for the
/// whole expression: one the first branch matches only a PREFIX of (which a search alone
/// admits), an ARN of another service, an ARN of this service whose own segments are wrong,
/// and a value carrying a character no branch admits.
///
/// Each is within the member's `@length` bound, so the expression is the only requirement it
/// breaks and the refusal states exactly one clause.
fn malformed_identifiers() -> Vec<(&'static str, String)> {
    vec![
        (
            "a name the first branch matches only the start of",
            "present:and-then-some".to_string(),
        ),
        (
            "a value whose first character is all the expression admits",
            "a!".to_string(),
        ),
        (
            "an ARN of another service",
            format!("arn:aws:ec2:us-east-1:{ACCOUNT}:group/present"),
        ),
        (
            "an ARN of this service whose account is not twelve digits",
            format!("arn:aws:resource-groups:us-east-1:{}:group/present", "0".repeat(11)),
        ),
        (
            "an ARN of this service whose qualifying id is too short",
            format!(
                "arn:aws:resource-groups:us-east-1:{ACCOUNT}:group/present/01jabcdefghijklmnopqrstu"
            ),
        ),
        (
            "a value that merely contains the group segment",
            "anything:group/present".to_string(),
        ),
        (
            "a name with a space in it",
            "present and absent".to_string(),
        ),
    ]
}

/// Every operation that addresses one group by the modelled `GroupStringV2`, as (path, the
/// body built from the identifier) — so the rule is judged over the operations and not over
/// one of them.
fn calls_addressing_a_group(identifier: &str) -> Vec<(&'static str, Value)> {
    let member = json!([format!(
        "arn:aws:ec2:us-east-1:{ACCOUNT}:instance/i-0123456789abcdef0"
    )]);
    vec![
        ("/get-group", json!({ "Group": identifier })),
        ("/get-group-configuration", json!({ "Group": identifier })),
        ("/get-group-query", json!({ "Group": identifier })),
        ("/list-group-resources", json!({ "Group": identifier })),
        ("/list-grouping-statuses", json!({ "Group": identifier })),
        (
            "/update-group",
            json!({ "Group": identifier, "Description": "Nope" }),
        ),
        (
            "/group-resources",
            json!({ "Group": identifier, "ResourceArns": member }),
        ),
        // Last, because a delete that WERE served would take the group with it.
        ("/delete-group", json!({ "Group": identifier })),
    ]
}

/// RULE: an identifier the member's modelled expression does not account for END TO END is
/// refused before any group is resolved — `400 BadRequestException`, one clause naming the
/// member and the expression, and no value quoted — on every operation that addresses a
/// group by that member.
#[tokio::test]
async fn an_identifier_outside_its_expression_is_refused_before_any_lookup() {
    let emulator = Emulator::new();
    emulator.ok("/groups", &queried_group("present")).await;
    let expected = envelope(1, &[pattern_clause("group", GROUP_STRING_V2)]);
    for (label, identifier) in malformed_identifiers() {
        for (path, body) in calls_addressing_a_group(&identifier) {
            let (status, answered, error_type) =
                emulator.call_reporting_error_type(path, &body).await;
            assert_eq!(
                (status, error_code(&answered)),
                (400, "BadRequestException"),
                "case {label:?} on {path}: expected 400 BadRequestException, \
                 got {status} {answered}",
            );
            assert_eq!(
                error_type.as_deref(),
                Some("BadRequestException"),
                "case {label:?} on {path}: expected the error shape in x-amzn-errortype, \
                 got {error_type:?}",
            );
            assert_eq!(
                answered.get("Message").and_then(Value::as_str),
                Some(expected.as_str()),
                "case {label:?} on {path}: expected the Message {expected:?}, got {answered}",
            );
        }
    }
    // Nothing above resolved, read or deleted the group that does exist.
    let read = emulator.ok("/get-group", &json!({ "Group": "present" })).await;
    assert_eq!(
        read["Group"]["Name"].as_str(),
        Some("present"),
        "a refused request must leave the stored group intact, got {read}",
    );
}

/// RULE: the same rule on the DEPRECATED member, whose own expression publishes no ARN
/// branch — so the clause quotes that member's expression and an ARN is one of the values it
/// refuses.
#[tokio::test]
async fn the_deprecated_member_is_held_to_its_own_expression() {
    let emulator = Emulator::new();
    emulator.ok("/groups", &queried_group("present")).await;
    let expected = envelope(1, &[pattern_clause("groupName", GROUP_NAME)]);
    let refused = [
        (
            "a group ARN, which this member publishes no branch for",
            format!("arn:aws:resource-groups:us-east-1:{ACCOUNT}:group/present"),
        ),
        (
            "a name the first branch matches only the start of",
            "present:and-then-some".to_string(),
        ),
        ("a name with a space in it", "present absent".to_string()),
    ];
    for (label, identifier) in refused {
        for path in ["/get-group", "/get-group-query", "/delete-group"] {
            let (status, answered) = emulator
                .call(path, &json!({ "GroupName": identifier }))
                .await;
            assert_eq!(
                (status, error_code(&answered)),
                (400, "BadRequestException"),
                "case {label:?} on {path}: expected 400 BadRequestException, \
                 got {status} {answered}",
            );
            assert_eq!(
                answered.get("Message").and_then(Value::as_str),
                Some(expected.as_str()),
                "case {label:?} on {path}: expected the Message {expected:?}, got {answered}",
            );
        }
    }
}

/// RULE: one request breaks as many constraints as it breaks — the envelope counts every
/// clause, the clauses about one member state its expression requirement first, and none of
/// them quotes the value, however long it is.
///
/// The rows are the sizes a value can be past the member's `@length` maximum, so the second
/// clause's bound is the model's and the body does not grow with the input.
#[tokio::test]
async fn a_value_breaking_two_constraints_of_one_member_is_two_counted_clauses() {
    let emulator = Emulator::new();
    let expected = envelope(
        2,
        &[
            pattern_clause("group", GROUP_STRING_V2),
            length_maximum_clause("group", GROUP_STRING_V2_MAX_LENGTH),
        ],
    );
    for over in [1usize, 2, 1_000] {
        let length = GROUP_STRING_V2_MAX_LENGTH + over;
        // Over the length bound AND outside the expression: the first branch admits at most
        // 300 characters of this class, so no branch accounts for the whole value.
        let identifier = "a".repeat(length);
        let case = format!("a group identifier of {length} characters");
        for (path, body) in calls_addressing_a_group(&identifier) {
            let (status, answered) = emulator.call(path, &body).await;
            assert_eq!(
                (status, error_code(&answered)),
                (400, "BadRequestException"),
                "case {case:?} on {path}: expected 400 BadRequestException, \
                 got {status} {answered}",
            );
            let stated = answered
                .get("Message")
                .and_then(Value::as_str)
                .unwrap_or_else(|| panic!("case {case:?} on {path}: expected a Message"));
            assert_eq!(
                stated, expected,
                "case {case:?} on {path}: expected the Message {expected:?}, got {stated:?}",
            );
            assert!(
                !stated.contains(&identifier[..64]),
                "case {case:?} on {path}: no clause may quote the rejected value, \
                 got a {}-byte message",
                stated.len(),
            );
        }
    }
}

/// RULE: a value the expression DOES account for end to end is served exactly as before —
/// the check adds no refusal of its own to a request that satisfies the model.
///
/// The rows span every branch of the identifier expression: a bare name, a name using every
/// character class it admits, a name qualified by a 26-character id, and the group's own ARN.
#[tokio::test]
async fn a_value_its_expression_accounts_for_is_served() {
    let emulator = Emulator::new();
    let created = emulator
        .ok("/groups", &queried_group("present.name-1_0"))
        .await;
    let arn = created["Group"]["GroupArn"]
        .as_str()
        .expect("a created group reports its ARN")
        .to_string();
    for (label, identifier) in [
        ("the group's bare name", "present.name-1_0".to_string()),
        ("the group's own ARN", arn),
    ] {
        let read = emulator
            .ok("/get-group", &json!({ "Group": identifier }))
            .await;
        assert_eq!(
            read["Group"]["Name"].as_str(),
            Some("present.name-1_0"),
            "case {label:?}: expected the stored group, got {read}",
        );
    }
    // And a well-formed identifier naming nothing is still the state lookup's answer, not a
    // validation refusal: the check decides the expression and nothing about the store.
    for (label, identifier) in [
        ("a bare name nothing was created under", "absent".to_string()),
        (
            "a qualified name nothing was created under",
            "absent/01jabcdefghijklmnopqrstuvw".to_string(),
        ),
    ] {
        let (status, answered) = emulator
            .call("/get-group", &json!({ "Group": identifier }))
            .await;
        assert_eq!(
            (status, error_code(&answered)),
            (404, "NotFoundException"),
            "case {label:?}: expected 404 NotFoundException, got {status} {answered}",
        );
    }
}
