// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the ORDER `SearchProfiles` reports several matches in.
//!
//! The rule under test: a read that answers with more than one matching profile orders its
//! `Items` deterministically by the profiles' own `ProfileId`, ascending — never in the
//! order the store happens to iterate its map in and never in the order the profiles were
//! written. So the same search answered twice reports the same sequence, a paged walk
//! reports that one sequence split across its pages, and removing one match leaves the
//! others in their places. The model states no ordering for `SearchProfiles$Items`
//! (`smithy_query(query="operation", operation="SearchProfiles")`), so what is pinned here
//! is the invariant a client relying on `$.Items[0]` depends on: one stable order, the same
//! for every caller and every page size.
//!
//! Asserted over a SET of inputs — how many profiles match, whether the match comes from a
//! profile attribute or from a key a caller associated, and the page size the walk uses —
//! rather than for one recorded request. Every case goes through the real router, so what
//! is asserted is the wire behaviour a client sees; the HTTP plumbing is this crate's one
//! test harness, `tests/all/domain_profile_lifecycle.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{item_ids, Emulator};

/// Every match of one search, walked through the cursor at `page_size` and reported in the
/// order the pages carried them.
async fn walk(
    emulator: &Emulator,
    domain: &str,
    key: &Value,
    page_size: Option<usize>,
) -> Vec<String> {
    let mut seen: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    let mut pages = 0usize;
    loop {
        let mut query = match page_size {
            Some(size) => format!("?max-results={size}"),
            None => String::new(),
        };
        if let Some(cursor) = &token {
            query.push(if query.is_empty() { '?' } else { '&' });
            query.push_str(&format!("next-token={cursor}"));
        }
        let (status, body) = emulator.search(domain, key.clone(), &query).await;
        assert_eq!(
            status, 200,
            "walking {domain:?} at page size {page_size:?}: expected 200, got {status} {body:?}"
        );
        seen.extend(item_ids(&body));
        token = body
            .get("NextToken")
            .and_then(Value::as_str)
            .map(str::to_string);
        pages += 1;
        assert!(
            pages <= seen.len() + 2,
            "walking {domain:?} at page size {page_size:?}: the cursor must terminate, got \
             {seen:?}"
        );
        if token.is_none() {
            break;
        }
    }
    seen
}

/// RULE: several matches come back in one deterministic order — ascending `ProfileId` —
/// whatever the match count, the page size, or how often the search is repeated.
#[tokio::test]
async fn several_matches_are_reported_in_one_deterministic_order() {
    let emulator = Emulator::new();

    // The rows differ in HOW MANY profiles share the searched value: one match (the
    // degenerate case), the duplicate pair a de-duplication flow searches for, and larger
    // sets that a single page cannot hold at every page size below.
    for match_count in [1usize, 2, 3, 5] {
        let domain = format!("orderdom{match_count}");
        let case = format!("{match_count} matching profile(s)");
        emulator.create_domain(&domain, 90).await;

        let shared = "ACCT-SHARED";
        let mut created: Vec<String> = Vec::new();
        for index in 0..match_count {
            created.push(
                emulator
                    .create_profile(
                        &domain,
                        json!({
                            "AccountNumber": shared,
                            "FirstName": format!("Dup{index}"),
                        }),
                    )
                    .await,
            );
        }
        // One profile that matches nothing searched here, so a hit is a real index lookup
        // rather than "every profile in the domain".
        emulator
            .create_profile(&domain, json!({ "AccountNumber": "ACCT-OTHER" }))
            .await;

        let mut expected = created.clone();
        expected.sort();

        let key = json!({ "KeyName": "_account", "Values": [shared] });

        // Repeated searches report the same sequence: the order is a property of the
        // service's answer, not of when it was asked.
        for attempt in 0..3 {
            let (status, body) = emulator.search(&domain, key.clone(), "").await;
            assert_eq!(
                status, 200,
                "case {case:?} (attempt {attempt}): expected 200, got {status} {body:?}"
            );
            assert_eq!(
                item_ids(&body),
                expected,
                "case {case:?} (attempt {attempt}): expected the matches in ascending \
                 ProfileId order, got {:?}",
                item_ids(&body)
            );
        }

        // The same one sequence, split across pages: `MaxResults` is modelled range 1..100,
        // so the walk uses its minimum, a size inside the match count, its maximum, and the
        // request that names none at all.
        for page_size in [None, Some(1), Some(2), Some(100)] {
            let walked = walk(&emulator, &domain, &key, page_size).await;
            assert_eq!(
                walked, expected,
                "case {case:?} at page size {page_size:?}: expected the cursor to walk the \
                 same order, got {walked:?}"
            );
        }
    }
}

/// RULE, the order survives the rest of the domain changing: a match found through a key a
/// caller ASSOCIATED is ordered by the same rule as one found through a profile's own
/// attributes, and deleting one match leaves the others in their relative places rather
/// than re-shuffling the answer.
#[tokio::test]
async fn the_order_of_the_remaining_matches_does_not_depend_on_the_other_profiles() {
    let emulator = Emulator::new();
    emulator.create_domain("stabledom", 90).await;

    let mut created: Vec<String> = Vec::new();
    for index in 0..4 {
        let profile_id = emulator
            .create_profile(
                "stabledom",
                json!({ "AccountNumber": format!("ACCT-{index}") }),
            )
            .await;
        // The shared value is a key a caller associated, not an attribute of the profile:
        // the same ordering rule holds for either way a profile is indexed.
        let (status, body) = emulator
            .post(
                "/domains/stabledom/profiles/keys",
                json!({
                    "ProfileId": profile_id,
                    "KeyName": "LoyaltyId",
                    "Values": ["L-SHARED"],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case \"associating the shared key\": expected 200, got {status} {body:?}"
        );
        created.push(profile_id);
    }

    let key = json!({ "KeyName": "LoyaltyId", "Values": ["L-SHARED"] });
    let mut expected = created.clone();
    expected.sort();

    let (status, body) = emulator.search("stabledom", key.clone(), "").await;
    assert_eq!(status, 200, "the associated key: got {status} {body:?}");
    assert_eq!(
        item_ids(&body),
        expected,
        "case \"an associated key\": expected ascending ProfileId order, got {:?}",
        item_ids(&body)
    );

    // Drop one match: the rest keep the places they had relative to one another.
    let removed = expected.remove(1);
    let (status, body) = emulator.delete_profile("stabledom", &removed).await;
    assert_eq!(
        status, 200,
        "case \"deleting one match\": expected 200, got {status} {body:?}"
    );

    for page_size in [None, Some(1), Some(100)] {
        let walked = walk(&emulator, "stabledom", &key, page_size).await;
        assert_eq!(
            walked, expected,
            "case \"after one match was deleted\" at page size {page_size:?}: expected the \
             remaining matches in their places, got {walked:?}"
        );
    }
}
