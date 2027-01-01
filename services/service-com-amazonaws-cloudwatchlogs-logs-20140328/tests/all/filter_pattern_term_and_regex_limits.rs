// SPDX-License-Identifier: CC0-1.0

//! What the filter-and-pattern syntax ADMITS, and what a pattern it admits MATCHES, over the
//! operations that run a `filterPattern` — end to end over the wire.
//!
//! The rules under test:
//!
//! * a BARE term is one WORD of the log event's message (a run of alphanumerics and
//!   underscores), while a `"…"` term is the TEXT it spells wherever in the message that text
//!   sits — which is why the syntax has a term carrying any other character spelled in double
//!   quotes, and why a bare term carrying the `-` of a dashed identifier is admitted and
//!   equals no word;
//! * a `%…%` regular expression is written from the subset's own characters — ASCII
//!   alphanumerics and the symbols the subset lists — so a literal carrying anything else is
//!   refused naming the literal as far as the reader got, rather than compiled;
//! * ONE filter pattern carries at most two regular expressions, whatever form spells them;
//! * a `$.path` bracket group spells an element selector or a member NAME in single quotes —
//!   which is how a path reaches a key carrying a period — and one path carries at most one
//!   `[*]` array wildcard;
//! * a `[ … ]` field list declares each field once, so a list repeating one (the `...`
//!   wildcard included) is refused naming that field;
//! * a pattern runs over the message AS THE READ SERVES IT, so a term drawn from a value a
//!   data protection policy masked selects the event only for a read that asked to unmask.
//!
//! Every table's rows differ along what its rule generalises over: where the term sits in the
//! message (a whole word, inside a longer word, across a separator), how it is spelled (bare,
//! quoted, prefixed `-` or `?`), which character a regular expression carries (a listed
//! symbol, an unlisted one, a multibyte one), how many expressions the pattern holds (none
//! through one past the quota), which bracket group a selector carries (a position, the
//! wildcard, a quoted name, a double-quoted one), and which field a list repeats.
//!
//! The syntax belongs to the service rather than to one operation, so the refusals are
//! asserted through `FilterLogEvents`, `TestMetricFilter` and `PutMetricFilter` alike.

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, Logs};

/// The log group every search below runs over.
const GROUP: &str = "/aws/emulator/pattern-limits";
/// Its one stream — which stream an event sits in is not what these rules are about.
const STREAM: &str = "events";

/// The modelled client error every pattern the syntax does not admit is refused as.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The regular expressions one filter pattern may carry. Source: `PutMetricFilter`'s own
/// documentation — "there is a quota of two regular expression patterns within a single
/// filter pattern".
const MAX_REGEX_PER_PATTERN: usize = 2;

/// The group, its stream and `messages`, stamped one millisecond apart in the order given.
async fn given_events(logs: &Logs, group: &str, messages: &[&str]) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": STREAM}),
    )
    .await;
    let at = base_ms();
    let events: Vec<(i64, &str)> = messages
        .iter()
        .enumerate()
        .map(|(index, message)| (at + i64::try_from(index).expect("a small offset"), *message))
        .collect();
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": group,
            "logStreamName": STREAM,
            "logEvents": batch(&events),
        }),
    )
    .await;
}

/// The messages a `filterPattern` selects, in the order the search reported them.
async fn selected(logs: &Logs, case: &str, pattern: &str) -> Vec<String> {
    let answer = logs
        .ok(
            "FilterLogEvents",
            &json!({"logGroupName": GROUP, "filterPattern": pattern}),
        )
        .await;
    answer["events"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case}: a search answers events, got {answer}"))
        .iter()
        .map(|event| {
            event["message"]
                .as_str()
                .unwrap_or_else(|| panic!("case {case}: an event carries a message, got {event}"))
                .to_string()
        })
        .collect()
}

/// The request body each operation that RUNS a pattern takes for one `filterPattern`.
fn body_for(operation: &str, pattern: &str, filter_name: &str) -> Value {
    match operation {
        "FilterLogEvents" => json!({"logGroupName": GROUP, "filterPattern": pattern}),
        "TestMetricFilter" => {
            json!({"filterPattern": pattern, "logEventMessages": ["anything at all"]})
        }
        _ => json!({
            "logGroupName": GROUP,
            "filterName": filter_name,
            "filterPattern": pattern,
            "metricTransformations": [{
                "metricName": "Events",
                "metricNamespace": "Emulator/PatternLimits",
                "metricValue": "1",
            }],
        }),
    }
}

/// The operations a pattern is asserted through: the two that RUN one over events and the
/// write that CONFIGURES one.
const OPERATIONS: [&str; 3] = ["FilterLogEvents", "TestMetricFilter", "PutMetricFilter"];

