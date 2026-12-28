// SPDX-License-Identifier: CC0-1.0

//! End-to-end wire tests for SageMaker's `ListModelCards`.
//!
//! Every case goes over the wire (`POST /` with `X-Amz-Target: SageMaker.ListModelCards`,
//! `awsJson1_1`) through the same `MultiServiceRouter` the production router uses, via the
//! `Emulator` harness `inference_deployment_lifecycle` owns, so what these tests exercise
//! is what a real SDK client gets. The card helpers are reused from
//! `model_card_governance`.
//!
//! The tests assert RULES over a TABLE of inputs rather than one recorded call: every
//! documented `SortBy`/`SortOrder` pair, every filter member, every member of the modelled
//! `ModelCardStatus` catalog, every page size from one entry to past the published
//! `MaxResults` bound, and a card that has gained versions beside one that has not.

use serde_json::{json, Value};

use service_com_amazonaws_sagemaker_sagemaker::ops::types::MODEL_CARD_STATUS_VALUES;
use service_com_amazonaws_sagemaker_sagemaker::state::MAX_PAGE_SIZE;

use crate::inference_deployment_lifecycle::{error_code, f64_field, str_field, Emulator, ACCOUNT};
use crate::model_card_governance::{content_with_description, create_body, describe_body};

/// The cards the tables below list, with the `ModelCardStatus` each is created in.
/// Deliberately NOT in name order, and covering every member of the modelled
/// `ModelCardStatus` catalog (see [`every_status_is_covered`]).
const SEEDED: [(&str, &str); 5] = [
    ("demo-approved", "Approved"),
    ("alpha-card", "Draft"),
    ("zeta-archived", "Archived"),
    ("beta-pending", "PendingReview"),
    ("demo-draft", "Draft"),
];

/// The service's own server-side page ceiling, read from the service rather than restated,
/// so changing it does not fail this test for an unrelated reason.
const PAGE_CEILING: usize = MAX_PAGE_SIZE as usize;

/// The `ModelCardName`s a response lists, in response order.
fn listed_names(body: &Value) -> Vec<String> {
    summaries(body)
        .iter()
        .map(|summary| str_field(summary, "ModelCardName"))
        .collect()
}

/// The same names sorted, i.e. the SET a response carries irrespective of its order.
fn listed_set(body: &Value) -> Vec<String> {
    let mut names = listed_names(body);
    names.sort();
    names
}

/// `names` as a sorted set of owned strings, for comparison with [`listed_set`].
fn expected_set(names: &[&str]) -> Vec<String> {
    let mut expected: Vec<String> = names.iter().map(|name| (*name).to_string()).collect();
    expected.sort();
    expected
}

/// The response's `ModelCardSummaries`, which the model marks required — so a response
/// without it is a defect, including on an empty result.
fn summaries(body: &Value) -> Vec<Value> {
    body.get("ModelCardSummaries")
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("expected a ModelCardSummaries list in {body}"))
        .clone()
}

/// The `CreationTime` of every row, in response order.
fn listed_creation_times(body: &Value) -> Vec<f64> {
    summaries(body)
        .iter()
        .map(|summary| f64_field(summary, "CreationTime"))
        .collect()
}

/// Create every card in [`SEEDED`], in the order written there.
async fn seed_cards(emulator: &Emulator) {
    for (name, status) in SEEDED {
        emulator
            .ok(
                "CreateModelCard",
                &create_body(name, status, &content_with_description(name)),
            )
            .await;
    }
}

/// Every seeded card's name, in no particular order.
fn seeded_names() -> Vec<&'static str> {
    SEEDED.iter().map(|(name, _)| *name).collect()
}

/// One `ListModelCards` body: the shared members plus the case's own.
fn list_body(extra: &Value) -> Value {
    let mut body = json!({});
    for (member, value) in extra.as_object().expect("the case body is an object") {
        body[member] = value.clone();
    }
    body
}

