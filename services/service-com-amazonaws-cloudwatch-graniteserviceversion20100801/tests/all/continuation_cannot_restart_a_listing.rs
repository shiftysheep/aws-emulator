// SPDX-License-Identifier: CC0-1.0

//! What a paginated listing of this service answers a CONTINUATION it cannot place inside the
//! selection the request names — a token kept from another walk, one minted by another system,
//! one a proxy rewrote or truncated — and what a cursor it DID mint can never do: restart the walk
//! it belongs to.
//!
//! THE RULE: a `NextToken` names a POSITION an enumeration already REACHED — "The token returned
//! by a previous call to indicate that there is more data available."
//! (`DescribeAlarmsInput$NextToken`), "The token that marks the start of the next batch of
//! returned results." (`DescribeAlarmsOutput$NextToken`), "The token returned from a previous call
//! to indicate where to continue retrieving results." (`ListAlarmMuteRulesInput$NextToken`) — so a
//! continuation carrying a cursor is served the REMAINDER of the selection from that position on
//! and NEVER an item that page already delivered, which is what keeps a walk of this service's own
//! cursors from being started over. A value a listing can place NO CURSOR OF ITS OWN for is no
//! continuation at all: it belongs to no walk the service is keeping, so a listing that serves a
//! page answers it the FIRST page of the selection — the request is the unpaged request it would be
//! without the member (`crate::unresumable_page_token`). An ABSENT or EMPTY member asks
//! for the first page too.
//!
//! What a client gets from it: a paginator walking with the cursors this listing minted reaches
//! the end without ever being carried back to the beginning, while a caller resuming with a token
//! another walk, another system or a rewriting proxy left it is handed the data its request
//! selects rather than a silent empty page it cannot tell from an empty account.
//!
//! The rows span what the rule generalises over: WHICH listing is read (the two reads of this
//! service that SERVE such a token rather than refusing one — the alarm listing and the alarm mute
//! rule listing; the metric data query definition listing REFUSES one, which is its own suite
//! `crate::query_definition_listing_token_refusal`), the FORM the value takes (a
//! word, a hexadecimal value whose bytes are no text, a padded base64 blob of the form a token
//! travels in, an unpadded URL-safe blob, a long opaque value, a hand-written value in this
//! service's own hexadecimal encoding, a cursor this listing really
//! minted with a character cut off, and one with text appended), the page size the request asks
//! for (the member left out, one, and a size that cuts the selection), and — for the alarm
//! listing — the SELECTORS the request narrows the enumeration by (none, a name list, a name
//! prefix, a state, an action prefix, each alarm type and all three together, and each of the two
//! composite-alarm relationship reads). Beside them the value that DOES name a position: a cursor
//! the listing minted, which delivers the remainder from where it points.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The mute-rule request builder and its reader already exist beside this suite, for the same
// resource: this suite writes and reads a rule through them rather than a second copy.
use crate::alarm_mute_rules::{listed_arns, put_request};
use crate::harness::{build_router, call, error_code, merged, metric_alarm_request, ok, AlarmKind};

/// The prefix every item this suite writes is named under, so a listing it reads holds exactly
/// what the suite created and the hand-made cursor below sorts relative to those names.
const PREFIX: &str = "restart-guard-";

/// How many items each listing of this suite holds: more than the smallest page size, so a walk
/// of it takes several pages and a cursor it mints names an item in the middle.
const HELD: usize = 3;

/// One of the listings of this service that SERVE a continuation instead of refusing one.
#[derive(Clone, Copy, Debug)]
enum Listing {
    /// `DescribeAlarms`, narrowed by [`PREFIX`].
    Alarms,
    /// `ListAlarmMuteRules`.
    MuteRules,
}

/// Every listing this rule governs.
const LISTINGS: [Listing; 2] = [Listing::Alarms, Listing::MuteRules];