/// The operations that RUN a pattern over log event messages. A term of an UNSTRUCTURED
/// pattern is read by whichever side runs it — a configuration write is held to the pattern's
/// structure and to the conditions of its STRUCTURED forms
/// (`filter_pattern::validate_configured_pattern`) — so a term-level refusal is asserted
/// through these two.
const RUNNING_OPERATIONS: [&str; 2] = ["FilterLogEvents", "TestMetricFilter"];

/// The messages the term table is run over: the same order number written as one hyphenated
/// token, inside a longer token, split across a space, and in another case, plus a word
/// carrying an underscore.
const TERM_MESSAGES: [&str; 5] = [
    "order-17 shipped",
    "reorder-1700 queued",
    "order 17 received",
    "cache_warm complete",
    "ORDER-17 SHIPPED",
];

/// One row of the term table: the pattern, and the indexes into [`TERM_MESSAGES`] it selects.
struct Term {
    case: &'static str,
    pattern: &'static str,
    selects: &'static [usize],
}

/// The term table.
const TERMS: [Term; 9] = [
    Term {
        case: "a bare word the message carries as a word of its own",
        pattern: "shipped",
        selects: &[0],
    },
    Term {
        case: "a bare word that sits only inside a longer word",
        pattern: "eorder",
        selects: &[],
    },
    Term {
        case: "a bare term carrying a hyphen, which equals no word",
        pattern: "order-17",
        selects: &[],
    },
    Term {
        case: "the same term quoted, which is the text it spells",
        pattern: "\"order-17\"",
        selects: &[0, 1],
    },
    Term {
        case: "a quoted term carrying a space, which is one phrase",
        pattern: "\"order 17\"",
        selects: &[2],
    },
    Term {
        case: "a bare word carrying an underscore",
        pattern: "cache_warm",
        selects: &[3],
    },
    Term {
        case: "a bare word differing only in case, the syntax being case sensitive",
        pattern: "SHIPPED",
        selects: &[4],
    },
    Term {
        case: "a required bare word beside an excluded one",
        pattern: "order -shipped",
        selects: &[2],
    },
    Term {
        case: "the alternative prefix on a quoted and a bare term",
        pattern: "?\"order-17\" ?cache_warm",
        selects: &[0, 1, 3],
    },
];

/// A bare term is one WORD of the message and a quoted term is the text it spells.
#[tokio::test]
async fn a_bare_term_is_a_word_and_a_quoted_term_is_the_text_it_spells() {
    let logs = Logs::new();
    given_events(&logs, GROUP, &TERM_MESSAGES).await;

    for row in &TERMS {
        let case = row.case;
        let expected: Vec<String> = row
            .selects
            .iter()
            .map(|index| TERM_MESSAGES[*index].to_string())
            .collect();
        let found = selected(&logs, case, row.pattern).await;
        assert_eq!(
            found, expected,
            "case {case:?} with pattern {:?}: expected the messages {expected:?}, got {found:?}",
            row.pattern
        );
    }
}

/// One row of the expression table: the body between the `%` delimiters, and the term a
/// refusal names — `None` for a body the subset admits.
struct Expression {
    case: &'static str,
    body: &'static str,
    refused_term: Option<&'static str>,
}

/// The expression table. The admitted rows carry the subset's operators and the punctuation a
/// matched value spells; the refused ones carry a symbol the subset lists nowhere and
/// characters outside ASCII altogether.
const EXPRESSIONS: [Expression; 9] = [
    Expression {
        case: "a character class and a quantifier",
        body: "ERR[0-9]+",
        refused_term: None,
    },
    Expression {
        case: "a group, a flag and an alternation",
        body: "(?i)(error|warn)",
        refused_term: None,
    },
    Expression {
        case: "anchors with a path and a colon",
        body: "^GET /v1/items:[0-9]{2}$",
        refused_term: None,
    },
    Expression {
        case: "an escaped dot and a repetition count",
        body: r"v1\.[0-9]{1,2}",
        refused_term: None,
    },
    Expression {
        case: "an exclamation mark, which the subset lists nowhere",
        body: "Halt!",
        refused_term: Some("%Halt!"),
    },
    Expression {
        case: "a backtick after an admitted run",
        body: "up`time",
        refused_term: Some("%up`"),
    },
    Expression {
        case: "a tilde where the expression opens",
        body: "~home",
        refused_term: Some("%~"),
    },
    Expression {
        case: "a multibyte character inside a word",
        body: "café",
        refused_term: Some("%café"),
    },
    Expression {
        case: "a multibyte character outside the Latin script",
        body: "日本",
        refused_term: Some("%日"),
    },
];

