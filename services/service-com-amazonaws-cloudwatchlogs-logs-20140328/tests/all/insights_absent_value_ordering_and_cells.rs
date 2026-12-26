// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for what an Insights query does with a value a log event does NOT carry:
//! where a sort places it, which value a selection by sort order picks, and whether a row
//! carries a cell for it at all.
//!
//! The rules under test, each judged through `StartQuery` and the rows `GetQueryResults`
//! reports:
//!
//! * a `sort` orders a record carrying NO value for a key before every record that carries one,
//!   so an ascending sort opens with those records and a descending one closes with them, and a
//!   further key orders the ties of the one before it;
//! * `sortsFirst`/`sortsLast` pick the values standing at each end of the group's values read
//!   WITHOUT CASE, so a lower-case value can stand before an upper-case one;
//! * a `stats` aggregate no record of the group supplied a value for reports NO cell on that
//!   group's row — not an empty one and not a zero — so a reader can tell a group that has no
//!   value for the field from one whose value is zero or empty;
//! * a scalar function computing a value from the text of one subject answers nothing for a
//!   record carrying no value for that subject, so the projection defines no cell on it — while
//!   the functions that JUDGE what the field carries (`isPresent`, `isEmpty`, `coalesce` and the
//!   address tests) still answer for it.
//!
//! Every case drives the service the way a client does — `POST /` with
//! `X-Amz-Target: Logs_20140328.<Operation>` through the router that mounts it — so a response
//! a handler does not compute from the shared store cannot pass.
//!
//! The tables span what the rules generalise over rather than one query each: whether the sort
//! key is text or a number, which direction it is read in, how many keys the command names,
//! whether a group's values differ in case or in the digit runs inside them, which aggregate
//! reads the field the group has no value for, and which scalar function reads the subject the
//! record does not carry.

use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{json, Value};

use crate::harness::{base_ms, batch, now_ms, Logs};

/// The operations under test.
const START: &str = "StartQuery";
const RESULTS: &str = "GetQueryResults";

/// How long a case waits, in all, for a started query to reach a terminal status: a deadline
/// generous enough for a loaded host, reached by POLLING the query rather than by sleeping for a
/// span the test guessed.
const COMPLETION_DEADLINE: Duration = Duration::from_secs(60);

/// How long a poll waits before asking again.
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// How far outside the events it holds a seeded window reaches, in the epoch SECONDS a query's
/// range is stated in.
const WINDOW_SLACK_SECONDS: i64 = 60;

/// Stand up `group` with one stream holding `messages`, one event per message a second apart,
/// and answer the window a query of it is started with, in the epoch SECONDS `StartQuery`
/// documents for its range.
async fn seeded(logs: &Logs, group: &str, messages: &[String]) -> (i64, i64) {
    logs.ok("CreateLogGroup", &json!({"logGroupName": group}))
        .await;
    logs.ok(
        "CreateLogStream",
        &json!({"logGroupName": group, "logStreamName": "events"}),
    )
    .await;
    // Aligned on a whole second, because a query's window is stated in whole SECONDS.
    let base = base_ms() / 1_000 * 1_000;
    for (index, message) in messages.iter().enumerate() {
        logs.ok(
            "PutLogEvents",
            &json!({
                "logGroupName": group,
                "logStreamName": "events",
                "logEvents": batch(&[(base + 1_000 * (index as i64 + 1), message.as_str())]),
            }),
        )
        .await;
    }
    (
        base / 1_000 - WINDOW_SLACK_SECONDS,
        now_ms() / 1_000 + WINDOW_SLACK_SECONDS,
    )
}