/// Assert `times` is ordered the way `descending` says, naming `case` and the values.
///
/// Two cards created in the same millisecond report the same `CreationTime` — the
/// resolution this service serialises a `Timestamp` at — so a creation-time sort is
/// asserted as an ORDERING of the instants the response itself reports, never as a fixed
/// name order that would depend on how fast the host runs the creates.
fn assert_ordered(case: &str, times: &[f64], descending: bool) {
    for pair in times.windows(2) {
        let ordered = if descending {
            pair[0] >= pair[1]
        } else {
            pair[0] <= pair[1]
        };
        assert!(
            ordered,
            "case {case}: expected CreationTime ordered {}, got {times:?}",
            if descending { "descending" } else { "ascending" }
        );
    }
}

/// RULE: the listing covers every stored model card, selected by `NameContains` and
/// `ModelCardStatus` and ordered by `SortBy`/`SortOrder` — defaulting to creation time, as
/// `SortBy`'s model doc states — with the card's name as the tie-break, so cards sharing a
/// sort key keep one order whichever way the page is sorted.
#[tokio::test]
async fn list_model_cards_honours_every_documented_sort_and_filter() {
    let emulator = Emulator::new();
    seed_cards(&emulator).await;

    // Rows differ along sort field (each member of `ModelCardSortBy`), sort order (each
    // member of `ModelCardSortOrder`), whether either is named at all, and the filters'
    // selectivity. `sort_by_name` says which order invariant the row is held to: the exact
    // name order for a `Name` sort, the reported instants' ordering for a creation-time one.
    let cases: Vec<(&str, Value, Vec<&str>, bool, bool)> = vec![
        // (case, extra members, expected set, sorts by name, descending)
        (
            "documented-defaults",
            json!({}),
            seeded_names(),
            false,
            true,
        ),
        (
            "name-ascending",
            json!({ "SortBy": "Name", "SortOrder": "Ascending" }),
            seeded_names(),
            true,
            false,
        ),
        (
            "name-descending",
            json!({ "SortBy": "Name", "SortOrder": "Descending" }),
            seeded_names(),
            true,
            true,
        ),
        (
            "creation-time-ascending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
            seeded_names(),
            false,
            false,
        ),
        (
            "creation-time-descending",
            json!({ "SortBy": "CreationTime", "SortOrder": "Descending" }),
            seeded_names(),
            false,
            true,
        ),
        (
            "sort-order-alone-takes-the-default-sort-key",
            json!({ "SortOrder": "Ascending" }),
            seeded_names(),
            false,
            false,
        ),
        (
            "name-contains-two-matches",
            json!({ "NameContains": "demo", "SortBy": "Name", "SortOrder": "Ascending" }),
            vec!["demo-approved", "demo-draft"],
            true,
            false,
        ),
        (
            "name-contains-one-match",
            json!({ "NameContains": "alpha" }),
            vec!["alpha-card"],
            false,
            true,
        ),
        (
            "name-contains-matches-anywhere-in-the-name",
            json!({ "NameContains": "card" }),
            vec!["alpha-card"],
            false,
            true,
        ),
        (
            "name-contains-no-match",
            json!({ "NameContains": "nothing" }),
            vec![],
            false,
            true,
        ),
        (
            "status-and-name-filters-compose",
            json!({ "NameContains": "demo", "ModelCardStatus": "Draft" }),
            vec!["demo-draft"],
            false,
            true,
        ),
    ];

    for (case, extra, expected, sort_by_name, descending) in cases {
        let listed = emulator.ok("ListModelCards", &list_body(&extra)).await;
        assert_eq!(
            listed_set(&listed),
            expected_set(&expected),
            "case {case}: ListModelCards selection, got {listed:?}"
        );
        assert!(
            listed.get("NextToken").is_none(),
            "case {case}: a complete page must carry no NextToken, got {listed:?}"
        );
        if sort_by_name {
            let mut ordered = expected_set(&expected);
            if descending {
                ordered.reverse();
            }
            assert_eq!(
                listed_names(&listed),
                ordered,
                "case {case}: ListModelCards name order, got {listed:?}"
            );
        } else {
            assert_ordered(case, &listed_creation_times(&listed), descending);
        }
    }

    // `ModelCardStatus` selects exactly the cards in that status — driven over the whole
    // modelled catalog, read from the service rather than restated here.
    for status in MODEL_CARD_STATUS_VALUES {
        let expected: Vec<&str> = SEEDED
            .iter()
            .filter(|(_, seeded)| seeded == status)
            .map(|(name, _)| *name)
            .collect();
        let listed = emulator
            .ok("ListModelCards", &json!({ "ModelCardStatus": status }))
            .await;
        assert_eq!(
            listed_set(&listed),
            expected_set(&expected),
            "case ModelCardStatus={status}: selection, got {listed:?}"
        );
        for summary in summaries(&listed) {
            assert_eq!(
                str_field(&summary, "ModelCardStatus"),
                *status,
                "case ModelCardStatus={status}: every row must carry that status, got {summary:?}"
            );
        }
    }
}

