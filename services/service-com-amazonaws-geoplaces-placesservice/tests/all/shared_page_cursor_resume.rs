// SPDX-License-Identifier: CC0-1.0

//! Where a paginated search resumes, and how it refuses a cursor it cannot resume
//! from, is ONE rule of this service rather than one per operation.
//!
//! A `NextToken` is an offset into the sequence one query produced, so reading a
//! cursor back is the same step wherever it happens: an absent member starts at the
//! beginning of the sequence, the cursor a response handed out resumes after the
//! page that carried it, and anything else — a string no response of this service
//! ever carried, a cursor another operation minted, a cursor another query of the
//! same operation minted — is refused as a cursor that names no page of this
//! request, with the one wording this service gives such a member
//! (`'NextToken' must be a valid token.`).
//!
//! The rows below are every paginated operation of the service crossed with what
//! the rule generalises over — no cursor, the minted cursor, and the kinds of
//! cursor that name no page of the request (undecodable, truncated, another
//! operation's, another query's) — so the rule is asserted once over both
//! operations instead of per operation, and the two are asserted to refuse
//! IDENTICALLY. The emulator is driven as real HTTP through the same router the
//! front door serves, reusing the harness in [`crate::places_catalog`].

use serde_json::{json, Value};

use crate::places_catalog::{
    assert_member_refusal, error_message, field_entries, place_ids, text,
    with_world_search_area, Emulator, WORLD_BOX,
};

/// The routes of the two paginated searches (this crate's `OPERATIONS.md`).
const SEARCH_TEXT: &str = "/v2/search-text";
/// See [`SEARCH_TEXT`].
const SEARCH_NEARBY: &str = "/v2/search-nearby";

/// The member a refused resume names, as the model spells it
/// (`SearchTextRequest$NextToken`, `SearchNearbyRequest$NextToken`).
const NEXT_TOKEN: &str = "NextToken";

/// The rule this service words a cursor it cannot resume with.
const INVALID_TOKEN: &str = "'NextToken' must be a valid token.";

/// One paginated search: the query a cursor is minted under, and another query of
/// the SAME operation, whose sequence the first query's cursor names no page of.
struct PaginatedSearch {
    case: &'static str,
    path: &'static str,
    query: Value,
    other_query: Value,
}

/// Both paginated operations, each with a query that matches more places than one
/// page holds.
fn paginated_searches(anchor: [f64; 2]) -> Vec<PaginatedSearch> {
    vec![
        PaginatedSearch {
            case: "SearchText",
            path: SEARCH_TEXT,
            query: json!({"QueryText": "Seattle", "Filter": {"BoundingBox": WORLD_BOX}}),
            other_query: json!({"QueryText": "coffee", "Filter": {"BoundingBox": WORLD_BOX}}),
        },
        PaginatedSearch {
            case: "SearchNearby",
            path: SEARCH_NEARBY,
            query: json!({"QueryPosition": anchor, "QueryRadius": 20_000}),
            other_query: json!({"QueryPosition": anchor, "QueryRadius": 10_000}),
        },
    ]
}

/// `query` with a page size, and with `token` when one is being resumed.
fn paged(query: &Value, max_results: i64, token: Option<&str>) -> Value {
    let mut body = query.clone();
    body["MaxResults"] = json!(max_results);
    if let Some(token) = token {
        body[NEXT_TOKEN] = json!(token);
    }
    body
}

