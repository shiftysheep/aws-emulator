// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for WHICH requests supply an API key's `value` and which leave it to the
//! service to mint.
//!
//! The RULE under test, asserted over a SET of requests rather than one recorded call:
//!
//! > `CreateApiKey$value` is an optional member whose value the service MINTS when the request
//! > carries none, and a member carrying the EMPTY STRING states no value — there is no API key
//! > value of no characters — so such a request is served exactly as one that leaves the member
//! > out: `201` with a minted `value`, the requested `name` and `enabled`, `stageKeys` `[]` and
//! > both date members. The published length range bounds what a request SUPPLIED, never a value
//! > it left to the service.
//!
//! Why it matters beyond the recorded call: an SDK, an IaC renderer or a template that
//! serialises an unset optional string as `""` must be able to create an API key at all.
//!
//! The rows differ along what the request supplies in the member: nothing at all, the empty
//! string, a value at each end of the published length range, and one character short of its
//! lower bound — the one row the bound refuses, which is what shows the bound is applied to a
//! SUPPLIED value.
//!
//! Every case drives the real wire path — a `restJson1` HTTP request through the multi-service
//! router into the mounted service — so what is asserted is what a client sees. [`Gateway`] and
//! friends are this crate's one wire-test harness, reused from the sibling `api_key_lifecycle`
//! suite.

use serde_json::{json, Value};

use crate::rest_api_lifecycle::{assert_failure, Answer, Gateway};

/// AWS's published length range for a caller-supplied API key value, as the sibling
/// `api_key_value_padding_space` suite documents it.
const MIN_VALUE_CHARS: usize = 20;

/// The upper end of that range; see [`MIN_VALUE_CHARS`].
const MAX_VALUE_CHARS: usize = 128;

/// The refusal a supplied value shorter than that minimum carries. Written out here rather than
/// imported from the handler's own constant on purpose, as the sibling value suites do.
const TOO_SHORT: &str = "API Key value should be at least 20 characters";

/// What a row supplies in the `value` member.
enum Supplied {
    /// The request carries no `value` member at all.
    Nothing,
    /// The request carries the member with this text.
    Text(String),
}

/// One row: the case, what it supplies, and the value the answer must carry — `None` where the
/// service mints one, which is a value no row can spell.
struct Row {
    case: &'static str,
    supplied: Supplied,
    expected: Option<String>,
}

/// `CreateApiKey` with `name`, `enabled` and whatever the row supplies in `value`.
async fn create(gateway: &Gateway, name: &str, supplied: &Supplied) -> Answer {
    let mut request = json!({ "name": name, "enabled": true });
    if let Supplied::Text(value) = supplied {
        request["value"] = json!(value);
    }
    gateway.call("POST", "/apikeys", Some(request)).await
}

/// The key `id` as `GetApiKey` reports it, with its secret value included.
async fn read_back(gateway: &Gateway, id: &str, case: &str) -> Value {
    let answer = gateway
        .call("GET", &format!("/apikeys/{id}?includeValue=true"), None)
        .await;
    assert_eq!(
        answer.status, 200,
        "case {case}: expected GetApiKey to answer 200, got {} with {:?}",
        answer.status, answer.body
    );
    answer.body
}