impl Listing {
    /// The operation one page of this listing is read through.
    fn operation(self) -> &'static str {
        match self {
            Self::Alarms => "DescribeAlarms",
            Self::MuteRules => "ListAlarmMuteRules",
        }
    }

    /// Write the items this listing reports, named so they sort in creation order.
    async fn given(self, router: &MultiServiceRouter) {
        for index in 0..HELD {
            let name = format!("{PREFIX}{index:03}");
            match self {
                Self::Alarms => {
                    ok(router, "PutMetricAlarm", &metric_alarm_request(&name)).await;
                }
                Self::MuteRules => {
                    // A window that opens every minute and stays open an hour, so what the clock
                    // makes of the rule cannot change while the suite runs.
                    ok(
                        router,
                        "PutAlarmMuteRule",
                        &put_request(&name, "cron(* * * * *)", "PT1H"),
                    )
                    .await;
                }
            }
        }
    }

    /// One page of this listing, as a request asks for it. The page-size member is this
    /// operation's own (`MaxRecords` on both of these listings).
    fn request(self, page_size: Option<i64>, token: Option<&str>) -> Value {
        let mut request = match self {
            Self::Alarms => json!({"AlarmNamePrefix": PREFIX}),
            Self::MuteRules => json!({}),
        };
        if let Some(page_size) = page_size {
            request["MaxRecords"] = json!(page_size);
        }
        if let Some(token) = token {
            request["NextToken"] = json!(token);
        }
        request
    }

    /// The identities an answer of this listing delivers, in the order it delivered them.
    fn delivered(self, answered: &Value) -> Vec<String> {
        match self {
            Self::Alarms => alarm_names(answered, "MetricAlarms"),
            Self::MuteRules => listed_arns(answered),
        }
    }

    /// Whether an EMPTY `NextToken` is a value this listing's own member admits at all: both of
    /// these listings carry the unconstrained `NextToken` shape, so an empty value asks for the
    /// beginning rather than earning a request-validation refusal.
    fn admits_an_empty_token(self) -> bool {
        match self {
            Self::Alarms | Self::MuteRules => true,
        }
    }
}

/// The alarm names an answer reports under `member`, in the order it reported them.
fn alarm_names(answered: &Value, member: &str) -> Vec<String> {
    answered
        .get(member)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .filter_map(|alarm| alarm.get("AlarmName").and_then(Value::as_str))
        .map(ToString::to_string)
        .collect()
}

/// The token an answer owes the page after it, if any.
fn next_token(answered: &Value) -> Option<String> {
    answered
        .get("NextToken")
        .and_then(Value::as_str)
        .map(ToString::to_string)
}

/// Each FORM a continuation no cursor of this service's own can be read out of takes, `minted`
/// being a cursor a listing really issued so the last two rows are that cursor damaged rather than
/// values written out by hand.
///
/// Every cursor this service mints is hexadecimal text (`crate::state::encode_page_token`), so
/// none of these carries one: a word is no hexadecimal value at all, `fffe` is hexadecimal whose
/// bytes are no text, and the blobs are the forms a token travels in between systems.
fn continuations_naming_no_position(minted: &str) -> Vec<(String, String)> {
    let mut forms = vec![
        ("a word".to_string(), "not-a-cursor".to_string()),
        (
            "a hexadecimal value whose bytes are no text".to_string(),
            "fffe".to_string(),
        ),
        (
            "a padded base64 blob of the form a token travels in".to_string(),
            "eyJuZXh0IjoiaXRlbSJ9".to_string(),
        ),
        (
            "an unpadded URL-safe blob".to_string(),
            "YWxhcm0tcGFnZS10b2tlbg".to_string(),
        ),
        ("a long opaque value".to_string(), "z".repeat(256)),
    ];
    if !minted.is_empty() {
        forms.push((
            "a minted cursor with its last character cut off".to_string(),
            minted
                .get(..minted.len().saturating_sub(1))
                .unwrap_or_default()
                .to_string(),
        ));
        forms.push((
            "a minted cursor with text appended".to_string(),
            format!("{minted}zz"),
        ));
    }
    forms
}

/// A value of this service's own hexadecimal ENCODING naming a key past every item this suite
/// writes: `~` is the last printable ASCII character, so no name it writes sorts at or after it.
/// Written out by hand, so it carries no authentication tag of this service's own and is a cursor
/// no listing of it ever issued — which is what the rows above show it is answered like, whatever
/// key its bytes happen to name.
fn hand_written_cursor() -> String {
    ::hex::encode(format!("{PREFIX}~").as_bytes())
}

