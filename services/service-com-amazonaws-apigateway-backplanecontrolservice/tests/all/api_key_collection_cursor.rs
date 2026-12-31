// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `position` CURSOR the account's API KEYS are walked by.
//!
//! The RULE under test, asserted over a SET of walks rather than one recorded call:
//!
//! > The `position` `GetApiKeys` hands back is "the current pagination position in the paged
//! > result set": the IDENTIFIER of the last API key the page reported, handed back verbatim as
//! > the `position` query parameter of the next call, which resumes the walk after that key. A
//! > page the collection holds nothing after hands back no cursor, which is what ends a walk,
//! > and a value naming no key of the sequence being walked names no position at all, so it is
//! > refused rather than read as some insertion point in it.
//!
//! That is the reading every `position`/`limit` collection of this control plane walked by an
//! element's own identifier shares (`crate::listing_page_cursor_form`); the ONE that reads
//! otherwise is the documentation parts of an api, whose cursor is the LOCATION a part documents
//! (`crate::documentation_part_cursor_point`). So a client of this listing may resume from a key
//! it already holds, which is what makes the cursor usable across processes.
//!
//! The rows span what the rule generalises over: the size of the collection crossed with the
//! page size the walk is cut at (one at a time, in windows that divide the collection and in
//! windows that do not, and one page larger than the collection), which key of the collection a
//! caller resumes from, and the forms of a value a caller could send as a cursor that names no
//! key of the collection.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the multi-service
//! router into the mounted service — so what is asserted is what a client sees. [`Gateway`] and
//! friends are this crate's one wire-test harness, reused from the sibling `api_key_collection`
//! suite.

use serde_json::json;

use crate::rest_api_lifecycle::{assert_failure, page_items, string_member, Answer, Gateway};

/// The sentence this service refuses a `position` it did not issue with: fixed text, naming
/// nothing of the request. Written out here rather than imported from the state module's own
/// constant on purpose: a refusal test that reads the sentence from the code it tests cannot
/// fail.
const INVALID_POSITION: &str = "Invalid position parameter";

/// One API key per element, created in the order the collection reports them, as `(id, value)`.
async fn stand_up(gateway: &Gateway, count: usize) -> Vec<(String, String)> {
    let mut created = Vec::with_capacity(count);
    for index in 0..count {
        let case = format!("CreateApiKey(#{index})");
        let answer = gateway
            .call(
                "POST",
                "/apikeys",
                Some(json!({ "name": format!("cursor-key-{index:03}") })),
            )
            .await;
        assert_eq!(
            answer.status, 201,
            "case {case}: expected 201, got {} with {:?}",
            answer.status, answer.body
        );
        created.push((
            string_member(&answer.body, "id", &case),
            string_member(&answer.body, "value", &case),
        ));
    }
    created
}

/// One page of the account's keys.
async fn list(gateway: &Gateway, query: &str) -> Answer {
    let uri = if query.is_empty() {
        "/apikeys".to_string()
    } else {
        format!("/apikeys?{query}")
    };
    gateway.call("GET", &uri, None).await
}

/// One page of the account's keys, asserting the 200 a page of a resolvable cursor answers.
async fn page(gateway: &Gateway, query: &str, case: &str) -> Answer {
    let answer = list(gateway, query).await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer
}

/// The ids on a page, in page order.
fn reported_ids(answer: &Answer, case: &str) -> Vec<String> {
    page_items(&answer.body, case)
        .iter()
        .map(|item| string_member(item, "id", case))
        .collect()
}

#[tokio::test]
async fn a_walk_of_the_collection_carries_on_after_the_position_its_cursor_names() {
    // The rows span the collection size crossed with the page size, so a walk is driven one
    // element at a time, in windows that divide the collection and in windows that do not, and
    // in one window larger than the whole collection.
    for count in [1usize, 2, 5] {
        let gateway = Gateway::new();
        let created = stand_up(&gateway, count).await;
        let ids: Vec<String> = created.iter().map(|(id, _)| id.clone()).collect();
        for size in [1usize, 2, 3, 500] {
            let case = format!("{count} key(s), {size} at a time");
            let mut walked: Vec<String> = Vec::new();
            let mut cursor: Option<String> = None;
            loop {
                let query = match &cursor {
                    None => format!("limit={size}"),
                    Some(position) => format!("limit={size}&position={position}"),
                };
                let answer = page(&gateway, &query, &case).await;
                walked.extend(reported_ids(&answer, &case));
                assert!(
                    walked.len() <= ids.len(),
                    "case {case}: the walk reported more than the {} key(s) the collection \
                     holds, got {walked:?}",
                    ids.len()
                );
                match answer.body["position"].as_str().map(str::to_owned) {
                    // A page the collection holds nothing after hands back no cursor, which is
                    // what ends the walk.
                    None => {
                        assert_eq!(
                            walked.len(),
                            ids.len(),
                            "case {case}: a walk ends only once every key is reported, got \
                             {walked:?}"
                        );
                        break;
                    }
                    Some(position) => cursor = Some(position),
                }
            }
            assert_eq!(
                walked, ids,
                "case {case}: expected every key exactly once in creation order, got {walked:?}"
            );
        }
    }
}