/// Run `query_string` over `group` in `window`, poll it to `Complete` and answer its rows, each
/// as the field/value pairs it carries.
async fn queried(
    logs: &Logs,
    case: &str,
    group: &str,
    window: (i64, i64),
    query_string: &str,
) -> Vec<BTreeMap<String, String>> {
    let answer = logs
        .ok(
            START,
            &json!({
                "logGroupName": group,
                "startTime": window.0,
                "endTime": window.1,
                "queryString": query_string,
            }),
        )
        .await;
    let id = answer["queryId"]
        .as_str()
        .unwrap_or_else(|| panic!("case {case:?}: a start answers a queryId, got {answer}"))
        .to_string();
    let deadline = std::time::Instant::now() + COMPLETION_DEADLINE;
    let results = loop {
        let results = logs.ok(RESULTS, &json!({"queryId": id})).await;
        let status = results["status"].as_str().unwrap_or_default().to_string();
        if status == "Complete" {
            break results;
        }
        assert!(
            std::time::Instant::now() < deadline && status != "Failed" && status != "Cancelled",
            "case {case:?}: the query must complete, got status {status:?} with {results}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    };
    rows(case, &results)
}

/// The rows of a `GetQueryResults` answer, each as the field/value pairs it carries.
fn rows(case: &str, answer: &Value) -> Vec<BTreeMap<String, String>> {
    answer["results"]
        .as_array()
        .unwrap_or_else(|| panic!("case {case:?}: results is a list, got {answer}"))
        .iter()
        .map(|row| {
            row.as_array()
                .unwrap_or_else(|| panic!("case {case:?}: a row is a list of fields, got {row}"))
                .iter()
                .map(|field| {
                    let read = |member: &str| {
                        field[member]
                            .as_str()
                            .unwrap_or_else(|| {
                                panic!(
                                    "case {case:?}: a result field's {member} is a string, got \
                                     {field}"
                                )
                            })
                            .to_string()
                    };
                    (read("field"), read("value"))
                })
                .collect()
        })
        .collect()
}

/// What each row carries under `name`, in row order — `None` for a row that carries no value for
/// it, which is how a row states a field its record does not have.
fn column(reported: &[BTreeMap<String, String>], name: &str) -> Vec<Option<String>> {
    reported.iter().map(|row| row.get(name).cloned()).collect()
}

/// The row of `reported` whose `key` is `wanted`, or the one row carrying no `key` at all when
/// `wanted` is `None`.
fn row_of<'a>(
    case: &str,
    reported: &'a [BTreeMap<String, String>],
    key: &str,
    wanted: Option<&str>,
) -> &'a BTreeMap<String, String> {
    reported
        .iter()
        .find(|row| row.get(key).map(String::as_str) == wanted)
        .unwrap_or_else(|| {
            panic!("case {case:?}: a row whose {key} is {wanted:?}, got {reported:?}")
        })
}

