// SPDX-License-Identifier: CC0-1.0

//! The refusals X-Ray words from its OWN sentences on the group, insight and
//! graph reads — end to end over the wire (the shared harness in
//! [`super::xray_wire`]).
//!
//! Five rules, each stated as the service states it rather than as this emulator
//! would put it:
//!
//! * a group whose `InsightsConfiguration` asks for notifications while insights
//!   are not enabled is refused `InvalidRequestException` (400) with one fixed
//!   sentence ([`NOTIFICATIONS_WITHOUT_INSIGHTS_MESSAGE`]) — by `CreateGroup`
//!   and by `UpdateGroup`, so a group can be created in no state an update
//!   refuses;
//! * an insight read REFUSES a window bound reaching further back than the
//!   published lookback — "the start time can't be more than 30 days old"
//!   (`smithy_query(query="shape",shape="GetInsightSummariesRequest")`), the
//!   interval the service searches — with 400 `InvalidRequestException` and the
//!   fixed sentence naming the member at fault, while a window inside it is
//!   answered with the insights it overlaps, an empty list when it overlaps
//!   none;
//! * the group selector is judged BEFORE the window, so a request that names no
//!   single group is refused for its selector
//!   ([`CONFLICTING_GROUP_SELECTORS_MESSAGE`]) whatever window it carries;
//! * `GetInsightSummaries` names the group a selector failed to resolve: the
//!   fixed text plus the group name the request carried, by `GroupName` and by
//!   the name a `GroupARN` carries, so a caller that addressed the group by ARN
//!   learns which group was not found;
//! * a request omitting SEVERAL `@required` members is refused with one clause
//!   per omitted member, counted and joined as AWS's validation envelope states
//!   them, and not with the one clause a read that stopped at the first absence
//!   can carry.
//!
//! The rows differ along what each rule generalises over: which operation and
//! which `InsightsEnabled` spelling for the first; which read carries the bound,
//! how far back the window begins, how wide it is and how it meets a stored
//! insight's own interval for the second; which selector mistake the request
//! makes and which window it carries beside it for the third; which selector
//! names the group and whether the group never existed or was deleted for the
//! fourth; and WHICH required members a request omits, and how many, for the
//! fifth.

use serde_json::{json, Value};

use service_com_amazonaws_xray_awsxray::ops::types::Insight;
use service_com_amazonaws_xray_awsxray::state::{
    named_group_not_found_message, window_too_old_message, ComAmazonawsXrayAwsxrayState,
    CONFLICTING_GROUP_SELECTORS_MESSAGE, MAX_INSIGHT_LOOKBACK_DAYS,
    NOTIFICATIONS_WITHOUT_INSIGHTS_MESSAGE,
};

use crate::xray_wire::{Answer, Xray};

/// Now, in the epoch seconds every timestamp on this wire travels as.
fn now() -> f64 {
    service_com_amazonaws_xray_awsxray::state::now_epoch_seconds()
}

/// A day in seconds, which is how far back a window's bounds are counted here.
const DAY: f64 = 86_400.0;

/// Assert one refusal: 400 `InvalidRequestException` carrying exactly `expected`.
fn assert_refused(case: &str, expected: &str, refused: &Answer) {
    assert_eq!(
        (
            refused.status,
            refused.error_type.as_deref(),
            refused.message()
        ),
        (400, Some("InvalidRequestException"), Some(expected)),
        "case {case:?}: expected 400 InvalidRequestException {expected:?}, got {refused:?}"
    );
}

/// `GetInsightSummaries` over `[start, end]`, with `selector`'s members added.
async fn summaries(xray: &Xray, start: f64, end: f64, selector: &Value) -> Answer {
    let mut body = json!({"StartTime": start, "EndTime": end});
    if let Some(members) = selector.as_object() {
        for (member, value) in members {
            body[member] = value.clone();
        }
    }
    xray.call("/InsightSummaries", &body).await
}

// =============================================================================
// 1. Notifications without insights, from both operations that write a group
// =============================================================================