#[tokio::test]
async fn a_continuation_a_listing_cannot_place_asks_for_the_first_page_of_its_selection() {
    // The page sizes: the member left out, one, and a size that cuts the selection in two.
    let page_sizes: [Option<i64>; 3] = [None, Some(1), Some(2)];

    for listing in LISTINGS {
        let router = build_router();
        listing.given(&router).await;

        // The whole selection, read with no continuation at all: what a walk of it delivers, so
        // a page below is a POSITION rather than an empty store.
        let whole =
            listing.delivered(&ok(&router, listing.operation(), &listing.request(None, None)).await);
        assert_eq!(
            whole.len(),
            HELD,
            "case {listing:?}: the items must be stored before they are paged, got {whole:?}"
        );

        // A cursor this listing really minted, taken from a page of one, so the damaged forms
        // below are that cursor broken and the contrast row at the end reads a position this
        // enumeration does hold.
        let minted = next_token(
            &ok(
                &router,
                listing.operation(),
                &listing.request(Some(1), None),
            )
            .await,
        )
        .unwrap_or_else(|| panic!("case {listing:?}: a page of one of {HELD} items owes a token"));

        for page_size in page_sizes {
            // What the request is answered carrying NO continuation at all: the FIRST page of the
            // selection, which is what every row below is answered too, since none of them is a
            // continuation of a walk this service is keeping.
            let baseline = ok(
                &router,
                listing.operation(),
                &listing.request(page_size, None),
            )
            .await;
            let first = (listing.delivered(&baseline), next_token(&baseline));
            let asked_for = page_size.map_or(HELD, |size| {
                usize::try_from(size).unwrap_or(HELD).min(HELD)
            });
            assert_eq!(
                first.0,
                whole.get(..asked_for).unwrap_or_default(),
                "case {listing:?} in pages of {page_size:?}: a request carrying no continuation \
                 asks for the first page, got {:?}",
                first.0
            );

            let mut rows = continuations_naming_no_position(&minted);
            // A value written in this service's own cursor ENCODING is no cursor of its own
            // either, however the key its bytes name sorts, so it is no continuation all the same.
            rows.push((
                "a hand-written value in this service's cursor encoding".to_string(),
                hand_written_cursor(),
            ));
            for (form, token) in rows {
                let case = format!("{listing:?} in pages of {page_size:?} continued with {form}");
                let answered = ok(
                    &router,
                    listing.operation(),
                    &listing.request(page_size, Some(&token)),
                )
                .await;
                let served = (listing.delivered(&answered), next_token(&answered));
                assert_eq!(
                    served, first,
                    "case {case:?}: expected the first page {first:?}, got {served:?} in \
                     {answered}"
                );
            }

            // The same page is what an EMPTY member asks for wherever the listing's own member
            // admits an empty value.
            if listing.admits_an_empty_token() {
                let empty = listing.delivered(
                    &ok(
                        &router,
                        listing.operation(),
                        &listing.request(page_size, Some("")),
                    )
                    .await,
                );
                assert_eq!(
                    empty, first.0,
                    "case {listing:?} in pages of {page_size:?} with an empty NextToken: expected \
                     the first page {:?}, got {empty:?}",
                    first.0
                );
            }
        }

        // And a cursor this listing MINTED names a position INSIDE the enumeration, so it is
        // served the remainder from there rather than the first page — which is what makes the
        // pages above an answer to a value carrying no cursor of its own and not to every token.
        let resumed = listing.delivered(
            &ok(
                &router,
                listing.operation(),
                &listing.request(None, Some(&minted)),
            )
            .await,
        );
        assert_eq!(
            resumed,
            whole.get(1..).unwrap_or_default(),
            "case {listing:?}: a minted cursor must deliver the items after the page that minted \
             it, got {resumed:?}"
        );

        // None of those readings consumed anything: the selection is still what a request
        // carrying no continuation is answered.
        let after =
            listing.delivered(&ok(&router, listing.operation(), &listing.request(None, None)).await);
        assert_eq!(
            after, whole,
            "case {listing:?}: expected every item to survive the readings, got {after:?}"
        );
    }
}