/// RULE: a `sort` orders a record carrying NO value for one of its keys before every record that
/// carries one, so an ascending sort opens with those records and a descending one closes with
/// them; a further key orders the ties of the one before it.
///
/// The table spans what the rule generalises over: a key whose values are text and one whose
/// values are numbers, each read ascending and descending, and a command naming two keys so the
/// second orders the first's ties.
#[tokio::test]
async fn a_sort_places_the_records_carrying_no_value_for_its_key_first() {
    let logs = Logs::new();
    const GROUP: &str = "/absent-values/sorted";

    // Two crews of several ranks each, one event carrying a rank and no crew, and one carrying a
    // crew and no rank: the two keys are each absent from one event, so one seeding drives every
    // row of the table.
    let messages: Vec<String> = vec![
        json!({"crew": "east", "rank": "7"}).to_string(),
        json!({"crew": "east", "rank": "4"}).to_string(),
        json!({"crew": "east", "rank": "1"}).to_string(),
        json!({"crew": "north", "rank": "9"}).to_string(),
        json!({"crew": "north", "rank": "3"}).to_string(),
        json!({"rank": "5"}).to_string(),
        json!({"crew": "west"}).to_string(),
    ];
    let window = seeded(&logs, GROUP, &messages).await;

    // (case, the query, the columns it reports and what each one carries in row order)
    type SortCase = (
        &'static str,
        &'static str,
        Vec<(&'static str, Vec<Option<&'static str>>)>,
    );
    let cases: Vec<SortCase> = vec![
        (
            "a text key ascending, with the second key ordering the first's ties",
            "fields crew, rank | sort crew asc, rank desc",
            vec![
                (
                    "crew",
                    vec![
                        None,
                        Some("east"),
                        Some("east"),
                        Some("east"),
                        Some("north"),
                        Some("north"),
                        Some("west"),
                    ],
                ),
                (
                    "rank",
                    vec![
                        Some("5"),
                        Some("7"),
                        Some("4"),
                        Some("1"),
                        Some("9"),
                        Some("3"),
                        None,
                    ],
                ),
            ],
        ),
        (
            "the same keys descending, which closes with the record carrying no crew",
            "fields crew, rank | sort crew desc, rank desc",
            vec![
                (
                    "crew",
                    vec![
                        Some("west"),
                        Some("north"),
                        Some("north"),
                        Some("east"),
                        Some("east"),
                        Some("east"),
                        None,
                    ],
                ),
                (
                    "rank",
                    vec![
                        None,
                        Some("9"),
                        Some("3"),
                        Some("7"),
                        Some("4"),
                        Some("1"),
                        Some("5"),
                    ],
                ),
            ],
        ),
        (
            "a numeric key ascending, which opens with the record carrying no rank",
            "fields rank, crew | sort rank asc",
            vec![
                (
                    "rank",
                    vec![
                        None,
                        Some("1"),
                        Some("3"),
                        Some("4"),
                        Some("5"),
                        Some("7"),
                        Some("9"),
                    ],
                ),
                (
                    "crew",
                    vec![
                        Some("west"),
                        Some("east"),
                        Some("north"),
                        Some("east"),
                        None,
                        Some("east"),
                        Some("north"),
                    ],
                ),
            ],
        ),
        (
            "the numeric key descending, which closes with it",
            "fields rank | sort rank desc",
            vec![(
                "rank",
                vec![
                    Some("9"),
                    Some("7"),
                    Some("5"),
                    Some("4"),
                    Some("3"),
                    Some("1"),
                    None,
                ],
            )],
        ),
    ];

    for (case, query_string, expected) in cases {
        let reported = queried(&logs, case, GROUP, window, query_string).await;
        assert_eq!(
            reported.len(),
            messages.len(),
            "case {case:?}: every event of the window is reported, got {reported:?}"
        );
        for (name, wanted) in expected {
            let got = column(&reported, name);
            let want: Vec<Option<String>> = wanted
                .iter()
                .map(|value| value.map(ToString::to_string))
                .collect();
            assert_eq!(
                got, want,
                "case {case:?}: expected {name} to carry {want:?}, got {got:?} from {reported:?}"
            );
        }
    }
}

/// RULE: `sortsFirst`/`sortsLast` pick the values standing at each end of the group's values read
/// WITHOUT CASE, and a group no record of which carries the field reports neither.
///
/// The rows span what the selection generalises over: a group whose first value is lower-case
/// and whose last is upper-case, one whose order case would reverse the other way, one whose
/// digit runs decide the order whatever their case, and a group carrying no value for the field.
#[tokio::test]
async fn the_sort_selections_ignore_case_and_omit_the_cell_of_a_group_with_no_value() {
    let logs = Logs::new();
    const GROUP: &str = "/absent-values/selections";

    let messages: Vec<String> = vec![
        json!({"key": "fruit", "label": "Cherry"}).to_string(),
        json!({"key": "fruit", "label": "banana"}).to_string(),
        json!({"key": "mixed", "label": "Beta"}).to_string(),
        json!({"key": "mixed", "label": "alpha"}).to_string(),
        json!({"key": "runs", "label": "Item10"}).to_string(),
        json!({"key": "runs", "label": "item2"}).to_string(),
        json!({"key": "bare", "other": "1"}).to_string(),
        json!({"key": "bare", "other": "2"}).to_string(),
    ];
    let window = seeded(&logs, GROUP, &messages).await;

    let case = "the ends of each group's labels";
    let reported = queried(
        &logs,
        case,
        GROUP,
        window,
        "stats sortsFirst(label) as first_label, sortsLast(label) as last_label, count(*) as n \
         by key | sort key asc",
    )
    .await;

    // (case, the group, the value that sorts first, the value that sorts last, how many events)
    type SelectionCase = (
        &'static str,
        &'static str,
        Option<&'static str>,
        Option<&'static str>,
        &'static str,
    );
    let expected: Vec<SelectionCase> = vec![
        (
            "a lower-case value before an upper-case one",
            "fruit",
            Some("banana"),
            Some("Cherry"),
            "2",
        ),
        (
            "the same order with the cases the other way round",
            "mixed",
            Some("alpha"),
            Some("Beta"),
            "2",
        ),
        (
            "digit runs decide the order whatever the case",
            "runs",
            Some("item2"),
            Some("Item10"),
            "2",
        ),
        (
            "a group no event of which carries the field reports neither end",
            "bare",
            None,
            None,
            "2",
        ),
    ];
    assert_eq!(
        reported.len(),
        expected.len(),
        "case {case:?}: one row per group, got {reported:?}"
    );
    for (named, group, first, last, events) in expected {
        let row = row_of(named, &reported, "key", Some(group));
        for (field, wanted) in [("first_label", first), ("last_label", last)] {
            let got = row.get(field).cloned();
            assert_eq!(
                got.as_deref(),
                wanted,
                "case {named:?}: expected {field} of {group} to be {wanted:?}, got {got:?} \
                 from {row:?}"
            );
        }
        let counted = row.get("n").cloned();
        assert_eq!(
            counted.as_deref(),
            Some(events),
            "case {named:?}: the count of {group} is over the records themselves, got \
             {counted:?} from {row:?}"
        );
    }
}