#[tokio::test]
async fn notifications_without_insights_is_refused_with_one_fixed_sentence() {
    // Rows differ in how `InsightsEnabled` says "not enabled": explicitly false,
    // and absent from the configuration altogether.
    let rows: Vec<(&str, Value)> = vec![
        (
            "InsightsEnabled false",
            json!({"InsightsEnabled": false, "NotificationsEnabled": true}),
        ),
        (
            "InsightsEnabled absent",
            json!({"NotificationsEnabled": true}),
        ),
    ];

    for (index, (case, configuration)) in rows.iter().enumerate() {
        let xray = Xray::new();

        let created = xray
            .call(
                "/CreateGroup",
                &json!({
                    "GroupName": format!("notif{index}"),
                    "FilterExpression": "ok",
                    "InsightsConfiguration": configuration.clone(),
                }),
            )
            .await;
        assert_refused(
            &format!("CreateGroup with {case}"),
            NOTIFICATIONS_WITHOUT_INSIGHTS_MESSAGE,
            &created,
        );

        // The same state is refused on the way IN to an existing group: a group
        // that was created without the configuration cannot be updated into it.
        let existing = format!("notifupd{index}");
        let made = xray
            .call(
                "/CreateGroup",
                &json!({"GroupName": &existing, "FilterExpression": "ok"}),
            )
            .await;
        assert_eq!(
            made.status, 200,
            "case {case:?}: the group to update must be created, got {made:?}"
        );
        let updated = xray
            .call(
                "/UpdateGroup",
                &json!({
                    "GroupName": &existing,
                    "InsightsConfiguration": configuration.clone(),
                }),
            )
            .await;
        assert_refused(
            &format!("UpdateGroup with {case}"),
            NOTIFICATIONS_WITHOUT_INSIGHTS_MESSAGE,
            &updated,
        );
    }

    // The positive control: notifications ON a group whose insights are enabled
    // is the accepted state, so the rows above refuse the combination and not
    // the member.
    let xray = Xray::new();
    let accepted = xray
        .call(
            "/CreateGroup",
            &json!({
                "GroupName": "notif-ok",
                "FilterExpression": "ok",
                "InsightsConfiguration": {"InsightsEnabled": true, "NotificationsEnabled": true},
            }),
        )
        .await;
    assert_eq!(
        accepted.status, 200,
        "notifications on an insights-enabled group must be accepted, got {accepted:?}"
    );
}

// =============================================================================
// 2. A window bound older than the published lookback is refused
// =============================================================================

/// How far back the insight reads publish that their window may point: "the
/// start time can't be more than 30 days old"
/// (`smithy_query(query="doc",shape="GetInsightSummariesRequest",member="StartTime")`,
/// the same sentence on its `EndTime` and on
/// `GetInsightImpactGraphRequest$StartTime`). It is the interval the service
/// SEARCHES, so a bound older than it names a period nothing was looked for in
/// and the request is refused.
const DOCUMENTED_LOOKBACK_DAYS: f64 = 30.0;

