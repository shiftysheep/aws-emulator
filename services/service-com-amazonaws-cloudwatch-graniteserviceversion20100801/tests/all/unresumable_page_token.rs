// SPDX-License-Identifier: CC0-1.0

//! What a `NextToken` a listing cannot place a position for asks for.
//!
//! THE RULE: a continuation token NAMES a position a listing's enumeration already REACHED — "The
//! token returned by a previous call to indicate that there is more data available."
//! (`DescribeAlarmsInput$NextToken`), "The token that marks the start of the next batch of
//! returned results." (`DescribeAlarmsOutput$NextToken`), "The token returned from a previous call
//! to indicate where to continue retrieving results." (`ListAlarmMuteRulesInput$NextToken`) — so a
//! continuation is served the REMAINDER of the listing from that position on and never an item an
//! earlier page already delivered, while the ABSENT (or empty) member asks for the beginning. A
//! cursor is one the service ISSUED, which a token carries an authentication tag for
//! (`crate::page_token_integrity`), so for **the listings of this service that SERVE such a token
//! rather than refusing it, a value no issued cursor can be read out of continues no walk the
//! service is keeping: there is no position of one to resume, so the request is served exactly
//! what the same request without the member is served — the FIRST page of the selection its own
//! filters name, the token that page owes included.** A cursor the listing really issued is
//! answered at the position it names instead.
//!
//! Why the first page: the service honours only the cursors it minted, and a walk of those is
//! never affected — every token it hands out reads back as the item it names, so a continuation of
//! a real walk always advances. A value that is not one of them is no continuation at all, and
//! answering it as an unpaged request is what a client replaying a stale, truncated or
//! externally stored token is served rather than a silent empty page it cannot tell from an empty
//! account.
//!
//! The rows span what the rule generalises over: both listings of this service that serve such a
//! token (the alarm listing and the alarm mute rule listing), the FORM an unusable value takes (a
//! word, a hexadecimal cursor whose bytes are no text, a base64 blob of the form another service's
//! cursor travels in, two values written out by hand in this service's own encoding — one naming a
//! key before every item and one past every item — a minted cursor with a character cut off, and
//! one with text appended), the page size the request asks for (none at all, one, and more than
//! the listing holds), and how many items the listing holds (one, and several) — beside the values
//! that DO name a position: the empty string and an absent member, which are no token at all and
//! ask for the beginning, and a cursor this service really issued, which resumes where it points.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

use crate::alarm_mute_rules::{listed_arns, put_request, with_members};
use crate::harness::{build_router, metric_alarm_request, ok};

/// The prefix every alarm this suite writes shares, so a listing narrowed by it holds exactly
/// the alarms a row created.
const PREFIX: &str = "cursor-page-alarm-";

/// The prefix every mute rule this suite writes shares. A mute rule listing is not narrowed by a
/// name, so this only decides where the rules sort relative to the cursors below.
const RULE_PREFIX: &str = "cursor-page-rule-";

/// The values a row offers as a `NextToken` this service did not ISSUE.
///
/// The first three are values of no form this service mints, and the fourth is written in the
/// hexadecimal encoding it does carry its cursors in, naming a key the enumeration really holds a
/// position for — which is still no cursor of its own; `cursor` is a token the listing really
/// issued, so the last two are that cursor broken rather than a value written out by hand (they are
/// offered only where the listing owed a cursor at all, since a listing that fits in one page mints
/// none to break). None of them carries a cursor this listing issued, so none continues a walk of
/// it and each asks for the first page.
fn unreadable_tokens(item_prefix: &str, cursor: &str) -> Vec<(String, String)> {
    let mut rows = vec![
        ("a word".to_string(), "not-a-cursor".to_string()),
        (
            "a hexadecimal cursor whose bytes are no text".to_string(),
            "fffe".to_string(),
        ),
        (
            "a base64 blob of another service's form".to_string(),
            "eyJuZXh0IjoiYWxhcm0ifQ==".to_string(),
        ),
        (
            "a hand-written value sorting before every item".to_string(),
            before_every_item(item_prefix),
        ),
        (
            "a hand-written value sorting past every item".to_string(),
            past_every_item(item_prefix),
        ),
    ];
    if !cursor.is_empty() {
        rows.push((
            "a minted cursor with its last character cut off".to_string(),
            cursor
                .get(..cursor.len().saturating_sub(1))
                .unwrap_or_default()
                .to_string(),
        ));
        rows.push((
            "a minted cursor with text appended".to_string(),
            format!("{cursor}zz"),
        ));
    }
    rows
}

/// A value of the hexadecimal ENCODING this service carries its cursors in, naming a key that
/// sorts PAST every item under `item_prefix`: `~` is the last printable ASCII character, so no name
/// this suite writes sorts at or after it. Written out by hand, so it carries no authentication tag
/// of this service's own and is a cursor it never issued — which is what decides how it is answered,
/// whatever key its bytes name.
fn past_every_item(item_prefix: &str) -> String {
    ::hex::encode(format!("{item_prefix}~").as_bytes())
}