#[tokio::test]
async fn a_value_the_request_does_not_supply_is_minted_for_the_key() {
    let gateway = Gateway::new();
    let at_the_lower_bound = "l".repeat(MIN_VALUE_CHARS);
    let at_the_upper_bound = "u".repeat(MAX_VALUE_CHARS);
    let rows = [
        Row {
            case: "no value member at all",
            supplied: Supplied::Nothing,
            expected: None,
        },
        Row {
            case: "the empty value",
            supplied: Supplied::Text(String::new()),
            expected: None,
        },
        Row {
            case: "a value at the lower length bound",
            supplied: Supplied::Text(at_the_lower_bound.clone()),
            expected: Some(at_the_lower_bound),
        },
        Row {
            case: "a value at the upper length bound",
            supplied: Supplied::Text(at_the_upper_bound.clone()),
            expected: Some(at_the_upper_bound),
        },
    ];
    let mut minted: Vec<String> = Vec::new();
    for (index, row) in rows.iter().enumerate() {
        let case = row.case;
        let name = format!("supplied-value-{index}");
        let answer = create(&gateway, &name, &row.supplied).await;
        assert_eq!(
            answer.status, 201,
            "case {case}: expected 201, got {} with {:?}",
            answer.status, answer.body
        );
        let value = answer.body["value"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected a value in the answer, got {:?}", answer.body))
            .to_string();
        match &row.expected {
            // A supplied value is the key's value, verbatim.
            Some(expected) => assert_eq!(
                &value, expected,
                "case {case}: expected the supplied value back, got {value:?}"
            ),
            // A value the request did not supply is minted: it is a key value a client can
            // present, so it is at least as long as the published minimum and is nobody else's.
            None => {
                assert!(
                    value.chars().count() >= MIN_VALUE_CHARS,
                    "case {case}: expected a minted value of at least {MIN_VALUE_CHARS} \
                     characters, got {value:?}"
                );
                assert!(
                    !minted.contains(&value),
                    "case {case}: expected a minted value of this key's own, got {value:?} \
                     twice in {minted:?}"
                );
                minted.push(value.clone());
            }
        }
        // The rest of the created record is what the request asked for, whichever way the value
        // came about.
        let id = answer.body["id"]
            .as_str()
            .unwrap_or_else(|| panic!("case {case}: expected an id, got {:?}", answer.body))
            .to_string();
        assert_eq!(
            answer.body["name"].as_str(),
            Some(name.as_str()),
            "case {case}: expected the requested name, got {:?}",
            answer.body["name"]
        );
        assert_eq!(
            answer.body["enabled"].as_bool(),
            Some(true),
            "case {case}: expected enabled as requested, got {:?}",
            answer.body["enabled"]
        );
        assert_eq!(
            answer.body["stageKeys"].as_array().map(Vec::len),
            Some(0),
            "case {case}: expected no stage associations, got {:?}",
            answer.body["stageKeys"]
        );
        for member in ["createdDate", "lastUpdatedDate"] {
            assert!(
                answer.body[member].is_number(),
                "case {case}: expected {member} on the created key, got {:?}",
                answer.body[member]
            );
        }
        // And the key is really there: its own read reports the same value.
        let stored = read_back(&gateway, &id, case).await;
        assert_eq!(
            stored["value"].as_str(),
            Some(value.as_str()),
            "case {case}: expected the stored value on the key's own read, got {:?}",
            stored["value"]
        );
    }

    // Two keys whose requests supplied no value carry values of their own, so nothing about the
    // minting is a function of the request.
    assert_eq!(
        minted.len(),
        2,
        "case the minted values: expected one per request that supplied none, got {minted:?}"
    );
}

#[tokio::test]
async fn a_value_the_request_does_supply_is_held_to_the_published_minimum() {
    let gateway = Gateway::new();
    // One character short of the published lower bound: the bound is applied to what the
    // request SUPPLIED, so this is refused where the empty member — which supplies nothing —
    // is served a minted value.
    let short = "s".repeat(MIN_VALUE_CHARS - 1);
    let answer = create(&gateway, "too-short", &Supplied::Text(short.clone())).await;
    let case = "a supplied value one character short of the minimum";
    assert_failure(&answer, 400, "BadRequestException", case);
    assert_eq!(
        answer.body["message"].as_str(),
        Some(TOO_SHORT),
        "case {case}: expected the published minimum's sentence, got {:?}",
        answer.body
    );

    // The refused request wrote no key, and the empty member still mints one beside it.
    let answer = create(&gateway, "empty-after-refusal", &Supplied::Text(String::new())).await;
    assert_eq!(
        answer.status, 201,
        "case the empty value after a refusal: expected 201, got {} with {:?}",
        answer.status, answer.body
    );
    let listed = gateway
        .call("GET", "/apikeys?includeValues=true&limit=500", None)
        .await;
    assert_eq!(
        listed.status, 200,
        "case the account's keys: expected 200, got {} with {:?}",
        listed.status, listed.body
    );
    let values: Vec<String> = crate::rest_api_lifecycle::page_items(&listed.body, "the account's keys")
        .iter()
        .map(|item| item["value"].as_str().unwrap_or_default().to_string())
        .collect();
    assert!(
        !values.iter().any(|value| value == &short || value.is_empty()),
        "case the account's keys: expected neither the refused value nor an empty one, got \
         {values:?}"
    );
}