#[tokio::test]
async fn a_walk_resumed_with_such_a_continuation_runs_from_the_beginning_and_ends() {
    // The invariant a paginating client depends on: it loops while it is handed a token, and a
    // walk always terminates. Resumed with a value carrying no cursor of the listing's own, the
    // walk is served the FIRST page — the value is no continuation of anything — and then walks the
    // selection through its own cursors, delivering each item exactly once and stopping. Rows
    // differ along the listing walked, the page size and the form the value takes.
    for listing in LISTINGS {
        let router = build_router();
        listing.given(&router).await;
        let held =
            listing.delivered(&ok(&router, listing.operation(), &listing.request(None, None)).await);
        assert_eq!(
            held.len(),
            HELD,
            "case {listing:?}: the items must be stored before they are walked, got {held:?}"
        );

        for page_size in [1_i64, 2] {
            // A walk from the beginning: every item exactly once, in the listing's order, and it
            // terminates.
            let mut collected: Vec<String> = Vec::new();
            let mut carried: Option<String> = None;
            let mut pages = 0_usize;
            loop {
                let answered = ok(
                    &router,
                    listing.operation(),
                    &listing.request(Some(page_size), carried.as_deref()),
                )
                .await;
                pages += 1;
                assert!(
                    pages <= HELD + 1,
                    "case {listing:?} in pages of {page_size}: the walk must end rather than \
                     loop, it was served {pages} pages holding {collected:?}"
                );
                collected.extend(listing.delivered(&answered));
                carried = next_token(&answered);
                if carried.is_none() {
                    break;
                }
            }
            assert_eq!(
                collected.len(),
                HELD,
                "case {listing:?} in pages of {page_size}: expected each of the {HELD} items \
                 exactly once over {pages} pages, got {collected:?}"
            );

            // The same walk resumed with a value this listing can place no cursor for: it is
            // served the first page, walks on through the cursors it is then handed, and stops
            // having delivered each item exactly once.
            for (form, token) in continuations_naming_no_position("") {
                let case = format!("{listing:?} in pages of {page_size} resumed with {form}");
                let mut delivered: Vec<String> = Vec::new();
                let mut carried = Some(token);
                let mut pages = 0_usize;
                while let Some(resume) = carried {
                    let answered = ok(
                        &router,
                        listing.operation(),
                        &listing.request(Some(page_size), Some(&resume)),
                    )
                    .await;
                    pages += 1;
                    assert!(
                        pages <= HELD + 1,
                        "case {case:?}: the walk must end rather than loop, it was served \
                         {pages} pages holding {delivered:?}"
                    );
                    delivered.extend(listing.delivered(&answered));
                    carried = next_token(&answered);
                }
                assert_eq!(
                    delivered, held,
                    "case {case:?}: expected the walk to deliver each item exactly once from the \
                     beginning, got {delivered:?}"
                );
            }
        }
    }
}