/// RULE: every `ModelCardSummary` replays the stored card — its name, its minted ARN, the
/// approval status its CURRENT (latest) version carries, the instant the CARD was created
/// and the instant it was last modified — so the listing and `DescribeModelCard` report
/// the same card at the same instant, and listing changes nothing a later reader sees.
#[tokio::test]
async fn model_card_summaries_replay_what_describe_reports() {
    let emulator = Emulator::new();
    seed_cards(&emulator).await;

    let listed = emulator.ok("ListModelCards", &json!({})).await;
    assert_eq!(
        summaries(&listed).len(),
        SEEDED.len(),
        "every stored card must be listed, got {listed:?}"
    );

    for summary in summaries(&listed) {
        let name = str_field(&summary, "ModelCardName");
        assert_eq!(
            str_field(&summary, "ModelCardArn"),
            format!("arn:aws:sagemaker:us-east-1:{ACCOUNT}:model-card/{name}"),
            "case {name}: the summary must carry the minted ARN, got {summary:?}"
        );

        // The reader is the reference: the summary carries the same members it reports.
        let described = emulator
            .ok("DescribeModelCard", &describe_body(&name, None))
            .await;
        for member in ["ModelCardName", "ModelCardArn", "ModelCardStatus"] {
            assert_eq!(
                str_field(&summary, member),
                str_field(&described, member),
                "case {name}: {member} must agree with DescribeModelCard, got {summary:?} and \
                 {described:?}"
            );
        }
        for member in ["CreationTime", "LastModifiedTime"] {
            assert_eq!(
                f64_field(&summary, member),
                f64_field(&described, member),
                "case {name}: {member} must agree with DescribeModelCard, got {summary:?} and \
                 {described:?}"
            );
        }
    }

    // Listing is a read: a second call reports exactly the same thing.
    let again = emulator.ok("ListModelCards", &json!({})).await;
    assert_eq!(
        again, listed,
        "a listing must change nothing a later caller sees, got {again:?} then {listed:?}"
    );
}