/// A `%…%` literal is written from the characters the regular-expression subset admits: one
/// carrying any other character is refused, by every operation that RUNS a pattern, naming
/// the literal as far as the reader got — and a literal the subset admits is RUN.
#[tokio::test]
async fn a_regular_expression_carries_only_the_characters_the_subset_admits() {
    let logs = Logs::new();
    given_events(&logs, GROUP, &TERM_MESSAGES).await;

    for (index, row) in EXPRESSIONS.iter().enumerate() {
        let case = row.case;
        let pattern = format!("%{}%", row.body);
        match row.refused_term {
            Some(term) => {
                let expected = format!("Invalid character(s) in term '{term}'");
                for operation in RUNNING_OPERATIONS {
                    let body = body_for(operation, &pattern, &format!("expression-{index}"));
                    let (code, message) = logs.refusal(operation, &body).await;
                    assert_eq!(
                        code, INVALID_PARAMETER,
                        "case {case:?} on {operation}: expected {INVALID_PARAMETER}, got {code} \
                         with {message:?}"
                    );
                    assert_eq!(
                        message, expected,
                        "case {case:?} on {operation}: expected {expected:?}, got {message:?}"
                    );
                }
            }
            None => {
                let found = selected(&logs, case, &pattern).await;
                assert!(
                    found
                        .iter()
                        .all(|message| TERM_MESSAGES.contains(&message.as_str())),
                    "case {case:?}: an admitted expression is run over the group's own events, \
                     got {found:?}"
                );
            }
        }
    }

    // An admitted expression is RUN rather than merely accepted: it reads a run of characters
    // inside one word, which is what a bare term cannot.
    let case = "an expression matching inside a word";
    let found = selected(&logs, case, "%order-1[0-9]+%").await;
    assert_eq!(
        found,
        vec![
            TERM_MESSAGES[0].to_string(),
            TERM_MESSAGES[1].to_string(),
        ],
        "case {case:?}: expected the two messages carrying the run, got {found:?}"
    );
}

/// One filter pattern carries at most two regular expressions, whichever form spells them —
/// and one past the quota is refused by every operation that reads a pattern, in ONE sentence
/// that states the quota, because the quota is one rule rather than one per operation.
#[tokio::test]
async fn a_filter_pattern_carries_at_most_two_regular_expressions() {
    let logs = Logs::new();
    given_events(&logs, GROUP, &TERM_MESSAGES).await;

    // (case, pattern, how many expressions it carries) — across the unstructured, the
    // space-delimited and the JSON form, from none through one past the quota.
    let rows: [(&str, &str, usize); 6] = [
        ("an unstructured pattern with no expression", "shipped", 0),
        ("an unstructured pattern with one", "%ship%", 1),
        ("an unstructured pattern with two", "%ship% %order%", 2),
        ("an unstructured pattern with three", "%a% %b% %c%", 3),
        (
            "a space-delimited pattern with three",
            "[w1 = %^order%, w2 = %ship%, w3 = %ed$%]",
            3,
        ),
        (
            "a JSON pattern with three",
            r#"{ $.zone = %^west% && $.tier = %^go% && $.role = %ed% }"#,
            3,
        ),
    ];

    // Every refusal the table earns, so the sentence can be held to being ONE sentence rather
    // than to a literal this suite spells out beside the implementation.
    let mut refusals: Vec<(String, String)> = Vec::new();
    for (index, (case, pattern, carried)) in rows.iter().enumerate() {
        for operation in OPERATIONS {
            let body = body_for(operation, pattern, &format!("quota-{index}"));
            if *carried <= MAX_REGEX_PER_PATTERN {
                let (status, said) = logs.call(operation, &body).await;
                assert_eq!(
                    status, 200,
                    "case {case:?} on {operation}: a pattern within the quota is read, got \
                     {status} with {said}"
                );
            } else {
                let (code, message) = logs.refusal(operation, &body).await;
                assert_eq!(
                    code, INVALID_PARAMETER,
                    "case {case:?} on {operation}: expected {INVALID_PARAMETER}, got {code} with \
                     {message:?}"
                );
                assert!(
                    message.contains(&MAX_REGEX_PER_PATTERN.to_string()),
                    "case {case:?} on {operation}: the refusal states the quota, got {message:?}"
                );
                refusals.push((format!("{case} on {operation}"), message));
            }
        }
    }
    let (first_case, first) = refusals
        .first()
        .cloned()
        .expect("the table refuses at least one pattern");
    for (case, message) in &refusals {
        assert_eq!(
            *message, first,
            "case {case:?}: the quota is refused in the same words as {first_case:?}, got \
             {message:?}"
        );
    }
}

