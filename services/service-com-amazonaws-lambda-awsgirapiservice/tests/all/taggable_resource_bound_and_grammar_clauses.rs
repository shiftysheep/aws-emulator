// SPDX-License-Identifier: CC0-1.0

//! WHICH of a `Resource` label's two requirements the three `/2017-03-31/tags/{Resource}`
//! operations refuse it for, and how a value outside BOTH is stated.
//!
//! RULE, one level above the one request this is pinned for:
//!
//! > A value is held to EVERY requirement its member declares, and the refusal states one
//! > clause per requirement that value actually broke, counted in its envelope: `N validation
//! > error(s) detected: ` followed by `Value '<the value as submitted>' at '<member path>'
//! > failed to satisfy constraint: <requirement>` per clause, joined by `; `, answered `400`
//! > `ValidationException`. A value outside ONE of two requirements earns exactly that clause;
//! > a value outside BOTH earns both under the count `2`, the bound on the value before the
//! > expression it has to match (the order `src/service/clause_order.rs` states for every
//! > shape of this model outside its expression-first table). A `@length` bound is counted in
//! > CHARACTERS, not bytes, and every clause quotes the value the request carried WHOLE,
//! > however far past the bound it reaches.
//!
//! What this suite adds to its siblings, which share the member and the rendering but not this
//! half of it: `tag_resource_arn_constraint` and `taggable_resource_alternation` cover a value
//! INSIDE the bound and outside the expression (one clause, over the forms of an
//! inadmissible ARN), and `bound_clause_precedes_the_grammar_clause` covers two-clause
//! refusals of OTHER members arriving in a request body, a query parameter, a bound header and
//! a nested structure. The `@length` bound of `TaggableResource` — the only requirement a
//! label of more than ten thousand characters can break beside its expression, and the only
//! member of this model that carries a value past a bound in a URI LABEL — is covered here.
//!
//! The rows differ along what the rule generalises over: WHICH requirements the value broke,
//! WHICH end of the range it sits at (the published minimum, the published maximum, one past
//! it, twice it), whether the value is one the expression ADMITS (so the bound is the only
//! thing it broke), the FORM a value outside the expression takes (filler that is no ARN at
//! all, and an ARN whose resource type the alternation does not name), and whether the value's
//! characters outnumber its bytes. Every row is driven through all three operations bound to
//! that URI, so no clause is a property of one route.

use std::sync::Arc;

use smithy_server_runtime::MultiServiceRouter;

use crate::bound_clause_precedes_the_grammar_clause::at_most;
use crate::function_lifecycle::{router_on, ACCOUNT, REGION};
use crate::refusal_clause_order_and_grammar::{
    clause, envelope, grammar, message, text, VALIDATION_EXCEPTION,
};
use crate::taggable_resource_alternation::{
    call_tag_operation, RESOURCE_EXPRESSION, TAG_OPERATIONS,
};

/// The member path every clause about this label is stated at: the `Resource` member of the
/// three tag operations, as AWS names a member in a constraint clause.
const MEMBER: &str = "resource";

/// The `@length` minimum the member declares (`smithy_query(query="operation",
/// operation="ListTags")`: `Resource` targets `TaggableResource`, `@httpLabel @required`,
/// `@length {min: 1, max: 10000}`).
const RESOURCE_MIN: usize = 1;

/// The `@length` maximum the same member declares. See [`RESOURCE_MIN`].
const RESOURCE_MAX: usize = 10_000;

/// One two-byte character per code point, so a value of these is longer in BYTES than in
/// characters — which is what a `@length` bound counts.
const TWO_BYTE: &str = "é";

/// [`TWO_BYTE`] as a URI carries it.
const TWO_BYTE_ENCODED: &str = "%C3%A9";

/// One row: how a failing assertion names it, the label as it travels in the request URI,
/// the value the member therefore holds, and the clauses the refusal must state in order.
struct Row {
    label: &'static str,
    in_uri: String,
    held: String,
    clauses: Vec<String>,
}