/// RULE: a `stats` aggregate no record of the group supplied a value for reports NO cell on that
/// group's row — while an aggregate over the records themselves reports for every group, and an
/// aggregate reading only the NUMBERS of a field reports the value of the numbers the group does
/// carry.
///
/// The table spans the aggregates the query language lists — a count, a total, a mean, a spread,
/// the two extremes, a distinct count, a percentile and the two selections — over a group that
/// supplies no value for the field, one that supplies numbers, and one that supplies a number
/// beside text that is no number.
#[tokio::test]
async fn an_aggregate_the_group_supplies_no_value_for_reports_no_cell() {
    let logs = Logs::new();
    const GROUP: &str = "/absent-values/aggregates";

    let messages: Vec<String> = vec![
        json!({"grp": "south", "v": "3"}).to_string(),
        json!({"grp": "south", "v": "7"}).to_string(),
        json!({"grp": "north", "other": "1"}).to_string(),
        json!({"grp": "north", "other": "2"}).to_string(),
        json!({"grp": "west", "v": "5"}).to_string(),
        json!({"grp": "west", "v": "worded"}).to_string(),
    ];
    let window = seeded(&logs, GROUP, &messages).await;

    let case = "every documented aggregate over a field one group has no value for";
    let reported = queried(
        &logs,
        case,
        GROUP,
        window,
        "stats count(v) as with_v, sum(v) as total_v, avg(v) as mean_v, stddev(v) as spread_v, \
         min(v) as least_v, max(v) as most_v, count_distinct(v) as distinct_v, \
         pct(v, 50) as mid_v, sortsLast(v) as last_v, count(*) as total by grp | sort grp asc",
    )
    .await;
    assert_eq!(
        reported.len(),
        3,
        "case {case:?}: one row per group, got {reported:?}"
    );

    // (case, the group, the cells it carries — `None` for a cell the row must not carry at all)
    type CellCase = (
        &'static str,
        &'static str,
        Vec<(&'static str, Option<&'static str>)>,
    );
    let cases: Vec<CellCase> = vec![
        (
            "a group no event of which carries the field reports only the count of its records",
            "north",
            vec![
                ("with_v", None),
                ("total_v", None),
                ("mean_v", None),
                ("spread_v", None),
                ("least_v", None),
                ("most_v", None),
                ("distinct_v", None),
                ("mid_v", None),
                ("last_v", None),
                ("total", Some("2")),
            ],
        ),
        (
            "a group whose events carry the field reports every aggregate of it",
            "south",
            vec![
                ("with_v", Some("2")),
                ("total_v", Some("10")),
                ("mean_v", Some("5")),
                ("spread_v", Some("2")),
                ("least_v", Some("3")),
                ("most_v", Some("7")),
                ("distinct_v", Some("2")),
                ("mid_v", Some("3")),
                ("last_v", Some("7")),
                ("total", Some("2")),
            ],
        ),
        (
            "an aggregate over numbers reads only the numeric values the group carries",
            "west",
            vec![
                ("with_v", Some("2")),
                ("mean_v", Some("5")),
                ("spread_v", Some("0")),
                ("total", Some("2")),
            ],
        ),
    ];
    for (named, group, cells) in cases {
        let row = row_of(named, &reported, "grp", Some(group));
        for (field, wanted) in cells {
            let got = row.get(field).cloned();
            assert_eq!(
                got.as_deref(),
                wanted,
                "case {named:?}: expected {field} of {group} to be {wanted:?}, got {got:?} \
                 from {row:?}"
            );
        }
    }
}

