// SPDX-License-Identifier: CC0-1.0

//! What a `ValidationException` quotes when a LISTING is handed a pagination marker past
//! the ceiling its own member declares.
//!
//! Every paginated listing of this service takes a resume marker, and the member declares
//! its own `@length` maximum — 256 for `NextMarker` and 1024 for `EventNextMarker`
//! (`smithy_query(query="operation",operation="ListAPIKeys,ListEventActors")`). A marker
//! past that ceiling is refused with the clause WAF's request validator words for a
//! member-constraint failure,
//! `Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must have
//! length less than or equal to <max>`, and `<value>` is the marker the caller SENT,
//! whole: a client that round-trips markers logs, matches or displays the refused one, so
//! a clause that quotes a prefix of it with a byte count in place of the tail names a
//! marker no caller ever sent.
//!
//! The sibling suite `validation_clause_quotes_the_submitted_value` states the same rule
//! over the members of four other operations; this one states it over the PAGINATION
//! marker of every listing the model gives one a ceiling for, because each listing words
//! the refusal of its own marker and only the shared renderer keeps them identical. The
//! rows span what the rule generalises over: the operation, both ceilings the model
//! declares, how far past the ceiling the marker is (one character, a multiple of it),
//! whether its characters are single- or multi-byte — the case a byte-bounded echo cuts
//! mid-character — and whether they are the very characters the clause and its envelope
//! delimit with ([`DELIMITING_CHARACTERS`]).
//!
//! Every call goes through the same front door a real client uses (the `Waf` harness in
//! `web_acl_lifecycle`), so what these tests observe is what an SDK observes.

use serde_json::{json, Value};
use service_com_amazonaws_wafv2_awswaf_20190729::state::SCOPE_REGIONAL;

use crate::parameter_validation::{error_code, error_message};
use crate::web_acl_lifecycle::Waf;

/// The error code a member-constraint failure carries.
const VALIDATION_EXCEPTION: &str = "ValidationException";

/// The member path every clause below names: `NextMarker` in the lowerCamel spelling a
/// clause uses.
const MARKER_MEMBER: &str = "nextMarker";

/// The ceiling `NextMarker` declares, which is the marker member of every listing here
/// but one (`smithy_query(query="shape",shape="NextMarker")` → `@length(1..256)`).
const MARKER_MAX: usize = 256;

/// The ceiling `EventNextMarker` declares, the marker member of `ListEventActors`
/// (`smithy_query(query="shape",shape="EventNextMarker")` → `@length(1..1024)`).
const EVENT_MARKER_MAX: usize = 1024;

/// Characters the clause and the envelope carrying it DELIMIT with: the single quote a
/// clause wraps the value in, the double quote and backslash a JSON string is delimited and
/// escaped with, the braces and ampersand an envelope is structured with, and the angle
/// brackets. Repeated, they make a marker past the ceiling whose every character has to
/// survive being quoted into the clause and serialized into the body — so the clause reports
/// the marker the caller sent rather than a value its own punctuation broke apart, and the
/// body still parses. No whitespace, so the member's `@pattern(\S)` is satisfied and the
/// length is the only constraint at fault.
const DELIMITING_CHARACTERS: &str = "\"'\\{}<>&";

/// A `TimeWindow` whose members are both well-formed, for the one listing of this suite
/// whose input requires one (`ListEventActors`). The window is legal so the marker is the
/// only member at fault.
fn time_window() -> Value {
    json!({ "StartTime": 1_767_225_600_i64, "EndTime": 1_767_229_200_i64 })
}

/// The request body `operation` is driven with, carrying `marker` at `NextMarker` and
/// every member the operation REQUIRES beside it.
fn listing_body(operation: &str, marker: &str) -> Value {
    let mut body = json!({ "Scope": SCOPE_REGIONAL, "NextMarker": marker });
    if operation == "ListEventActors" {
        if let Some(members) = body.as_object_mut() {
            members.insert("TimeWindow".to_string(), time_window());
        }
    }
    body
}

/// One row: what it is, the listing driven, the ceiling its marker member declares, and
/// the marker the request carries.
struct Row {
    case: &'static str,
    operation: &'static str,
    max: usize,
    marker: String,
}

/// The rows: every listing this service words a marker refusal for, with the ceiling its
/// own member declares and a marker past it.
///
/// Each listing appears once, so the eight of them together span the operation; the marker
/// of each spans the other axes — one character past the ceiling, a multiple of it, and
/// characters whose BYTE count is twice their character count.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a managed-rule-group listing marker one character past its ceiling",
            operation: "ListAvailableManagedRuleGroups",
            max: MARKER_MAX,
            marker: "k".repeat(MARKER_MAX + 1),
        },
        Row {
            case: "an event-actor listing marker one character past its larger ceiling",
            operation: "ListEventActors",
            max: EVENT_MARKER_MAX,
            marker: "e".repeat(EVENT_MARKER_MAX + 1),
        },
        Row {
            case: "an API key listing marker four times its ceiling",
            operation: "ListAPIKeys",
            max: MARKER_MAX,
            marker: "a".repeat(4 * MARKER_MAX),
        },
        Row {
            case: "an IP set listing marker whose characters are multi-byte",
            operation: "ListIPSets",
            max: MARKER_MAX,
            marker: "é".repeat(MARKER_MAX + 1),
        },
        Row {
            case: "a logging-configuration listing marker one character past its ceiling",
            operation: "ListLoggingConfigurations",
            max: MARKER_MAX,
            marker: "l".repeat(MARKER_MAX + 1),
        },
        Row {
            case: "a regex-pattern-set listing marker a long way past its ceiling",
            operation: "ListRegexPatternSets",
            max: MARKER_MAX,
            marker: "r".repeat(16 * MARKER_MAX),
        },
        Row {
            case: "a rule-group listing marker a few characters past its ceiling",
            operation: "ListRuleGroups",
            max: MARKER_MAX,
            marker: "g".repeat(MARKER_MAX + 44),
        },
        Row {
            case: "a managed-rule-set listing marker one character past its ceiling",
            operation: "ListManagedRuleSets",
            max: MARKER_MAX,
            marker: "s".repeat(MARKER_MAX + 1),
        },
        Row {
            case: "a marker built from the characters the clause and its envelope delimit with",
            operation: "ListIPSets",
            max: MARKER_MAX,
            marker: DELIMITING_CHARACTERS.repeat(33),
        },
    ]
}