/// RULE: a card is VERSIONED while the listing is per CARD, so the summary reports the
/// approval status and the modification instant of the card's CURRENT (latest) version,
/// while `CreationTime` stays the instant the CARD came into being and does not move as
/// the card gains versions.
#[tokio::test]
async fn a_summary_reports_the_card_creation_and_its_latest_version() {
    let emulator = Emulator::new();
    let card = "versioned-card";
    emulator
        .ok(
            "CreateModelCard",
            &create_body(card, "Draft", &content_with_description("first")),
        )
        .await;

    let before = emulator
        .ok("ListModelCards", &json!({ "NameContains": card }))
        .await;
    let created_at = f64_field(&summaries(&before)[0], "CreationTime");

    // Rows differ along what the update changes: new content (a new version), a new status
    // (the latest version moves), and both in one call.
    let cases: [(&str, Value, &str); 3] = [
        (
            "content-only",
            json!({ "ModelCardName": card, "Content": content_with_description("second") }),
            "Draft",
        ),
        (
            "status-only",
            json!({ "ModelCardName": card, "ModelCardStatus": "PendingReview" }),
            "PendingReview",
        ),
        (
            "content-and-status",
            json!({
                "ModelCardName": card,
                "Content": content_with_description("third"),
                "ModelCardStatus": "Approved",
            }),
            "Approved",
        ),
    ];

    for (case, update, expected_status) in cases {
        emulator.ok("UpdateModelCard", &update).await;

        let listed = emulator
            .ok("ListModelCards", &json!({ "NameContains": card }))
            .await;
        let summary = summaries(&listed)
            .into_iter()
            .next()
            .unwrap_or_else(|| panic!("case {case}: a summary for {card}, got {listed:?}"));
        assert_eq!(
            str_field(&summary, "ModelCardStatus"),
            expected_status,
            "case {case}: the summary reports the latest version's status, got {summary:?}"
        );
        assert_eq!(
            f64_field(&summary, "CreationTime"),
            created_at,
            "case {case}: the card's CreationTime must not move, got {summary:?}"
        );
        // The card's first version still reports the same creation instant, which is what
        // the summary carries: the listing reports when the CARD was created.
        let first = emulator
            .ok("DescribeModelCard", &describe_body(card, Some(1)))
            .await;
        assert_eq!(
            f64_field(&first, "CreationTime"),
            created_at,
            "case {case}: version 1's CreationTime is the card's, got {first:?}"
        );
        // The modification instant follows the card's CURRENT version.
        let latest = emulator
            .ok("DescribeModelCard", &describe_body(card, None))
            .await;
        assert_eq!(
            f64_field(&summary, "LastModifiedTime"),
            f64_field(&latest, "LastModifiedTime"),
            "case {case}: LastModifiedTime must follow the latest version, got {summary:?} and \
             {latest:?}"
        );
    }
}

/// RULE: each creation-time bound is INCLUSIVE and selects exactly the cards on its side of
/// the instant — so a bound copied straight out of a prior response's `CreationTime` still
/// selects the card that reported it — and the bounds compose with each other and with the
/// name filter.
#[tokio::test]
async fn list_model_cards_filter_on_the_creation_time_bounds() {
    let emulator = Emulator::new();
    seed_cards(&emulator).await;

    let listed = emulator
        .ok(
            "ListModelCards",
            &json!({ "SortBy": "CreationTime", "SortOrder": "Ascending" }),
        )
        .await;
    let created = listed_creation_times(&listed);
    assert_eq!(
        created.len(),
        SEEDED.len(),
        "expected one instant per seeded card, got {listed:?}"
    );
    let rows = summaries(&listed);
    let earliest = created[0];
    let latest = *created
        .last()
        .expect("the seeded cards reported their instants");
    // The cards that reported the latest instant, by name: an inclusive bound ON that
    // instant must still select exactly them.
    let at_latest: Vec<&str> = SEEDED
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| {
            rows.iter().any(|summary| {
                str_field(summary, "ModelCardName") == *name
                    && f64_field(summary, "CreationTime") >= latest
            })
        })
        .collect();

    // Rows differ along which bound is used, which side it selects, how many bounds
    // compose, whether a bound sits exactly on a reported instant, and whether it excludes
    // everything. A bound a second away from every instant is unambiguous whatever the
    // host's speed, because the whole seed runs in one process without waiting.
    let cases: Vec<(&str, Value, Vec<&str>)> = vec![
        (
            "a-bound-before-every-card",
            json!({ "CreationTimeAfter": earliest - 1.0 }),
            seeded_names(),
        ),
        (
            "a-bound-after-every-card",
            json!({ "CreationTimeBefore": latest + 1.0 }),
            seeded_names(),
        ),
        (
            "after-a-bound-past-every-card",
            json!({ "CreationTimeAfter": latest + 1.0 }),
            vec![],
        ),
        (
            "before-a-bound-ahead-of-every-card",
            json!({ "CreationTimeBefore": earliest - 1.0 }),
            vec![],
        ),
        (
            "both-bounds-around-the-whole-set",
            json!({ "CreationTimeAfter": earliest - 1.0, "CreationTimeBefore": latest + 1.0 }),
            seeded_names(),
        ),
        (
            "a-bound-that-excludes-everything",
            json!({ "CreationTimeAfter": latest + 3600.0 }),
            vec![],
        ),
        (
            "an-inclusive-after-bound-on-a-reported-instant",
            json!({ "CreationTimeAfter": latest }),
            at_latest.clone(),
        ),
        (
            "a-bound-combined-with-the-name-filter",
            json!({ "CreationTimeAfter": earliest - 1.0, "NameContains": "alpha" }),
            vec!["alpha-card"],
        ),
        (
            "a-bound-combined-with-the-status-filter",
            json!({ "CreationTimeBefore": latest + 1.0, "ModelCardStatus": "Archived" }),
            vec!["zeta-archived"],
        ),
    ];

    for (case, extra, expected) in cases {
        let listed = emulator.ok("ListModelCards", &list_body(&extra)).await;
        assert_eq!(
            listed_set(&listed),
            expected_set(&expected),
            "case {case}: selection, got {listed:?}"
        );
    }

    // An inclusive `CreationTimeBefore` on the earliest reported instant selects every card
    // that reported it, i.e. at least the first one — the mirror of the row above.
    let listed = emulator
        .ok("ListModelCards", &json!({ "CreationTimeBefore": earliest }))
        .await;
    assert!(
        !listed_names(&listed).is_empty(),
        "case an-inclusive-before-bound-on-a-reported-instant: expected the card that \
         reported it, got {listed:?}"
    );
}