/// The JSON documents the selector table is run over: a key carrying a period, a nested
/// object under such a key, and an array of arrays.
const DOCUMENTS: [&str; 3] = [
    r#"{"my.key":"v","plain":"p"}"#,
    r#"{"outer.name":{"inner":"deep"}}"#,
    r#"{"items":[{"tags":["red","blue"]},{"tags":["green"]}]}"#,
];

/// A bracket group spells an element selector or a quoted member NAME, and a path carries at
/// most one array wildcard.
#[tokio::test]
async fn a_bracket_group_spells_an_element_selector_or_a_quoted_member_name() {
    let logs = Logs::new();
    given_events(&logs, GROUP, &DOCUMENTS).await;

    // (case, pattern, the documents it selects)
    let admitted: [(&str, &str, &[usize]); 4] = [
        (
            "a quoted member name whose key carries a period",
            r#"{ $.['my.key'] = "v" }"#,
            &[0],
        ),
        (
            "a quoted member name followed by a further member",
            r#"{ $.['outer.name'].inner = "deep" }"#,
            &[1],
        ),
        (
            "one array wildcard, which holds when one element satisfies it",
            r#"{ $.items[*].tags[0] = "green" }"#,
            &[2],
        ),
        (
            "a bare member name beside a quoted one",
            r#"{ $.plain = "p" }"#,
            &[0],
        ),
    ];
    for (case, pattern, selects) in admitted {
        let expected: Vec<String> = selects
            .iter()
            .map(|index| DOCUMENTS[*index].to_string())
            .collect();
        let found = selected(&logs, case, pattern).await;
        assert_eq!(
            found, expected,
            "case {case:?} with pattern {pattern:?}: expected {expected:?}, got {found:?}"
        );
    }

    // (case, pattern, the refusal it earns)
    let wildcards = "Your filter pattern has a JSON path selector that exceeds the maximum of 1 \
                     wildcard allowed per json selector."
        .to_string();
    // The fixed text for a pattern the service cannot read, per the kind of pattern the
    // member carries: a metric filter's is named as such, every other sentence is one text
    // for either member.
    let unreadable = "Invalid filter pattern";
    let refused: [(&str, &str, String); 4] = [
        (
            "a member name spelled in double quotes, which delimit a string instead",
            r#"{ $.["my.key"] = "v" }"#,
            "Invalid character(s) in term '$.[\"'".to_string(),
        ),
        (
            "a second wildcard across two segments",
            r#"{ $.items[*].tags[*] = "red" }"#,
            wildcards.clone(),
        ),
        (
            "a second wildcard applied in a row",
            r#"{ $.items[*][*] = "red" }"#,
            wildcards.clone(),
        ),
        (
            "a bracket group that spells neither a position nor a name",
            r#"{ $.items[x] = "red" }"#,
            unreadable.to_string(),
        ),
    ];
    for (index, (case, pattern, expected)) in refused.iter().enumerate() {
        for operation in OPERATIONS {
            let expected = if operation != "FilterLogEvents" && expected.as_str() == unreadable {
                "Invalid metric filter pattern".to_string()
            } else {
                expected.clone()
            };
            let body = body_for(operation, pattern, &format!("selector-{index}"));
            let (code, message) = logs.refusal(operation, &body).await;
            assert_eq!(
                code, INVALID_PARAMETER,
                "case {case:?} on {operation}: expected {INVALID_PARAMETER}, got {code} with \
                 {message:?}"
            );
            assert_eq!(
                message, expected,
                "case {case:?} on {operation}: expected {expected:?}, got {message:?}"
            );
        }
    }
}