/// The same, naming a key that sorts BEFORE every item under `item_prefix` — a position the
/// enumeration does hold, offered by a value this service never issued, so it is a continuation
/// this listing can place nowhere all the same.
fn before_every_item(item_prefix: &str) -> String {
    ::hex::encode(item_prefix.as_bytes())
}

/// The alarm names a `DescribeAlarms` answer reports.
fn listed_alarms(listed: &Value) -> Vec<String> {
    listed["MetricAlarms"]
        .as_array()
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|alarm| alarm.get("AlarmName").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// The token an answer owes the page after it, if any.
fn next_token(listed: &Value) -> Option<String> {
    listed
        .get("NextToken")
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// Write `count` alarms whose names sort in the order they were created.
async fn given_alarms(router: &MultiServiceRouter, count: usize) -> Vec<String> {
    let mut names: Vec<String> = vec![];
    for index in 0..count {
        let name = format!("{PREFIX}{index:03}");
        ok(router, "PutMetricAlarm", &metric_alarm_request(&name)).await;
        names.push(name);
    }
    names
}

/// Write `count` mute rules whose names sort in the order they were created.
async fn given_rules(router: &MultiServiceRouter, count: usize) {
    for index in 0..count {
        ok(
            router,
            "PutAlarmMuteRule",
            &with_members(
                put_request(
                    &format!("{RULE_PREFIX}{index:03}"),
                    "cron(* * * * *)",
                    "PT1H",
                ),
                json!({}),
            ),
        )
        .await;
    }
}

#[tokio::test]
async fn a_token_the_alarm_listing_cannot_place_is_served_the_first_page() {
    // (case, how many alarms the prefix holds, the page size the rows ask for)
    let rows: [(&str, usize, Option<i64>); 4] = [
        ("one alarm, no page size asked for", 1, None),
        ("three alarms, no page size asked for", 3, None),
        ("three alarms in pages of one", 3, Some(1)),
        ("three alarms in a page wider than the listing", 3, Some(50)),
    ];

    for (case, total, page_size) in rows {
        let router = build_router();
        let names = given_alarms(&router, total).await;

        // The page this request is served when it carries NO token: the FIRST one, which is what
        // the absent member asks for — and what every row below is served too.
        let mut baseline_request = json!({"AlarmNamePrefix": PREFIX});
        if let Some(page_size) = page_size {
            baseline_request["MaxRecords"] = json!(page_size);
        }
        let baseline = ok(&router, "DescribeAlarms", &baseline_request).await;
        let baseline_alarms = listed_alarms(&baseline);
        let baseline_token = next_token(&baseline);
        assert!(
            !baseline_alarms.is_empty(),
            "case {case:?}: the alarms must be stored before they are paged, got {baseline}"
        );

        // A cursor the listing really minted, taken from a page of one so one is owed wherever
        // an alarm is left over beyond that page.
        let minted = ok(
            &router,
            "DescribeAlarms",
            &json!({"AlarmNamePrefix": PREFIX, "MaxRecords": 1}),
        )
        .await;
        let cursor = next_token(&minted).unwrap_or_default();

        for (token_case, token) in unreadable_tokens(PREFIX, &cursor) {
            let mut request = json!({"AlarmNamePrefix": PREFIX, "NextToken": token});
            if let Some(page_size) = page_size {
                request["MaxRecords"] = json!(page_size);
            }
            let listed = ok(&router, "DescribeAlarms", &request).await;
            let case = format!("{case} with {token_case} ({token:?})");
            // The value continues no walk of this listing, so it asks for what the same request
            // without the member asks for: the first page of the selection, and the token that
            // page owes.
            assert_eq!(
                listed_alarms(&listed),
                baseline_alarms,
                "case {case:?}: expected the first page {baseline_alarms:?}, got {listed}"
            );
            assert_eq!(
                next_token(&listed),
                baseline_token,
                "case {case:?}: expected the first page's own token {baseline_token:?}, got \
                 {listed}"
            );
            // Every list this read reports is still present, so a client can read and iterate
            // each of them.
            for member in ["MetricAlarms", "CompositeAlarms", "LogAlarms"] {
                assert!(
                    listed.get(member).and_then(Value::as_array).is_some(),
                    "case {case:?}: expected {member} present, got {listed}"
                );
            }
            // Asking for it again answers the same page: a read of a position consumes nothing.
            let again = ok(&router, "DescribeAlarms", &request).await;
            assert_eq!(
                listed_alarms(&again),
                baseline_alarms,
                "case {case:?}: expected the same first page twice, got {again}"
            );
        }

        // The alarms themselves are untouched: a request carrying no token still reports every
        // one of them, so the pages above answered the POSITION rather than a broken store.
        let whole = ok(
            &router,
            "DescribeAlarms",
            &json!({"AlarmNamePrefix": PREFIX}),
        )
        .await;
        assert_eq!(
            listed_alarms(&whole),
            names,
            "case {case:?}: expected the whole listing to survive, got {whole}"
        );

        // The positions the enumeration DOES hold are served the items at and after them: the
        // beginning, which is what no token at all and the empty string ask for, and the alarm a
        // cursor this listing ISSUED names.
        let mut beginning = vec![
            ("no NextToken at all", None),
            ("an empty NextToken", Some(String::new())),
        ];
        if !cursor.is_empty() {
            beginning.push(("the cursor the listing minted", Some(cursor.clone())));
        }
        for (token_case, token) in beginning {
            let mut request = json!({"AlarmNamePrefix": PREFIX});
            if let Some(page_size) = page_size {
                request["MaxRecords"] = json!(page_size);
            }
            if let Some(token) = token.as_deref() {
                request["NextToken"] = json!(token);
            }
            let listed = ok(&router, "DescribeAlarms", &request).await;
            let case = format!("{case} with {token_case} ({token:?})");
            let expected: Vec<String> = if token_case == "the cursor the listing minted" {
                // That cursor names the alarm after the page of one it was minted by, so the
                // page it asks for starts there and is cut at the size this row asks for.
                let after_first: Vec<String> = names.get(1..).unwrap_or_default().to_vec();
                match page_size {
                    None => after_first,
                    Some(page_size) => after_first
                        .get(..usize::try_from(page_size).unwrap_or_default().min(after_first.len()))
                        .unwrap_or_default()
                        .to_vec(),
                }
            } else {
                baseline_alarms.clone()
            };
            assert_eq!(
                listed_alarms(&listed),
                expected,
                "case {case:?}: expected the page at that position {expected:?}, got {listed}"
            );
            if token_case != "the cursor the listing minted" {
                assert_eq!(
                    next_token(&listed),
                    baseline_token,
                    "case {case:?}: expected the first page's own token {baseline_token:?}, got \
                     {listed}"
                );
            }
        }
    }
}

#[tokio::test]
async fn a_token_the_mute_rule_listing_cannot_place_is_served_the_first_page() {
    // The same rule through the other listing of this service that serves such a token.
    for (case, total) in [("one rule", 1_usize), ("three rules", 3)] {
        let router = build_router();
        given_rules(&router, total).await;

        let minted = ok(&router, "ListAlarmMuteRules", &json!({"MaxRecords": 1})).await;
        let cursor = next_token(&minted).unwrap_or_default();
        let first_page = ok(&router, "ListAlarmMuteRules", &json!({})).await;
        let whole = listed_arns(&first_page);
        let owed = next_token(&first_page);
        assert_eq!(
            whole.len(),
            total,
            "case {case:?}: the rules must be stored before they are paged, got {whole:?}"
        );

        let mut forms = unreadable_tokens(RULE_PREFIX, &cursor);
        // A hand-written value in this service's cursor encoding is no cursor of this listing's
        // own either, so it is answered that same first page.
        forms.push((
            "a hand-written cursor past every rule".to_string(),
            past_every_item(RULE_PREFIX),
        ));
        for (token_case, token) in forms {
            let request = json!({"NextToken": token});
            let listed = ok(&router, "ListAlarmMuteRules", &request).await;
            let case = format!("{case} with {token_case} ({token:?})");
            // The value continues no walk of this listing, so it asks for the page a request
            // carrying no member is served: the first one, with the token it owes.
            assert_eq!(
                listed_arns(&listed),
                whole,
                "case {case:?}: expected the first page {whole:?}, got {listed}"
            );
            assert_eq!(
                next_token(&listed),
                owed,
                "case {case:?}: expected the first page's own token {owed:?}, got {listed}"
            );
            assert!(
                listed
                    .get("AlarmMuteRuleSummaries")
                    .and_then(Value::as_array)
                    .is_some(),
                "case {case:?}: expected AlarmMuteRuleSummaries present, got {listed}"
            );
            let again = ok(&router, "ListAlarmMuteRules", &request).await;
            assert_eq!(
                listed_arns(&again),
                whole,
                "case {case:?}: expected the same first page twice, got {again}"
            );
        }

        // The positions this enumeration holds: the beginning, asked for by no token and by the
        // empty string, and the rule a cursor this listing ISSUED names.
        for (token_case, request) in [
            ("no token at all", json!({})),
            ("the empty string", json!({"NextToken": ""})),
        ] {
            let listed = ok(&router, "ListAlarmMuteRules", &request).await;
            assert_eq!(
                listed_arns(&listed),
                whole,
                "case {case:?} with {token_case}: expected the first page {whole:?}, got {listed}"
            );
        }
        if !cursor.is_empty() {
            let resumed = ok(
                &router,
                "ListAlarmMuteRules",
                &json!({"NextToken": cursor}),
            )
            .await;
            assert_eq!(
                listed_arns(&resumed),
                whole.get(1..).unwrap_or_default(),
                "case {case:?}: expected a minted cursor to resume at the rule after the first, \
                 got {resumed}"
            );
        }

        // None of those readings removed a rule.
        let after = listed_arns(&ok(&router, "ListAlarmMuteRules", &json!({})).await);
        assert_eq!(
            after, whole,
            "case {case:?}: expected every stored rule to survive the readings, got {after:?}"
        );
    }
}