/// A `Resource` of `characters` characters that the expression ADMITS: a function ARN whose
/// name segment — `function:[a-zA-Z0-9-_]+`, a run the alternation does not bound — is padded
/// to the length the row asks for.
fn admitted_arn(characters: usize) -> String {
    let prefix = format!("arn:aws:lambda:{REGION}:{ACCOUNT}:function:");
    let padding = characters.saturating_sub(prefix.chars().count());
    format!("{prefix}{}", "a".repeat(padding))
}

/// The clause a value the EXPRESSION refuses earns, quoting the expression this service
/// publishes for the member.
fn grammar_clause(held: &str) -> String {
    clause(held, MEMBER, &grammar(RESOURCE_EXPRESSION))
}

/// The clause a value past the member's `@length` MAXIMUM earns, quoting the maximum the
/// model declares.
fn bound_clause(held: &str) -> String {
    clause(
        held,
        MEMBER,
        &at_most(u32::try_from(RESOURCE_MAX).expect("the modelled maximum fits a u32")),
    )
}

/// `message` with the echoed value replaced by its length, so a failing assertion names the
/// clauses rather than reprinting tens of thousands of characters of filler.
fn clauses_of(message: &str, held: &str) -> String {
    message.replace(
        held,
        &format!("<the value, {} characters>", held.chars().count()),
    )
}

/// Drive `row` through all three operations bound to the shared URI and assert each answers
/// `400 ValidationException` whose whole message is the envelope over the row's clauses, with
/// every clause quoting the value whole.
async fn refusal_states_the_rows_clauses(router: &MultiServiceRouter, row: &Row) {
    for operation in TAG_OPERATIONS {
        let case = format!("{} on {}", row.label, operation.name);
        let answer = call_tag_operation(router, operation, &row.in_uri).await;
        assert_eq!(
            (answer.status, answer.error_code()),
            (400, VALIDATION_EXCEPTION.to_string()),
            "case {case:?}: expected 400 {VALIDATION_EXCEPTION}, got {} {}",
            answer.status,
            clauses_of(&text(&answer), &row.held)
        );
        let expected = envelope(&row.clauses);
        let reported = message(&answer);
        assert_eq!(
            reported,
            expected,
            "case {case:?}: expected {:?}, got {:?}",
            clauses_of(&expected, &row.held),
            clauses_of(&reported, &row.held)
        );
        // The value is quoted as the request carried it, so no clause carries the shortened
        // rendering a byte-bounded echo would leave behind.
        assert!(
            !reported.contains("bytes]"),
            "case {case:?}: expected every clause to quote the value whole, got {:?}",
            clauses_of(&reported, &row.held)
        );
    }
}

/// The values outside exactly ONE of the member's two requirements: inside the bound and
/// outside the expression at either end of the range, and past the bound while the expression
/// admits them.
fn one_clause_rows() -> Vec<Row> {
    let inside_in_characters = RESOURCE_MAX / 2;
    let at_the_minimum = "x".repeat(RESOURCE_MIN);
    let at_the_maximum = "x".repeat(RESOURCE_MAX);
    let admitted_past = admitted_arn(RESOURCE_MAX + 1);
    let admitted_far_past = admitted_arn(RESOURCE_MAX * 2 + 1);
    vec![
        Row {
            // At the published MINIMUM: inside the bound, so the expression is the only
            // requirement left to break.
            label: "at the published minimum, no ARN",
            in_uri: at_the_minimum.clone(),
            held: at_the_minimum.clone(),
            clauses: vec![grammar_clause(&at_the_minimum)],
        },
        Row {
            // At the published MAXIMUM: the bound admits a value OF that length, so this is
            // one clause too.
            label: "at the published maximum, no ARN",
            in_uri: at_the_maximum.clone(),
            held: at_the_maximum.clone(),
            clauses: vec![grammar_clause(&at_the_maximum)],
        },
        Row {
            // Fewer characters than the maximum but more BYTES than it: `@length` counts the
            // characters a string member holds, so the bound is not broken and the expression
            // is the only clause.
            label: "inside the published maximum in characters, past it in bytes",
            in_uri: TWO_BYTE_ENCODED.repeat(inside_in_characters),
            held: TWO_BYTE.repeat(inside_in_characters),
            clauses: vec![grammar_clause(&TWO_BYTE.repeat(inside_in_characters))],
        },
        Row {
            // A value the EXPRESSION admits, past the bound: the bound is the only requirement
            // it broke, so the refusal states that clause alone.
            label: "one past the published maximum, an ARN the expression admits",
            in_uri: admitted_past.clone(),
            held: admitted_past.clone(),
            clauses: vec![bound_clause(&admitted_past)],
        },
        Row {
            label: "twice the published maximum, an ARN the expression admits",
            in_uri: admitted_far_past.clone(),
            held: admitted_far_past.clone(),
            clauses: vec![bound_clause(&admitted_far_past)],
        },
    ]
}