#[tokio::test]
async fn a_cursor_is_the_id_of_the_last_key_its_page_reported() {
    let gateway = Gateway::new();
    let created = stand_up(&gateway, 4).await;
    let ids: Vec<String> = created.iter().map(|(id, _)| id.clone()).collect();

    // The cursors a one-at-a-time walk hands out: `(how many keys were reported before the page
    // that follows, the cursor)`.
    let mut handed_out: Vec<(usize, String)> = Vec::new();
    let mut reported = 0usize;
    let mut cursor: Option<String> = None;
    loop {
        let case = "the cursors a one-at-a-time walk hands out";
        let query = match &cursor {
            None => "limit=1".to_string(),
            Some(position) => format!("limit=1&position={position}"),
        };
        let answer = page(&gateway, &query, case).await;
        reported += reported_ids(&answer, case).len();
        match answer.body["position"].as_str().map(str::to_owned) {
            None => break,
            Some(position) => {
                handed_out.push((reported, position.clone()));
                cursor = Some(position);
            }
        }
    }
    assert_eq!(
        handed_out.len(),
        ids.len() - 1,
        "case the cursors of the collection: expected a cursor for every position past the \
         first of {}, got {handed_out:?}",
        ids.len()
    );

    for (start, cursor) in &handed_out {
        let case = format!("the cursor of position {start}");
        // The cursor IS the identifier of the key the page ended at — the value every other
        // operation of this collection addresses that key by — and carries nothing else: no
        // envelope around it and no encoding of it.
        assert_eq!(
            Some(cursor.as_str()),
            ids.get(start.saturating_sub(1)).map(String::as_str),
            "case {case}: expected the id of the last key the page reported, got {cursor:?}"
        );
        // It resumes the walk AFTER the position it names, and the page that follows hands
        // back the cursor of the position IT reached — the same value whichever page handed it
        // out, because a cursor is a function of the position and of nothing else.
        let answer = page(&gateway, &format!("position={cursor}&limit=2"), &case).await;
        let end = (start + 2).min(ids.len());
        assert_eq!(
            reported_ids(&answer, &case),
            ids[*start..end].to_vec(),
            "case {case}: expected the collection from after that position, got {:?}",
            answer.body
        );
        let next = handed_out
            .iter()
            .find(|(position, _)| *position == end)
            .map(|(_, cursor)| cursor.clone());
        assert_eq!(
            answer.body["position"].as_str().map(str::to_owned),
            next,
            "case {case}: expected the cursor of position {end} ({next:?}), got {:?}",
            answer.body["position"]
        );
    }

    // And a caller resumes from a key it ALREADY HOLDS, which is what this form of cursor is
    // for: the id of ANY key of the collection — the first, one in the middle and the last —
    // names that key's position, and the walk carries on after it.
    for (index, id) in ids.iter().enumerate() {
        let case = format!("a walk resumed from the id of key {index}");
        let answer = page(&gateway, &format!("position={id}&limit=500"), &case).await;
        assert_eq!(
            reported_ids(&answer, &case),
            ids[index.saturating_add(1)..].to_vec(),
            "case {case}: expected every key after it, got {:?}",
            answer.body
        );
    }
}

#[tokio::test]
async fn a_value_naming_no_key_of_the_collection_names_no_position() {
    let gateway = Gateway::new();
    let created = stand_up(&gateway, 3).await;
    let first = created[0].clone();
    let minted = page(&gateway, "limit=1", "the first cursor")
        .await
        .body["position"]
        .as_str()
        .expect("a collection of three keys carries on after a page of one")
        .to_string();

    // The forms of a value a caller could send that names no key of this collection: a word, a
    // value of an id's SHAPE that no key answers to, a key's secret value — which is not what
    // this collection is walked by — a cursor with its last character dropped, and the base64
    // envelope a client of another emulator might have stored.
    let truncated = minted[..minted.len() - 1].to_string();
    let rows: Vec<(&str, String)> = vec![
        ("a word no cursor takes", "nosuchcursor".to_string()),
        ("an id shape no key answers to", "0000000000".to_string()),
        ("a key's own value", first.1.clone()),
        ("a cursor with its last character dropped", truncated),
        (
            "an encoded envelope around a cursor",
            format!("eyJwb3NpdGlvbiI6e30sImlkIjoie31cIn0={minted}"),
        ),
    ];
    for (case, value) in rows {
        let answer = list(&gateway, &format!("position={value}")).await;
        assert_failure(&answer, 400, "BadRequestException", case);
        assert_eq!(
            answer.body["message"].as_str(),
            Some(INVALID_POSITION),
            "case {case}: expected the refusal {INVALID_POSITION:?}, got {:?}",
            answer.body
        );
    }

    // And the cursor the listing DID hand out still resumes its own walk, so the refusals took
    // nothing away — as does the first key's own id, which is that same value.
    let ids: Vec<String> = created.iter().map(|(id, _)| id.clone()).collect();
    for (case, position) in [
        ("the listing's own cursor", minted.clone()),
        ("the first key's own id", first.0.clone()),
    ] {
        let answer = page(&gateway, &format!("position={position}"), case).await;
        assert_eq!(
            reported_ids(&answer, case),
            ids[1..].to_vec(),
            "case {case}: expected the collection from after the first key, got {:?}",
            answer.body
        );
    }
}