/// RULE: paging walks the whole ordered result exactly once — each page holds at most the
/// effective page size, a `NextToken` is present only while more remain, and feeding it
/// back resumes immediately after the previous page. The page is capped server-side, so no
/// single call serialises the whole store however large `MaxResults` is.
#[tokio::test]
async fn list_model_cards_paging_walks_the_whole_result_exactly_once() {
    let emulator = Emulator::new();
    // More cards than the service's page ceiling, so a capped page and an uncapped one are
    // distinguishable.
    let names: Vec<String> = (0..PAGE_CEILING + 3)
        .map(|index| format!("card-{index:03}"))
        .collect();
    for name in &names {
        emulator
            .ok(
                "CreateModelCard",
                &create_body(name, "Draft", &content_with_description(name)),
            )
            .await;
    }

    // Rows: every page size from one entry up to past the end of the result set, plus both
    // published bounds of `MaxResults` (`range 1..100`, from
    // smithy_query(query="operation",operation="ListModelCards")), and the absent one,
    // which takes the service's own ceiling.
    for page_size in [
        Some(1_usize),
        Some(2),
        Some(7),
        Some(52),
        Some(53),
        Some(100),
        None,
    ] {
        let case = format!("MaxResults={page_size:?}");
        let cap = page_size.map_or(PAGE_CEILING, |size| size.min(PAGE_CEILING));
        let mut seen: Vec<String> = Vec::new();
        let mut token: Option<String> = None;
        let mut pages = 0;
        loop {
            let mut body = json!({ "SortBy": "Name", "SortOrder": "Ascending" });
            if let Some(size) = page_size {
                body["MaxResults"] = json!(size);
            }
            if let Some(ref value) = token {
                body["NextToken"] = Value::String(value.clone());
            }
            let listed = emulator.ok("ListModelCards", &body).await;
            let page = listed_names(&listed);
            assert!(
                page.len() <= cap,
                "case {case}: a page must hold at most {cap} entries, got {}",
                page.len()
            );
            seen.extend(page);
            token = listed
                .get("NextToken")
                .and_then(Value::as_str)
                .map(str::to_string);
            pages += 1;
            assert!(
                pages <= names.len() + 1,
                "case {case}: paging must terminate, got {} entries",
                seen.len()
            );
            if token.is_none() {
                break;
            }
        }
        assert_eq!(
            seen, names,
            "case {case}: paging must walk the whole ordered result exactly once"
        );
    }
}

