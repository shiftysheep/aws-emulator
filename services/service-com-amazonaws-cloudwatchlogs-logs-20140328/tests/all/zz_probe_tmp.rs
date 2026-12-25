// SPDX-License-Identifier: CC0-1.0

//! Probes of the query strings the Logs Insights QL compiler must still ACCEPT once it refuses a
//! call written over an operand the grammar does not admit there, read over the compiler itself
//! (`query_compile::compile`) rather than over the wire.
//!
//! The rule under test: the operand rules narrow WHICH text a call may be written over; they
//! refuse nothing else. A SIGN is an operator of the language's arithmetic wherever an
//! expression is written, a LITERAL is the operand of every function written over a value, the
//! `*` is the operand of the one signature the language writes it in, and a command that makes
//! an ephemeral field of its own defines it once per pipeline — so each of those queries
//! compiles.
//!
//! The wire-level counterpart — WHAT the refusal of each fault states and WHERE it points — is
//! in [`crate::insights_refused_operand_diagnostics`].

use service_com_amazonaws_cloudwatchlogs_logs_20140328::state::query_compile::compile;

/// RULE: a sign, a literal and the all-records operand each compile where the language writes
/// them.
#[test]
fn an_operand_the_language_writes_is_not_refused_as_one_it_does_not() {
    // (case, the query string)
    let cases: Vec<(&str, &str)> = vec![
        (
            "the all-records operand in the one signature written over it",
            "stats count(*) as n",
        ),
        (
            "that operand beside aggregations written over fields",
            "stats count(*) as n, sum(ms) as total by svc",
        ),
        (
            "a star inside the glob a parse command extracts with",
            r#"parse @message "svc=*" as svc"#,
        ),
        (
            "a star inside the regular expression a filter matches with",
            r"filter @message like /a*b/",
        ),
        (
            "a negative number a comparison compares against",
            "fields ms | filter ms > -1",
        ),
        (
            "a negative number an arithmetic function is written over",
            "fields greatest(ms, -1) as g",
        ),
        (
            "a string literal a string function is written over",
            "fields strlen('abc') as n",
        ),
        (
            "string literals a general function is written over",
            "fields concat('a', 'b') as k",
        ),
        (
            "a string literal a selection compares a field against",
            "filter svc = 'api'",
        ),
        (
            "a field reference a function written over a field takes",
            "fields unmask(@message) as revealed",
        ),
        (
            "a presence test of a field",
            "fields ispresent(tier) as present",
        ),
        (
            "the command that makes a field of its own, written once",
            "pattern @message | anomaly",
        ),
        (
            "a row bound that counts log events",
            "fields @message | limit 5",
        ),
    ];
    for (case, query) in cases {
        let compiled = compile(query);
        assert!(
            compiled.is_ok(),
            "case {case:?}: the query {query:?} compiles, got {compiled:?}"
        );
    }
}