/// The values outside BOTH requirements: past the maximum and outside the expression.
fn two_clause_rows() -> Vec<Row> {
    let one_past = "x".repeat(RESOURCE_MAX + 1);
    let far_past = "x".repeat(RESOURCE_MAX * 2 + 1);
    let two_byte_past = TWO_BYTE.repeat(RESOURCE_MAX + 1);
    // An ARN of a resource type the alternation does not name (`alias`), padded past the
    // maximum: a value well formed up to its resource field and still outside the expression.
    let alias_arn = format!(
        "arn:aws:lambda:{REGION}:{ACCOUNT}:alias:{}",
        "b".repeat(RESOURCE_MAX)
    );
    vec![
        Row {
            label: "one past the published maximum, no ARN",
            in_uri: one_past.clone(),
            held: one_past.clone(),
            clauses: vec![bound_clause(&one_past), grammar_clause(&one_past)],
        },
        Row {
            // Twice the bound: the count and the clauses are the same two, and each still
            // quotes the value whole however long it is.
            label: "twice the published maximum, no ARN",
            in_uri: far_past.clone(),
            held: far_past.clone(),
            clauses: vec![bound_clause(&far_past), grammar_clause(&far_past)],
        },
        Row {
            label: "past the published maximum, an ARN of a type the alternation omits",
            in_uri: alias_arn.clone(),
            held: alias_arn.clone(),
            clauses: vec![bound_clause(&alias_arn), grammar_clause(&alias_arn)],
        },
        Row {
            // The bound is broken by the CHARACTERS the member holds, and both clauses quote
            // them whole.
            label: "one past the published maximum in characters, in two-byte characters",
            in_uri: TWO_BYTE_ENCODED.repeat(RESOURCE_MAX + 1),
            held: two_byte_past.clone(),
            clauses: vec![
                bound_clause(&two_byte_past),
                grammar_clause(&two_byte_past),
            ],
        },
    ]
}

/// RULE: a `Resource` label outside exactly one of its member's two requirements is refused
/// `400 ValidationException` stating exactly that one clause — the expression's for a value
/// the bound admits, the bound's for a value the expression admits — whichever of the three
/// operations bound to that URI refused it.
#[tokio::test]
async fn a_resource_outside_one_requirement_is_refused_for_that_requirement_alone() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for row in one_clause_rows() {
        refusal_states_the_rows_clauses(&router, &row).await;
    }
}

/// RULE: a `Resource` label past its member's `@length` maximum that the member's `@pattern`
/// does not admit either is refused `400 ValidationException` whose message counts BOTH broken
/// requirements and states both clauses — the bound before the expression — each quoting the
/// value the request carried whole, whichever of the three operations refused it.
#[tokio::test]
async fn a_resource_outside_both_requirements_is_refused_for_both_in_one_envelope() {
    let engine = Arc::new(engine::InMemoryEngine::new());
    let router = router_on(&engine);

    for row in two_clause_rows() {
        refusal_states_the_rows_clauses(&router, &row).await;
    }
}