/// RULE: an input outside a documented value set is refused with HTTP 400 rather than
/// silently ignored, and the refusal writes nothing.
#[tokio::test]
async fn list_model_cards_refuse_inputs_outside_the_documented_value_sets() {
    let emulator = Emulator::new();
    seed_cards(&emulator).await;

    // Rows: one outside each documented value set — `ModelCardSortBy`,
    // `ModelCardSortOrder`, `ModelCardStatus`, an unminted `NextToken`, `MaxResults` one
    // past each published bound (`range 1..100`), and the two `EntityName` members outside
    // len 1..63 / `^[a-zA-Z0-9](-*[a-zA-Z0-9]){0,62}$`.
    let too_long = "a".repeat(64);
    let cases: Vec<(&str, Value)> = vec![
        ("sort-by-outside-the-enum", json!({ "SortBy": "Nope" })),
        (
            "sort-order-outside-the-enum",
            json!({ "SortOrder": "Sideways" }),
        ),
        (
            "status-outside-the-enum",
            json!({ "ModelCardStatus": "Rejected" }),
        ),
        (
            "next-token-that-names-no-boundary",
            json!({ "NextToken": "not-a-token" }),
        ),
        ("max-results-below-1", json!({ "MaxResults": 0 })),
        ("max-results-above-100", json!({ "MaxResults": 101 })),
        (
            "name-contains-with-an-illegal-character",
            json!({ "NameContains": "bad name" }),
        ),
        (
            "name-contains-past-63",
            json!({ "NameContains": too_long.clone() }),
        ),
    ];

    for (case, extra) in cases {
        let (status, parsed) = emulator.call("ListModelCards", &list_body(&extra)).await;
        assert_eq!(
            status, 400,
            "case {case}: the listing must be refused, got {status} with {parsed}"
        );
        assert_eq!(
            error_code(&parsed),
            "ValidationException",
            "case {case}: refusal code, got {parsed:?}"
        );
    }

    // Nothing above reached state: every seeded card is still listed, and still readable
    // through the reader.
    let listed = emulator.ok("ListModelCards", &json!({})).await;
    assert_eq!(
        listed_set(&listed),
        expected_set(&seeded_names()),
        "a refused request must write nothing, got {listed:?}"
    );
    for (name, status) in SEEDED {
        let described = emulator
            .ok("DescribeModelCard", &describe_body(name, None))
            .await;
        assert_eq!(
            str_field(&described, "ModelCardStatus"),
            status,
            "case {name}: the card must still read back unchanged, got {described:?}"
        );
    }
}

/// RULE: a store holding no model card lists nothing — the required
/// `ModelCardSummaries` member is present and empty, never absent, and never a refusal.
#[tokio::test]
async fn an_empty_store_lists_no_model_cards() {
    let emulator = Emulator::new();
    for (case, body) in [
        ("no-members", json!({})),
        ("with-a-name-filter", json!({ "NameContains": "nothing" })),
        ("with-a-status-filter", json!({ "ModelCardStatus": "Draft" })),
    ] {
        let listed = emulator.ok("ListModelCards", &body).await;
        assert!(
            summaries(&listed).is_empty(),
            "case {case}: expected an empty ModelCardSummaries, got {listed:?}"
        );
        assert!(
            listed.get("NextToken").is_none(),
            "case {case}: an empty page must carry no NextToken, got {listed:?}"
        );
    }
}

/// RULE (catalog): the statuses the tables above drive over are the modelled
/// `ModelCardStatus` members, read from the service, so a member added to the model fails
/// here rather than going untested.
#[test]
fn every_status_is_covered() {
    for status in MODEL_CARD_STATUS_VALUES {
        assert!(
            SEEDED.iter().any(|(_, seeded)| seeded == status),
            "case {status}: expected a seeded card in that status, got {:?}",
            SEEDED
        );
    }
}