/// Create the insights-enabled group every row below is scoped to.
async fn create_watched_group(xray: &Xray) {
    let created = xray
        .call(
            "/CreateGroup",
            &json!({
                "GroupName": "watched",
                "FilterExpression": "ok",
                "InsightsConfiguration": {"InsightsEnabled": true},
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the insights-enabled group must be created, got {created:?}"
    );
}

/// A well-formed `InsightId` the impact-graph rows below ask about. The bound is
/// judged before the insight is resolved, so no row depends on the store holding
/// one.
const ASKED_INSIGHT: &str = "44444444-5555-4666-8777-888888888888";

/// `GetInsightImpactGraph` over `[start, end]`.
async fn impact_graph(xray: &Xray, start: f64, end: f64) -> Answer {
    xray.call(
        "/InsightImpactGraph",
        &json!({"InsightId": ASKED_INSIGHT, "StartTime": start, "EndTime": end}),
    )
    .await
}

#[tokio::test]
async fn a_window_bound_older_than_the_published_lookback_is_refused() {
    let xray = Xray::new();
    create_watched_group(&xray).await;

    let documented = DOCUMENTED_LOOKBACK_DAYS * DAY;
    // The sentence is fixed text naming the member at fault and the published
    // bound, with nothing from the request in it.
    let start_refusal = window_too_old_message("StartTime", MAX_INSIGHT_LOOKBACK_DAYS);
    assert_eq!(
        start_refusal, "StartTime parameter cannot be earlier than 30 days ago",
        "the fixed text must be the service's own, got {start_refusal:?}"
    );

    // Rows differ in how far back the window begins — one second past the
    // published lookback, a day past it, a month, a year — and in how wide it
    // is, so the refusal is about the bound and not about one interval.
    let past: Vec<(&str, f64, f64)> = vec![
        ("one second past the published lookback", documented + 1.0, 60.0),
        ("a day past it", documented + DAY, 3_600.0),
        ("a month past it", documented + 30.0 * DAY, DAY),
        ("a year past it, a wide window", documented + 365.0 * DAY, 30.0 * DAY),
        ("a window ending in the distant past", 400.0 * DAY, DAY),
    ];
    for (case, begins_ago, width) in &past {
        let start = now() - begins_ago;
        let refused =
            summaries(&xray, start, start + width, &json!({"GroupName": "watched"})).await;
        assert_refused(
            &format!("GetInsightSummaries over a window beginning {case}"),
            &start_refusal,
            &refused,
        );
        // The same bound stands on the other insight read, whose `StartTime`
        // publishes the same sentence — and it is judged before the insight is
        // resolved, so the refusal is the window's and not the lookup's.
        let graphed = impact_graph(&xray, start, start + width.min(5.0 * 3_600.0)).await;
        assert_refused(
            &format!("GetInsightImpactGraph over a window beginning {case}"),
            &start_refusal,
            &graphed,
        );
    }

    // The boundary and the control: a bound inside the published lookback is
    // answered, however near the horizon it sits, so the refusals above are
    // about how OLD the bound is and nothing else. (The horizon moves with the
    // clock, so the nearest row sits a minute inside it rather than exactly on
    // it: a bound AT the horizon is past it by the time the handler reads its
    // own clock.)
    let inside: Vec<(&str, f64, f64)> = vec![
        ("a minute inside the published lookback", documented - 60.0, 60.0),
        ("an hour inside it", documented - 3_600.0, 60.0),
        ("a day inside it", documented - DAY, DAY),
        ("the last hour", 3_600.0, 3_600.0),
    ];
    for (case, begins_ago, width) in inside {
        let start = now() - begins_ago;
        let answered =
            summaries(&xray, start, start + width, &json!({"GroupName": "watched"})).await;
        let listed = answered.get("InsightSummaries").as_array().map(Vec::len);
        assert_eq!(
            (answered.status, listed),
            (200, Some(0)),
            "case {case:?}: a window inside the lookback holding no insight must be answered with an empty listing, got {answered:?}"
        );
        assert!(
            answered.get("NextToken").is_null(),
            "case {case:?}: an empty listing carries no NextToken, got {answered:?}"
        );
    }
}

#[tokio::test]
async fn an_insight_inside_the_published_lookback_is_listed_over_a_window_holding_it() {
    // The empty answers above are the listing of a window holding nothing; this
    // is the same read over a window holding an insight, so it SERVES one rather
    // than merely not failing. Nothing in the X-Ray API creates an insight, so
    // the store is seeded the way the `GetInsight` cases seed it.
    let (xray, engine) = Xray::with_engine();
    create_watched_group(&xray).await;

    let began = now() - 10.0 * DAY;
    let ended = began + DAY;
    let stored = "33333333-4444-4555-8666-777777777777";
    {
        let state = engine.state::<ComAmazonawsXrayAwsxrayState>();
        let mut store = state.lock();
        store.insights.insert(
            stored.to_string(),
            Insight {
                insight_id: Some(stored.to_string()),
                group_name: Some("watched".to_string()),
                state: Some("CLOSED".to_string()),
                start_time: Some(::aws_smithy_types::DateTime::from_secs_f64(began)),
                end_time: Some(::aws_smithy_types::DateTime::from_secs_f64(ended)),
                ..Insight::default()
            },
        );
    }

    // Rows differ in how the window meets the insight's own interval, all of
    // them inside the published lookback: around it, inside it, and overlapping
    // each of its bounds.
    let rows: Vec<(&str, f64, f64)> = vec![
        ("a window around the insight", began - DAY, ended + DAY),
        ("a window inside the insight's interval", began + 3_600.0, ended - 3_600.0),
        ("a window overlapping its start", began - DAY, began + 3_600.0),
        ("a window overlapping its end", ended - 3_600.0, ended + DAY),
    ];
    for (case, start, end) in rows {
        let answered = summaries(&xray, start, end, &json!({"GroupName": "watched"})).await;
        let ids: Vec<&str> = answered
            .get("InsightSummaries")
            .as_array()
            .map(|listed| {
                listed
                    .iter()
                    .filter_map(|insight| insight.get("InsightId").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(
            (answered.status, ids.as_slice()),
            (200, [stored].as_slice()),
            "case {case:?}: the stored insight must be listed, got {answered:?}"
        );
    }

    // And a window of the same age that the insight's interval does not reach is
    // answered empty, so the listing is the overlap and not every stored
    // insight.
    let elsewhere = summaries(
        &xray,
        began - 2.0 * DAY,
        began - DAY,
        &json!({"GroupName": "watched"}),
    )
    .await;
    let listed = elsewhere.get("InsightSummaries").as_array().map(Vec::len);
    assert_eq!(
        (elsewhere.status, listed),
        (200, Some(0)),
        "a window the insight does not reach must list nothing, got {elsewhere:?}"
    );
}

// =============================================================================
// 2b. The group selector is judged before the window
// =============================================================================

#[tokio::test]
async fn the_group_selector_is_judged_before_the_window() {
    let (xray, _engine) = Xray::with_engine();
    create_watched_group(&xray).await;
    let arn = xray
        .call("/GetGroup", &json!({"GroupName": "watched"}))
        .await
        .get("Group")
        .get("GroupARN")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string();

    // Rows differ in WHICH selector mistake the request makes (neither selector,
    // both at once) and in which window it carries alongside it — one the
    // service answers, one reaching far further back than the published
    // lookback, and one that runs backwards. The selector is what the refusal
    // states in every row.
    let windows: Vec<(&str, f64, f64)> = vec![
        ("a window the service answers", now() - 3_600.0, now()),
        ("a window a year old", now() - 365.0 * DAY, now() - 364.0 * DAY),
        ("a window running backwards", now(), now() - 3_600.0),
    ];
    let selectors: Vec<(&str, Value)> = vec![
        ("neither selector", json!({})),
        (
            "both selectors at once",
            json!({"GroupName": "watched", "GroupARN": arn}),
        ),
    ];

    for (window_case, start, end) in &windows {
        for (selector_case, selector) in &selectors {
            let case = format!("{selector_case} with {window_case}");
            let refused = summaries(&xray, *start, *end, selector).await;
            assert_refused(&case, CONFLICTING_GROUP_SELECTORS_MESSAGE, &refused);
        }
    }

    // The positive control: ONE selector over a window the read serves is
    // answered, so the rows above refuse the selector and not the window.
    let answered = summaries(
        &xray,
        now() - 3_600.0,
        now(),
        &json!({"GroupName": "watched"}),
    )
    .await;
    assert_eq!(
        answered.status, 200,
        "one selector over a window the read serves must be answered, got {answered:?}"
    );
    // And the window a row above carried beside its bad selector is refused for
    // the WINDOW once the selector is right, so the two refusals are not the
    // same judgement: the selector is simply judged first.
    let for_the_window = summaries(
        &xray,
        now() - 365.0 * DAY,
        now() - 364.0 * DAY,
        &json!({"GroupName": "watched"}),
    )
    .await;
    assert_refused(
        "one selector over a year-old window",
        &window_too_old_message("StartTime", MAX_INSIGHT_LOOKBACK_DAYS),
        &for_the_window,
    );
}

// =============================================================================
// 3. The group an insight read could not resolve is NAMED
// =============================================================================

#[tokio::test]
async fn the_insight_read_names_the_group_it_could_not_resolve() {
    let xray = Xray::new();
    let created = xray
        .call(
            "/CreateGroup",
            &json!({
                "GroupName": "insightful",
                "FilterExpression": "ok",
                "InsightsConfiguration": {"InsightsEnabled": true},
            }),
        )
        .await;
    assert_eq!(
        created.status, 200,
        "the group must be created, got {created:?}"
    );
    let arn = created
        .get("Group")
        .get("GroupARN")
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("CreateGroup must answer a GroupARN, got {created:?}"))
        .to_string();

    // While it exists, both selectors resolve it.
    for (case, selector) in [
        ("by name", json!({"GroupName": "insightful"})),
        ("by ARN", json!({"GroupARN": arn.clone()})),
    ] {
        let answered = summaries(&xray, now() - 3_600.0, now(), &selector).await;
        assert_eq!(
            answered.status, 200,
            "case {case:?}: an existing group must be resolved, got {answered:?}"
        );
    }

    let deleted = xray
        .call("/DeleteGroup", &json!({"GroupName": "insightful"}))
        .await;
    assert_eq!(
        deleted.status, 200,
        "the group must be deleted, got {deleted:?}"
    );

    // Rows differ in which selector names the group and in whether the group was
    // deleted or never existed at all — the refusal names the group either way.
    let rows: Vec<(&str, Value, &str)> = vec![
        ("the deleted group by name", json!({"GroupName": "insightful"}), "insightful"),
        ("the deleted group by ARN", json!({"GroupARN": arn}), "insightful"),
        (
            "a group that never existed, by name",
            json!({"GroupName": "never-made"}),
            "never-made",
        ),
        (
            "a group that never existed, by ARN",
            json!({
                "GroupARN": "arn:aws:xray:us-east-1:000000000000:group/never-made/0123456789",
            }),
            "never-made",
        ),
    ];

    for (case, selector, named) in rows {
        let refused = summaries(&xray, now() - 3_600.0, now(), &selector).await;
        assert_refused(case, &named_group_not_found_message(named), &refused);
    }
}

// =============================================================================
// 4. Every absent required member is stated, not just the first
// =============================================================================

/// The clause AWS states for one absent required member at `member`.
fn absence_clause(member: &str) -> String {
    format!("Value null at '{member}' failed to satisfy constraint: Member must not be null")
}

/// The whole validation envelope for `clauses`: the count, the inflected word,
/// and the clauses joined as AWS joins them.
fn validation_message(clauses: &[String]) -> String {
    let plural = if clauses.len() == 1 { "error" } else { "errors" };
    format!(
        "{} validation {plural} detected: {}",
        clauses.len(),
        clauses.join("; ")
    )
}

#[tokio::test]
async fn a_request_omitting_several_required_members_states_a_clause_for_each() {
    let xray = Xray::new();

    // Rows differ in WHICH required members the request omits and how many: both
    // bounds of a window, each of them alone, and a required member of another
    // operation's input beside them — so the rule is about absence rather than
    // about one operation's window.
    let rows: Vec<(&str, &str, Value, Vec<&str>)> = vec![
        (
            "GetServiceGraph with neither bound",
            "/ServiceGraph",
            json!({}),
            vec!["startTime", "endTime"],
        ),
        (
            "GetServiceGraph without StartTime",
            "/ServiceGraph",
            json!({"EndTime": now()}),
            vec!["startTime"],
        ),
        (
            "GetServiceGraph without EndTime",
            "/ServiceGraph",
            json!({"StartTime": now() - 3_600.0}),
            vec!["endTime"],
        ),
        (
            "GetServiceGraph with neither bound, naming a group",
            "/ServiceGraph",
            json!({"GroupName": "Default"}),
            vec!["startTime", "endTime"],
        ),
        (
            "GetTimeSeriesServiceStatistics with neither bound",
            "/TimeSeriesServiceStatistics",
            json!({}),
            vec!["startTime", "endTime"],
        ),
        (
            "GetInsightSummaries with neither bound",
            "/InsightSummaries",
            json!({"GroupName": "Default"}),
            vec!["startTime", "endTime"],
        ),
        (
            "GetInsightImpactGraph with no member at all",
            "/InsightImpactGraph",
            json!({}),
            vec!["insightId", "startTime", "endTime"],
        ),
        (
            "TagResource with neither the resource nor the tags",
            "/TagResource",
            json!({}),
            vec!["resourceARN", "tags"],
        ),
    ];

    for (case, path, body, omitted) in rows {
        let refused = xray.call(path, &body).await;
        let clauses: Vec<String> = omitted.iter().map(|member| absence_clause(member)).collect();
        let expected = validation_message(&clauses);
        assert_eq!(
            (
                refused.status,
                refused.error_type.as_deref(),
                refused.message()
            ),
            (400, Some("ValidationException"), Some(expected.as_str())),
            "case {case:?}: expected 400 ValidationException {expected:?}, got {refused:?}"
        );
    }
}