/// A space-delimited field list declares each field once: a list repeating one is refused
/// naming the field it repeated, and a list naming each once is read.
#[tokio::test]
async fn a_field_list_declares_each_field_once() {
    let logs = Logs::new();
    given_events(&logs, GROUP, &TERM_MESSAGES).await;

    // (case, pattern, the field the refusal names — `None` for a list the syntax admits)
    let rows: [(&str, &str, Option<&str>); 5] = [
        ("a list naming each field once", "[w1, w2]", None),
        (
            "a list naming each field once beside the wildcard",
            "[w1, ..., w2]",
            None,
        ),
        ("a list using the wildcard twice", "[a, ..., b, ..., c]", Some("...")),
        ("a list naming one field twice", "[w1, w2, w1]", Some("w1")),
        (
            "a list naming one field twice with a condition on it",
            "[level = ERROR, level]",
            Some("level"),
        ),
    ];

    for (index, (case, pattern, duplicate)) in rows.iter().enumerate() {
        for operation in OPERATIONS {
            let body = body_for(operation, pattern, &format!("list-{index}"));
            match duplicate {
                Some(field) => {
                    let expected = format!("Duplicate field '{field}'");
                    let (code, message) = logs.refusal(operation, &body).await;
                    assert_eq!(
                        code, INVALID_PARAMETER,
                        "case {case:?} on {operation}: expected {INVALID_PARAMETER}, got {code} \
                         with {message:?}"
                    );
                    assert_eq!(
                        message, expected,
                        "case {case:?} on {operation}: expected {expected:?}, got {message:?}"
                    );
                }
                None => {
                    let (status, said) = logs.call(operation, &body).await;
                    assert_eq!(
                        status, 200,
                        "case {case:?} on {operation}: a list naming each field once is read, \
                         got {status} with {said}"
                    );
                }
            }
        }
    }
}

/// The group the masked search runs over — its own, because a data protection policy belongs
/// to the one log group it was put on.
const MASKED_GROUP: &str = "/aws/emulator/pattern-masked";

/// A policy masking the one managed data identifier the message below carries, in the form
/// `PutDataProtectionPolicy$policyDocument` documents.
fn masking_policy() -> String {
    let identifiers = vec!["arn:aws:dataprotection::aws:data-identifier/EmailAddress"];
    json!({
        "Name": "pattern-limits-masking",
        "Version": "2021-06-01",
        "Statement": [
            {
                "Sid": "audit",
                "DataIdentifier": identifiers,
                "Operation": {"Audit": {"FindingsDestination": {}}},
            },
            {
                "Sid": "mask",
                "DataIdentifier": identifiers,
                "Operation": {"Deidentify": {"MaskConfig": {}}},
            },
        ],
    })
    .to_string()
}

/// The pattern runs over the message AS THE READ SERVES IT: a term drawn from a masked value
/// selects the event only for a read that asked to unmask, while a term drawn from the text
/// the policy left alone selects it either way.
#[tokio::test]
async fn a_term_from_masked_text_selects_the_event_only_for_an_unmasked_read() {
    let logs = Logs::new();
    let ingested = "ticket-001 contact amy@example.com done";
    logs.ok("CreateLogGroup", &json!({"logGroupName": MASKED_GROUP}))
        .await;
    logs.ok(
        "PutDataProtectionPolicy",
        &json!({"logGroupIdentifier": MASKED_GROUP, "policyDocument": masking_policy()}),
    )
    .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": MASKED_GROUP, "logStreamName": STREAM}),
    )
    .await;
    logs.ok(
        "PutLogEvents",
        &json!({
            "logGroupName": MASKED_GROUP,
            "logStreamName": STREAM,
            "logEvents": batch(&[(base_ms(), ingested)]),
        }),
    )
    .await;

    // What the read serves with no `unmask`: the de-identified message.
    let read = logs
        .ok(
            "FilterLogEvents",
            &json!({"logGroupName": MASKED_GROUP, "filterPattern": ""}),
        )
        .await;
    let masked = read["events"][0]["message"]
        .as_str()
        .unwrap_or_else(|| panic!("the group's one event carries a message, got {read}"))
        .to_string();
    assert_ne!(
        masked, ingested,
        "case the policy in force: the read serves the de-identified message, got {masked:?}"
    );

    // (case, pattern, whether the term is drawn from the masked value)
    let rows: [(&str, &str, bool); 4] = [
        ("a quoted term that is the masked value", "\"amy@example.com\"", true),
        ("a bare word of the masked value", "amy", true),
        ("an expression over the masked value", "%example\\.com%", true),
        ("a quoted term the policy left alone", "\"ticket-001\"", false),
    ];
    for (case, pattern, from_masked) in rows {
        for unmask in [false, true] {
            let answer = logs
                .ok(
                    "FilterLogEvents",
                    &json!({
                        "logGroupName": MASKED_GROUP,
                        "filterPattern": pattern,
                        "unmask": unmask,
                    }),
                )
                .await;
            let found: Vec<String> = answer["events"]
                .as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a search answers events, got {answer}"))
                .iter()
                .map(|event| event["message"].as_str().unwrap_or_default().to_string())
                .collect();
            let expected: Vec<String> = if from_masked && !unmask {
                Vec::new()
            } else if unmask {
                vec![ingested.to_string()]
            } else {
                vec![masked.clone()]
            };
            assert_eq!(
                found, expected,
                "case {case:?} with unmask {unmask}: expected {expected:?}, got {found:?}"
            );
        }
    }
}