/// Every paginated operation reads its `NextToken` through one rule: no cursor
/// starts at the beginning, the minted cursor resumes after its page, and a cursor
/// naming no page of this request is refused the same way whichever operation was
/// asked.
#[tokio::test]
async fn every_paginated_search_resumes_or_refuses_a_cursor_alike() {
    let emulator = Emulator::new();
    let anchor = emulator
        .catalog()
        .into_iter()
        .find(|place| place.name == "Seattle" && place.place_type == "Locality")
        .expect("the catalog seeds the locality of Seattle")
        .position;

    let searches = paginated_searches(anchor);

    // The cursor each operation mints for its own query, so each can be replayed
    // against the other operation below.
    let mut minted: Vec<String> = Vec::new();
    for search in &searches {
        let case = search.case;

        // The whole sequence the query produces: what the pages below are offsets
        // into. `MaxResults` tops out at the modeled ceiling of 100
        // (`SearchTextRequest$MaxResults`, `range 1..100`).
        let whole = emulator
            .post_ok(&format!("{case}/whole-sequence"), search.path, &paged(&search.query, 100, None))
            .await;
        let sequence = place_ids(&whole);
        assert!(
            sequence.len() > 1,
            "case {case}/whole-sequence: expected the query to match more places than one \
             page holds, got {sequence:?}"
        );
        assert!(
            text(&whole, NEXT_TOKEN).is_empty(),
            "case {case}/whole-sequence: expected the last page to carry no cursor, got {whole}"
        );

        // No cursor: the first page of that same sequence.
        let first = emulator
            .post_ok(&format!("{case}/no-cursor"), search.path, &paged(&search.query, 1, None))
            .await;
        assert_eq!(
            place_ids(&first),
            sequence[..1].to_vec(),
            "case {case}/no-cursor: expected the start of the sequence {:?}, got {:?}",
            sequence[..1].to_vec(),
            place_ids(&first)
        );
        let token = text(&first, NEXT_TOKEN);
        assert!(
            !token.is_empty(),
            "case {case}/no-cursor: expected a capped page over several matches to hand out \
             a cursor, got {first}"
        );

        // The minted cursor: the page AFTER the one that handed it out.
        let resumed = emulator
            .post_ok(
                &format!("{case}/minted-cursor"),
                search.path,
                &paged(&search.query, 1, Some(&token)),
            )
            .await;
        assert_eq!(
            place_ids(&resumed),
            sequence[1..2].to_vec(),
            "case {case}/minted-cursor: expected the next place of the sequence {:?}, got {:?}",
            sequence[1..2].to_vec(),
            place_ids(&resumed)
        );

        minted.push(token);
    }

    // Each kind of cursor that names no page of the request, and the refusal every
    // operation answers it with.
    let mut refusals: Vec<(String, Vec<(String, String)>)> = Vec::new();
    for (index, search) in searches.iter().enumerate() {
        let case = search.case;
        let token = &minted[index];
        let foreign = &minted[(index + 1) % minted.len()];
        let unresumable: Vec<(&str, String)> = vec![
            // Not the encoding any cursor this service hands out is written in.
            ("not-a-token", "not-a-token".to_string()),
            // Well-formed hex, but no cursor ever carried this payload.
            (
                "hex-of-text-no-cursor-carries",
                hex::encode("not-a-cursor-this-service-minted"),
            ),
            // A prefix of a minted cursor: a cursor stands for exactly the string a
            // response handed out.
            ("truncated-minted-cursor", token[..token.len() - 2].to_string()),
            // A cursor the OTHER paginated operation minted: its offset indexes
            // that operation's sequence, not this one's.
            ("minted-by-the-other-operation", foreign.clone()),
        ];

        for (spelling, cursor) in unresumable {
            let request = with_world_search_area(search.path, paged(&search.query, 1, Some(&cursor)));
            let call = emulator.post(search.path, &request).await;
            let label = format!("{case}/{spelling}");
            assert_member_refusal(&label, &call, NEXT_TOKEN, INVALID_TOKEN);
            refusals.push((error_message(&call), field_entries(&call)));
        }

        // A cursor minted for ANOTHER query of this same operation.
        let request =
            with_world_search_area(search.path, paged(&search.other_query, 1, Some(token)));
        let call = emulator.post(search.path, &request).await;
        let label = format!("{case}/minted-for-another-query");
        assert_member_refusal(&label, &call, NEXT_TOKEN, INVALID_TOKEN);
        refusals.push((error_message(&call), field_entries(&call)));
    }

    // One rule, so every refusal above — both operations, every kind of cursor —
    // is worded and fielded identically.
    let first = refusals
        .first()
        .expect("the table refuses at least one cursor per operation")
        .clone();
    for (message, fields) in &refusals {
        assert_eq!(
            (message.clone(), fields.clone()),
            first,
            "case shared-refusal: expected every operation to refuse an unresumable cursor \
             alike, got {message:?} with {fields:?} beside {first:?}"
        );
    }
}
