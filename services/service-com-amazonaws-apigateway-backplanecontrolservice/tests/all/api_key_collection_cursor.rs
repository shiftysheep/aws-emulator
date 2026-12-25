// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the `position` CURSOR the account's API KEYS are walked by.
//!
//! The RULE under test, asserted over a SET of walks rather than one recorded call:
//!
//! > The `position` `GetApiKeys` hands back is "the current pagination position in the paged
//! > result set" as an OPAQUE token: it names the position the page REACHED, this listing reads
//! > it back to resume the walk after that position, and it carries no API key's identity in
//! > readable form. A page the collection holds nothing after hands back no cursor, which is
//! > what ends a walk, and a value this listing did not mint names no position at all, so it is
//! > refused rather than read as some insertion point in the sequence.
//!
//! That is what this collection does NOT share with the collections walked by an element's own
//! address — a record's id (`crate::listing_page_cursor_form`) or the location a documentation
//! part documents (`crate::documentation_part_cursor_point`): a client of this listing holds the
//! token, hands it back and reads nothing out of it.
//!
//! The rows span what the rule generalises over: the size of the collection crossed with the
//! page size the walk is cut at (one at a time, in windows that divide the collection and in
//! windows that do not, and one page larger than the collection), and the forms of a value a
//! caller could send as a cursor that this listing did not mint.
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
async fn a_cursor_carries_no_api_keys_identity_and_is_the_same_value_on_every_read() {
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
        // Nothing of a key's identity is readable in the token: it is neither a key's id nor
        // its value, and no key's id is a part of it.
        for (id, value) in &created {
            assert_ne!(
                cursor, id,
                "case {case}: expected a cursor that is no key's id, got {cursor:?}"
            );
            assert_ne!(
                cursor, value,
                "case {case}: expected a cursor that is no key's value, got {cursor:?}"
            );
            assert!(
                !cursor.contains(id.as_str()),
                "case {case}: expected a cursor carrying no key id, got {id:?} in {cursor:?}"
            );
        }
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
}

#[tokio::test]
async fn a_value_this_listing_did_not_mint_names_no_position() {
    let gateway = Gateway::new();
    let created = stand_up(&gateway, 3).await;
    let first = created[0].clone();
    let minted = page(&gateway, "limit=1", "the first cursor")
        .await
        .body["position"]
        .as_str()
        .expect("a collection of three keys carries on after a page of one")
        .to_string();

    // The forms of a value a caller could send: a word, a key's own id — which is NOT what this
    // collection is walked by — a key's value, a cursor with its last character dropped, and a
    // cursor whose encoding decodes to nothing of this listing's.
    let truncated = minted[..minted.len() - 1].to_string();
    let rows: Vec<(&str, String)> = vec![
        ("a word no cursor takes", "nosuchcursor".to_string()),
        ("a key's own id", first.0.clone()),
        ("a key's own value", first.1.clone()),
        ("a cursor with its last character dropped", truncated),
        ("the encoding of something else", "bm90LWEtY3Vyc29y".to_string()),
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

    // And the cursor the listing DID mint still resumes its own walk, so the refusals took
    // nothing away.
    let case = "the listing's own cursor";
    let answer = page(&gateway, &format!("position={minted}"), case).await;
    let ids: Vec<String> = created.iter().map(|(id, _)| id.clone()).collect();
    assert_eq!(
        reported_ids(&answer, case),
        ids[1..].to_vec(),
        "case {case}: expected the collection from after the first key, got {:?}",
        answer.body
    );
}
