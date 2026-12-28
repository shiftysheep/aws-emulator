// SPDX-License-Identifier: CC0-1.0

//! The `NextToken` values that name no position inside a listing of this service: the EMPTY member
//! asks for the beginning, and every other value it can place no cursor of its own for asks for
//! the end.
//!
//! THE RULE: a `NextToken` names a POSITION the enumeration already reached — "The token returned
//! by a previous call to indicate that there is more data available."
//! (`DescribeAlarmsInput$NextToken`), "The token returned from a previous call to indicate where
//! to continue retrieving results." (`ListAlarmMuteRulesInput$NextToken`) — and an EMPTY value is
//! no continuation at all: the member is a plain string carrying no constraint, so an empty one
//! satisfies the schema and the only page it can name is the FIRST, exactly as the ABSENT member
//! does. Every OTHER value carrying no cursor of this listing's own — one minted elsewhere, kept
//! from another walk or rewritten in transit — names no position INSIDE this enumeration, so a
//! listing that serves such a value rather than refusing it answers the END of it: the item lists
//! present and EMPTY with no token (`crate::unresumable_page_token`).
//! A listing whose own model words the refusal still REFUSES such a value; the rule is about what
//! a listing that serves a page does with it.
//!
//! The rows span what the rule generalises over: WHICH listing is read (the two reads of this
//! service that serve such a token — the alarm listing and the alarm mute rule listing; the metric
//! data query definition listing REFUSES such a value instead, which is its own suite
//! `crate::query_definition_listing_token_refusal`), the page size the request asks for (the member
//! left out, one,
//! and a size that cuts the selection), the SELECTORS the request narrows the alarm listing by (a
//! name list, a name list with a state filter, and a name prefix), and the FORM a non-empty value
//! carrying no cursor takes (a word, a hexadecimal value whose bytes are no text, a padded base64
//! blob of the form another service carries a cursor in, a long opaque value, and a cursor this
//! listing really minted with text appended) — beside the value that DOES name a position: a
//! cursor the listing minted, which resumes where it points.

use serde_json::{json, Value};
use smithy_server_runtime::MultiServiceRouter;

// The mute-rule request builder and its reader already exist beside this suite, for the same
// resource: this suite writes and reads a rule through them rather than a second copy.
use crate::alarm_mute_rules::{listed_arns, put_request};
use crate::harness::{build_router, call, error_code, metric_alarm_request, ok};

/// The prefix every item this suite writes is named under, so a listing it reads holds exactly
/// what the suite created.
const PREFIX: &str = "ignored-token-";

/// How many items each listing of this suite holds: more than the smallest page size, so a page
/// cut at one leaves items over and owes a token of its own.
const HELD: usize = 3;

/// One of the listings of this service that SERVE such a value instead of refusing one.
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
            Self::Alarms => alarm_names(answered),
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