#[tokio::test]
async fn the_alarm_listing_answers_such_a_continuation_whatever_the_request_selects() {
    // The rule reaches the SELECTION the request names, not just the unfiltered listing: a value
    // carrying no cursor continues no walk of whatever selection the request's own selectors
    // name, so the FIRST page of that selection is what it is answered. The alarm states are forced
    // rather than evaluated, so the state row selects a known alarm: "Temporarily sets the state
    // of an alarm for testing purposes." (`SetAlarmState`).
    let router = build_router();
    let mut metric_names: Vec<String> = Vec::new();
    for index in 0..2 {
        let name = format!("{PREFIX}metric-{index:03}");
        ok(
            &router,
            "PutMetricAlarm",
            &merged(
                metric_alarm_request(&name),
                &json!({"ActionsEnabled": false, "AlarmActions": [format!("{ACTIONS}{index}")]}),
            ),
        )
        .await;
        metric_names.push(name);
    }
    // One alarm of each OTHER kind as well, so a row naming its type reads a selection that
    // holds something, and a composite alarm whose rule references this suite's metric alarms,
    // so the relationship reads hold something too.
    for kind in [AlarmKind::Composite, AlarmKind::Log] {
        kind.create(
            &router,
            &format!("{PREFIX}{}", kind.alarm_type().to_lowercase()),
            Some(false),
        )
        .await;
    }
    let parent = format!("{PREFIX}parent");
    ok(
        &router,
        "PutCompositeAlarm",
        &json!({
            "AlarmName": &parent,
            "ActionsEnabled": false,
            "AlarmRule": format!(
                "ALARM(\"{}\") OR ALARM(\"{}\")",
                metric_names[0], metric_names[1]
            ),
        }),
    )
    .await;
    ok(
        &router,
        "SetAlarmState",
        &json!({"AlarmName": metric_names[0], "StateValue": "ALARM", "StateReason": "seeded"}),
    )
    .await;

    // (case, the request WITHOUT the continuation)
    let selections: Vec<(&str, Value)> = vec![
        ("no selector at all", json!({})),
        ("a name list", json!({"AlarmNames": metric_names.clone()})),
        ("a name prefix", json!({"AlarmNamePrefix": PREFIX})),
        (
            "a name prefix narrowed by a state",
            json!({"AlarmNamePrefix": PREFIX, "StateValue": "ALARM"}),
        ),
        (
            "an action prefix",
            json!({"ActionPrefix": ACTIONS}),
        ),
        (
            "metric alarms",
            json!({"AlarmNamePrefix": PREFIX, "AlarmTypes": ["MetricAlarm"]}),
        ),
        (
            "composite alarms",
            json!({"AlarmNamePrefix": PREFIX, "AlarmTypes": ["CompositeAlarm"]}),
        ),
        (
            "log alarms",
            json!({"AlarmNamePrefix": PREFIX, "AlarmTypes": ["LogAlarm"]}),
        ),
        (
            "every alarm type",
            json!({
                "AlarmNamePrefix": PREFIX,
                "AlarmTypes": ["MetricAlarm", "CompositeAlarm", "LogAlarm"],
            }),
        ),
        // "If you specify ChildrenOfAlarmName, you cannot specify any other parameters in the
        // request except for MaxRecords and NextToken" — likewise `ParentsOfAlarmName`.
        ("a composite alarm's children", json!({"ChildrenOfAlarmName": &parent})),
        (
            "an alarm's parents",
            json!({"ParentsOfAlarmName": metric_names[0]}),
        ),
    ];

    // Every list the read reports, so a page is read as the client reads it.
    let members = ["MetricAlarms", "CompositeAlarms", "LogAlarms"];

    for (case, request) in selections {
        let baseline = ok(&router, "DescribeAlarms", &request).await;
        let held: usize = members
            .iter()
            .map(|member| alarm_names(&baseline, member).len())
            .sum();
        assert!(
            held > 0,
            "case {case:?}: the selection must hold an alarm before a continuation of it is \
             asserted, got {baseline}"
        );

        for (form, token) in continuations_naming_no_position("") {
            let answered = ok(
                &router,
                "DescribeAlarms",
                &merged(request.clone(), &json!({"NextToken": token})),
            )
            .await;
            for member in members {
                // The answer is a PAGE, not a refusal: every list the read reports is present, and
                // it holds what the same request without the member reports, because the value
                // continues no walk of that selection.
                assert_eq!(
                    alarm_names(&answered, member),
                    alarm_names(&baseline, member),
                    "case {case:?} continued with {form}: expected {member} as the request \
                     without the member reports it, got {answered}"
                );
            }
            assert_eq!(
                next_token(&answered),
                next_token(&baseline),
                "case {case:?} continued with {form}: expected the first page's own token, got \
                 {answered}"
            );
        }

        // The selection itself survived every one of those readings.
        let again = ok(&router, "DescribeAlarms", &request).await;
        let still: usize = members
            .iter()
            .map(|member| alarm_names(&again, member).len())
            .sum();
        assert_eq!(
            still, held,
            "case {case:?}: expected the selection to survive the readings, got {again}"
        );
    }
}

/// The ARN prefix the alarms of the selector table notify under, so one row can select by the
/// action an alarm uses.
const ACTIONS: &str = "arn:aws:sns:us-east-1:000000000000:restart-guard-topic-";

#[tokio::test]
async fn a_listing_whose_model_words_the_refusal_still_refuses_such_a_value() {
    // The BOUNDARY of the rule: it decides what a listing that SERVES a continuation does with a
    // value it cannot place, and changes nothing for the reads of this service that word the
    // modelled `InvalidNextToken` themselves. Rows differ along the listing and the form.
    let router = build_router();
    ok(
        &router,
        "PutMetricAlarm",
        &metric_alarm_request(&format!("{PREFIX}refused")),
    )
    .await;

    for (form, token) in continuations_naming_no_position("") {
        for operation in [
            "DescribeAlarmHistory",
            "ListMetricStreams",
            "DescribeAnomalyDetectors",
        ] {
            let (status, body) = call(&router, operation, &json!({"NextToken": token})).await;
            assert_eq!(
                (status, error_code(&body).as_str()),
                (400, "InvalidNextToken"),
                "case {form:?} on {operation}: expected HTTP 400 InvalidNextToken, got {status} \
                 with {body}"
            );
        }
    }
}