/// RULE: a listing handed a marker past the ceiling its member declares answers the clause
/// WAF words for that constraint, quoting the marker the request carried WHOLE and naming
/// the member's own modelled maximum.
#[tokio::test]
async fn a_listing_marker_past_its_ceiling_is_quoted_whole() {
    let waf = Waf::new();
    for row in rows() {
        let body = waf
            .refused(
                row.operation,
                listing_body(row.operation, &row.marker),
                VALIDATION_EXCEPTION,
                row.case,
            )
            .await;
        let expected = format!(
            "1 validation error detected: Value '{}' at '{MARKER_MEMBER}' failed to satisfy \
             constraint: Member must have length less than or equal to {}",
            row.marker, row.max
        );
        let actual = error_message(&body);
        assert_eq!(
            actual, expected,
            "case {:?}: expected {expected:?}, got {actual:?}",
            row.case
        );
    }
}

/// The ceiling itself: a marker of exactly the published width draws no length clause,
/// and the SAME marker one character longer draws it — so the refusal is pinned to the
/// member's modelled maximum rather than to some width near it.
///
/// A marker of the published width is not a position any listing holds, so the call is
/// answered either with a page or with the modelled bad-parameter refusal a marker this
/// service never ISSUED earns; what may not happen is a `ValidationException` about the
/// member's length. Asserting the error CODE as well as the clause is what keeps the
/// on-the-ceiling half from passing because the call failed for some other reason.
#[tokio::test]
async fn a_listing_marker_refusal_is_pinned_to_the_published_ceiling() {
    let waf = Waf::new();
    // Both ceilings the model declares, each on a listing that declares it, and each
    // with the character width the member's own maximum states.
    let cases: Vec<(&str, &str, usize, char)> = vec![
        (
            "a marker at the 256-character ceiling",
            "ListIPSets",
            MARKER_MAX,
            'k',
        ),
        (
            "a multi-byte marker at the 256-character ceiling",
            "ListRuleGroups",
            MARKER_MAX,
            'é',
        ),
        (
            "an event-actor marker at the 1024-character ceiling",
            "ListEventActors",
            EVENT_MARKER_MAX,
            'e',
        ),
    ];
    for (case, operation, max, filler) in cases {
        let on_the_ceiling: String = std::iter::repeat_n(filler, max).collect();
        let (status, body) = waf
            .call(operation, listing_body(operation, &on_the_ceiling))
            .await;
        let code = error_code(&body);
        assert!(
            !error_message(&body).contains("Member must have length less than or equal to")
                && !code.ends_with(VALIDATION_EXCEPTION),
            "case {case:?}: a marker on the ceiling must draw no length clause, got status \
             {status} and body {body}"
        );
        // One character more is past the ceiling, and that is what the clause is for.
        let past_the_ceiling: String = std::iter::repeat_n(filler, max + 1).collect();
        let refused = waf
            .refused(
                operation,
                listing_body(operation, &past_the_ceiling),
                VALIDATION_EXCEPTION,
                case,
            )
            .await;
        let expected = format!(
            "1 validation error detected: Value '{past_the_ceiling}' at '{MARKER_MEMBER}' \
             failed to satisfy constraint: Member must have length less than or equal to {max}"
        );
        let actual = error_message(&refused);
        assert_eq!(
            actual, expected,
            "case {case:?}: one character past the ceiling must draw the clause, expected \
             {expected:?}, got {actual:?}"
        );
    }
}

/// RULE, where the request breaks a SECOND constraint: the marker is still quoted whole,
/// beside the clause the other member earns, and the envelope counts both.
///
/// A message is bounded as a whole rather than value by value, so a request that earns two
/// clauses is the case where a per-clause share of that bound could cut a marker a single
/// clause would quote whole.
#[tokio::test]
async fn a_marker_is_quoted_whole_beside_another_members_clause() {
    let case = "a marker past its ceiling beside a limit outside its range";
    let waf = Waf::new();
    let marker = "m".repeat(MARKER_MAX + 1);
    // `Limit` targets `PaginationLimit` `@range(1..100)`
    // (`smithy_query(query="operation",operation="ListIPSets")`), so a limit of 0 earns a
    // clause of its own beside the marker's.
    let (status, body) = waf
        .call(
            "ListIPSets",
            json!({ "Scope": SCOPE_REGIONAL, "NextMarker": &marker, "Limit": 0 }),
        )
        .await;
    let message = error_message(&body);
    assert_eq!(
        status, 400,
        "case {case:?}: expected a refusal, got status {status} and body {body}"
    );
    assert!(
        message.starts_with("2 validation errors detected: "),
        "case {case:?}: expected an envelope counting both clauses, got {message:?}"
    );
    let quoted = format!("Value '{marker}' at '{MARKER_MEMBER}'");
    assert!(
        message.contains(&quoted),
        "case {case:?}: expected the whole marker quoted at {MARKER_MEMBER:?}, got \
         {message:?}"
    );
}