/// RULE: a scalar function computing a value from the text of ONE SUBJECT answers nothing for a
/// record carrying no value for that subject, so the projection defines no cell on it — while a
/// function that JUDGES what the field carries answers for it, the tests of absence and the
/// address tests alike.
///
/// The table spans the functions the rule covers — a substring test, a length, a re-casing, a
/// cut, a trim and a substitution — against the ones that judge a missing field (`isPresent`,
/// `isEmpty`, `coalesce` and `isValidIp`), over a record carrying every subject, one carrying
/// the text but no address, and one carrying neither.
#[tokio::test]
async fn a_function_over_a_subject_the_record_lacks_defines_no_cell() {
    let logs = Logs::new();
    const GROUP: &str = "/absent-values/functions";

    let messages: Vec<String> = vec![
        json!({"id": "a", "msg": "alpha", "addr": "10.0.0.4"}).to_string(),
        json!({"id": "b", "msg": "beta"}).to_string(),
        json!({"id": "c", "other": "1"}).to_string(),
    ];
    let window = seeded(&logs, GROUP, &messages).await;

    let case = "the scalar functions over the subjects each record carries";
    let reported = queried(
        &logs,
        case,
        GROUP,
        window,
        "fields id, strcontains(msg, 'et') as has_et, strlen(msg) as len, \
         toupper(msg) as shout, substr(msg, 1) as tail, trim(msg) as trimmed, \
         replace(msg, 'a', 'x') as swapped, isValidIp(addr) as valid, \
         isPresent(msg) as present, isEmpty(msg) as empty, coalesce(msg, 'none') as either \
         | sort id asc",
    )
    .await;
    assert_eq!(
        reported.len(),
        messages.len(),
        "case {case:?}: every event of the window is reported, got {reported:?}"
    );

    // (case, the record's id, the cells it carries — `None` for a cell it must not carry at all)
    type FunctionCase = (
        &'static str,
        &'static str,
        Vec<(&'static str, Option<&'static str>)>,
    );
    let cases: Vec<FunctionCase> = vec![
        (
            "a record carrying every subject the query reads",
            "a",
            vec![
                ("has_et", Some("0")),
                ("len", Some("5")),
                ("shout", Some("ALPHA")),
                ("tail", Some("lpha")),
                ("trimmed", Some("alpha")),
                ("swapped", Some("xlphx")),
                ("valid", Some("1")),
                ("present", Some("1")),
                ("empty", Some("0")),
                ("either", Some("alpha")),
            ],
        ),
        (
            "a record carrying the text but no address",
            "b",
            vec![
                ("has_et", Some("1")),
                ("len", Some("4")),
                ("shout", Some("BETA")),
                ("tail", Some("eta")),
                ("trimmed", Some("beta")),
                ("swapped", Some("betx")),
                ("valid", Some("0")),
                ("present", Some("1")),
                ("empty", Some("0")),
                ("either", Some("beta")),
            ],
        ),
        (
            "a record carrying neither subject, which reports only the judgements",
            "c",
            vec![
                ("has_et", None),
                ("len", None),
                ("shout", None),
                ("tail", None),
                ("trimmed", None),
                ("swapped", None),
                ("valid", Some("0")),
                ("present", Some("0")),
                ("empty", Some("1")),
                ("either", Some("none")),
            ],
        ),
    ];
    for (named, id, cells) in cases {
        let row = row_of(named, &reported, "id", Some(id));
        for (field, wanted) in cells {
            let got = row.get(field).cloned();
            assert_eq!(
                got.as_deref(),
                wanted,
                "case {named:?}: expected {field} of the {id} record to be {wanted:?}, got \
                 {got:?} from {row:?}"
            );
        }
    }
}
