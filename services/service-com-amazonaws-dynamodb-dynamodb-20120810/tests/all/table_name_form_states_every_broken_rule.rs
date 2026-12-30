// SPDX-License-Identifier: CC0-1.0

//! EVERY rule of the table-NAME form one refusal states, for a refusal raised AHEAD of the
//! handler.
//!
//! RULE: the form a bare table NAME must take is the whole shape such a value has to have — at
//! least 3 and at most 255 characters, all of them admitted by `[a-zA-Z0-9_.-]`
//! (`smithy_query(query="shape", shape="com.amazonaws.dynamodb#TableName")` gives `@length`
//! 3..255 and `@pattern ^[a-zA-Z0-9_.-]+$`; the member that carries the name admits a table's
//! ARN as well, so the bound it declares itself is the wider `@length` 1..1024 of
//! `com.amazonaws.dynamodb#TableArn`) — so a refusal about that member states ONE CLAUSE PER
//! RULE the submitted name breaks, each quoting the name at the `tableName` path the request
//! validator builds, and the envelope counts them beside the clauses of every other member the
//! same request broke. A refusal that stated one of the rules would send the caller back for
//! the other.
//!
//! The rows span what the rule generalises over: WHICH rules the name breaks (the floor alone,
//! the expression alone, both at once, and neither), the name of NO characters — which the
//! expression admits no value for and which is also below the floor — and the OPERATION that
//! carried it, over both ways the validator comes to answer for the name: a request whose only
//! member IS the name, and a request that also states no value for a member its input
//! requires.
//!
//! Every call goes over the wire through the same `MultiServiceRouter` the emulator's front
//! doors use, from `crate::emulator`.

use serde_json::{json, Value};

use crate::emulator::{absent_clause, call, emulator, error_code, message, validation_envelope};

/// The requirement phrase the form's floor states — 3 characters.
const BELOW_THE_FLOOR: &str = "Member must have length greater than or equal to 3";

/// The requirement phrase its expression states, unanchored as this service's refusals quote
/// one.
const OUTSIDE_THE_PATTERN: &str = "Member must satisfy regular expression pattern: [a-zA-Z0-9_.-]+";

/// The clause one broken rule earns about the table-naming member, over the name the request
/// sent.
fn clause(name: &str, requirement: &str) -> String {
    format!("Value '{name}' at 'tableName' failed to satisfy constraint: {requirement}")
}

/// One row of the name table: the case, the submitted name, and the requirements the form
/// states for it, in the order a refusal raised ahead of the handler states them.
struct NameRow {
    case: &'static str,
    name: &'static str,
    requirements: &'static [&'static str],
}

/// The names, spanning which rules of the form each breaks.
const NAMES: &[NameRow] = &[
    NameRow {
        case: "the name of no characters",
        name: "",
        requirements: &[BELOW_THE_FLOOR, OUTSIDE_THE_PATTERN],
    },
    NameRow {
        case: "two characters, one of them outside the expression",
        name: "a;",
        requirements: &[BELOW_THE_FLOOR, OUTSIDE_THE_PATTERN],
    },
    NameRow {
        case: "two characters the expression admits",
        name: "ab",
        requirements: &[BELOW_THE_FLOOR],
    },
    NameRow {
        case: "a long enough name spelled with a character the expression excludes",
        name: "bad name!",
        requirements: &[OUTSIDE_THE_PATTERN],
    },
    NameRow {
        case: "a name the whole form admits",
        name: "a-table.name_9",
        requirements: &[],
    },
];

/// How many violations the envelope counts, read off the count clause the message leads with.
fn counted(stated: &str) -> usize {
    stated
        .split_once(" validation error")
        .and_then(|(count, _)| count.parse::<usize>().ok())
        .unwrap_or_else(|| panic!("a constraint refusal leads with its count, got {stated:?}"))
}

#[tokio::test]
async fn a_keyed_read_states_every_rule_of_the_form_beside_the_member_it_omits() {
    let router = emulator();

    // The request states no value for the member the input requires, so the reading that
    // found that absence reports the form's clauses about the name beside it, counted in one
    // envelope. The name a row whose form is satisfied carries earns no clause at all, which
    // is what makes the rest about the form rather than about the request's shape.
    for row in NAMES {
        let mut clauses: Vec<String> = row
            .requirements
            .iter()
            .map(|requirement| clause(row.name, requirement))
            .collect();
        clauses.push(absent_clause("key"));
        let expected = validation_envelope(&clauses);
        let (status, body) = call(&router, "GetItem", json!({"TableName": row.name})).await;
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case {:?}: expected {expected:?}, got {status} with {stated:?}",
            row.case
        );
        assert_eq!(
            counted(&stated),
            clauses.len(),
            "case {:?}: the count clause must agree with the clauses stated, got {stated:?}",
            row.case
        );
    }
}

#[tokio::test]
async fn a_table_read_whose_only_member_is_the_name_states_every_rule_of_the_form() {
    let router = emulator();

    // The operations whose refusal of that member is the request validator's own, each of
    // which carries the table name as its only required member — so the clauses the refusal
    // states are the form's and nothing else. Only the EMPTY name is below the bound the
    // member itself declares, which is what brings the validator's answer rather than the
    // handler's own resolution of the name.
    for operation in [
        "DescribeContinuousBackups",
        "DescribeContributorInsights",
        "DescribeTimeToLive",
    ] {
        let expected = validation_envelope(&[
            clause("", BELOW_THE_FLOOR),
            clause("", OUTSIDE_THE_PATTERN),
        ]);
        let (status, body) = call(&router, operation, json!({"TableName": ""})).await;
        let stated = message(&body);
        assert_eq!(
            (status, error_code(&body).as_str(), stated.as_str()),
            (400, "ValidationException", expected.as_str()),
            "case \"the name of no characters\" ({operation}): expected {expected:?}, got \
             {status} with {stated:?}"
        );
        assert_eq!(
            counted(&stated),
            2,
            "case \"the name of no characters\" ({operation}): expected both rules counted, \
             got {stated:?}"
        );

        // The CONTROL: a name the form ADMITS breaks no rule of it, so the same request is
        // answered about the TABLE rather than about the member.
        let (_, served) = call(
            &router,
            operation,
            json!({"TableName": "a-table.name_9"}),
        )
        .await;
        let answered: Value = served;
        assert!(
            !message(&answered).contains("at 'tableName' failed to satisfy constraint"),
            "case \"a name the whole form admits\" ({operation}): expected no clause about the \
             member, got {answered}"
        );
    }
}