/// The alarm names a `DescribeAlarms` answer reports, in the order it reported them.
fn alarm_names(answered: &Value) -> Vec<String> {
    answered
        .get("MetricAlarms")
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

/// Each FORM a NON-EMPTY value carrying no cursor of this service's own takes, `minted` being a
/// cursor a listing really issued so the last row is that cursor damaged rather than a value
/// written out by hand.
///
/// Every cursor this service mints is hexadecimal text (`crate::state::encode_page_token`), so
/// none of these carries one: a word is no hexadecimal value at all, `fffe` is hexadecimal whose
/// bytes are no text, and the blobs are the forms a token travels in between systems.
fn carrying_no_cursor(minted: &str) -> Vec<(String, String)> {
    let mut rows = vec![
        ("a word".to_string(), "not-a-real-token-xyz".to_string()),
        (
            "a hexadecimal value whose bytes are no text".to_string(),
            "fffe".to_string(),
        ),
        (
            "a padded base64 blob of another service's form".to_string(),
            "eyJuZXh0IjoiaXRlbSJ9".to_string(),
        ),
        ("a long opaque value".to_string(), "z".repeat(200)),
    ];
    if !minted.is_empty() {
        rows.push((
            "a minted cursor with text appended".to_string(),
            format!("{minted}zz"),
        ));
    }
    rows
}

#[tokio::test]
async fn every_next_token_carrying_no_cursor_asks_for_the_end_of_the_enumeration() {
    // The page sizes: the member left out, one, and a size that cuts the selection in two.
    let page_sizes: [Option<i64>; 3] = [None, Some(1), Some(2)];

    for listing in LISTINGS {
        let router = build_router();
        listing.given(&router).await;

        // A cursor this listing really minted, taken from a page of one, so the damaged form
        // offered below is that cursor broken.
        let minted = next_token(
            &ok(
                &router,
                listing.operation(),
                &listing.request(Some(1), None),
            )
            .await,
        )
        .unwrap_or_else(|| panic!("{listing:?}: a page of one of {HELD} items owes a token"));

        for page_size in page_sizes {
            // What the request is answered carrying NO member: the page the EMPTY member must be
            // answered too, token included.
            let baseline = ok(
                &router,
                listing.operation(),
                &listing.request(page_size, None),
            )
            .await;
            let expected = (listing.delivered(&baseline), next_token(&baseline));
            assert_eq!(
                expected.0.len(),
                page_size
                    .map_or(HELD, |size| usize::try_from(size).unwrap_or(HELD).min(HELD)),
                "case {listing:?} in pages of {page_size:?}: the items must be stored before they \
                 are paged, got {:?}",
                expected.0
            );

            if listing.admits_an_empty_token() {
                let answered = ok(
                    &router,
                    listing.operation(),
                    &listing.request(page_size, Some("")),
                )
                .await;
                let served = (listing.delivered(&answered), next_token(&answered));
                assert_eq!(
                    served, expected,
                    "case {listing:?} in pages of {page_size:?} with an empty NextToken: expected \
                     the page asked for without the member {expected:?}, got {served:?} in \
                     {answered}"
                );
            }

            // Every OTHER value carrying no cursor names no position inside this enumeration
            // either, so each asks for the END of it: the empty page that ends a walk.
            for (form, token) in carrying_no_cursor(&minted) {
                let case = format!("{listing:?} in pages of {page_size:?} with {form} ({token:?})");
                let answered = ok(
                    &router,
                    listing.operation(),
                    &listing.request(page_size, Some(&token)),
                )
                .await;
                let served = (listing.delivered(&answered), next_token(&answered));
                assert_eq!(
                    served,
                    (Vec::<String>::new(), None),
                    "case {case:?}: expected the empty page that ends the walk, got {served:?} in \
                     {answered}"
                );
            }
        }

        // The other half of the rule: a cursor this listing MINTED names a position, so it is
        // answered the remainder from there — which is what makes the pages above an answer to a
        // value carrying NO cursor and not to every token.
        let whole = listing.delivered(&ok(&router, listing.operation(), &listing.request(None, None)).await);
        let resumed = ok(
            &router,
            listing.operation(),
            &listing.request(None, Some(&minted)),
        )
        .await;
        assert_eq!(
            listing.delivered(&resumed),
            whole.get(1..).unwrap_or_default(),
            "case {listing:?}: a minted cursor must deliver the items after the page that minted \
             it, got {resumed}"
        );

        // And a value written by hand in the ENCODING this service carries its cursors in is no
        // cursor of this listing's own either, however the key its bytes name sorts: `~` is the
        // last printable ASCII character, so the key below sorts past every item this suite writes.
        let hand_written = ::hex::encode(format!("{PREFIX}~").as_bytes());
        let answered = ok(
            &router,
            listing.operation(),
            &listing.request(None, Some(&hand_written)),
        )
        .await;
        assert_eq!(
            listing.delivered(&answered),
            Vec::<String>::new(),
            "case {listing:?}: a hand-written value in this service's cursor encoding carries no \
             cursor of this listing, so the end of the enumeration is answered, got {answered}"
        );

        // None of those readings consumed anything.
        let after = listing.delivered(&ok(&router, listing.operation(), &listing.request(None, None)).await);
        assert_eq!(
            after, whole,
            "case {listing:?}: expected every item to survive the readings, got {after:?}"
        );
    }
}

#[tokio::test]
async fn the_selectors_of_the_alarm_listing_still_scope_the_walk_such_a_member_ends() {
    // The rule reaches the SELECTION the request names, not just the unfiltered listing: a member
    // carrying no cursor names no position inside the enumeration those selectors describe, so it
    // asks for the END of that selection and is answered its empty page — while the selection
    // itself is still what the same request without the member reports. The states are forced
    // rather than evaluated, so the state filter selects a known alarm: "Temporarily sets the
    // state of an alarm for testing purposes." (`SetAlarmState`).
    let router = build_router();
    for index in 0..HELD {
        ok(
            &router,
            "PutMetricAlarm",
            &metric_alarm_request(&format!("{PREFIX}{index:03}")),
        )
        .await;
    }
    let names: Vec<String> = (0..HELD).map(|i| format!("{PREFIX}{i:03}")).collect();
    ok(
        &router,
        "SetAlarmState",
        &json!({"AlarmName": names[0], "StateValue": "ALARM", "StateReason": "seeded"}),
    )
    .await;

    // (case, the request WITHOUT the member, the alarms that selection holds)
    let selections: Vec<(&str, Value, Vec<String>)> = vec![
        (
            "a name list and a page size wider than it",
            json!({"AlarmNames": [names[0], names[2]], "MaxRecords": 5}),
            vec![names[0].clone(), names[2].clone()],
        ),
        (
            "a name list narrowed by the state the first alarm was forced into",
            json!({"AlarmNames": [names[0], names[1]], "StateValue": "ALARM"}),
            vec![names[0].clone()],
        ),
        (
            "a name prefix",
            json!({"AlarmNamePrefix": PREFIX}),
            names.clone(),
        ),
    ];

    for (case, request, expected) in selections {
        let baseline = ok(&router, "DescribeAlarms", &request).await;
        assert_eq!(
            alarm_names(&baseline),
            expected,
            "case {case:?}: expected the selection {expected:?}, got {baseline}"
        );

        // The EMPTY member is no continuation, so the same selection is answered.
        let mut empty = request.clone();
        empty["NextToken"] = json!("");
        let answered = ok(&router, "DescribeAlarms", &empty).await;
        assert_eq!(
            alarm_names(&answered),
            expected,
            "case {case:?} with an empty NextToken: expected the same selection {expected:?}, got \
             {answered}"
        );

        for (form, token) in carrying_no_cursor("") {
            let mut resumed = request.clone();
            resumed["NextToken"] = json!(token);
            let answered = ok(&router, "DescribeAlarms", &resumed).await;
            assert_eq!(
                alarm_names(&answered),
                Vec::<String>::new(),
                "case {case:?} with {form} ({token:?}): expected the empty page that ends the walk \
                 of that selection, got {answered}"
            );
            // The answer is a page, not a refusal: every list the read reports is present.
            for member in ["MetricAlarms", "CompositeAlarms", "LogAlarms"] {
                assert_eq!(
                    answered.get(member).and_then(Value::as_array),
                    Some(&vec![]),
                    "case {case:?} with {form}: expected {member} present and empty, got {answered}"
                );
            }
        }

        // The selection itself survived every one of those readings.
        let again = ok(&router, "DescribeAlarms", &request).await;
        assert_eq!(
            alarm_names(&again),
            expected,
            "case {case:?}: expected the selection to survive the readings, got {again}"
        );
    }
}

#[tokio::test]
async fn a_listing_whose_model_declares_the_refusal_still_refuses_such_a_value() {
    // The boundary of the rule: it decides what a listing that SERVES a page does with a value
    // carrying no cursor, and changes nothing for the reads that word the modelled
    // `InvalidNextToken` themselves. Rows differ along the listing and the form the value takes.
    let router = build_router();
    ok(
        &router,
        "PutMetricAlarm",
        &metric_alarm_request(&format!("{PREFIX}refused")),
    )
    .await;

    for (form, token) in carrying_no_cursor("") {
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
