// SPDX-License-Identifier: CC0-1.0

//! ONE judgement answers the `@idempotencyToken` of EVERY allocating Interconnect
//! operation.
//!
//! The rule under test: **a `clientToken` that already allocated a resource is judged by
//! one rule for the whole service — what the token names is resolved in the Region the
//! request addressed, a repeat of the request it was first used with is answered with the
//! resource it allocated and allocates nothing further, a repeat that is a DIFFERENT
//! request is refused with HTTP 400 `InterconnectValidationException` naming the token and
//! the resource it allocated and allocates nothing at all, and a token that names nothing
//! — none sent, or one this endpoint has never carried — is a call that allocates. So
//! which allocating operation was called changes neither the branch taken nor the class
//! the refusal travels in.**
//!
//! That is what the shared judgement in this crate's `state` module buys: the two
//! allocating operations (`CreateConnection`, `StartPartnerAvailabilitySearch`) each
//! supply only their own resolution, the members they compare a repeat on, the sentence
//! their own message builder words a mismatch with, and the variant of their own modelled
//! error channel that refusal travels in — so neither of them can take the branch over a
//! resolved token the other way, nor classify the refusal differently from its neighbour.
//!
//! The rows differ along what the rule generalises over: the operation (both of them), the
//! resource the token allocates (a connection and a partner availability search), the
//! branch the judgement takes (nothing resolved, replay, refuse), the member the repeat
//! changes (a present member changed and an optional member removed, per resource), and
//! the Region the repeat addresses. The two suites that pin each operation's own replay
//! data — `create_connection_client_token_replay.rs` and `partner_availability_search.rs`
//! — stay as they are; what this suite adds is that one judgement, rather than two,
//! answers both.

use std::collections::BTreeSet;

use serde_json::{json, Map, Value};

use service_com_amazonaws_interconnect_interconnect::state::client_token_reused_message;
use service_com_amazonaws_interconnect_interconnect::state::partner_availability::search_token_reused_message;

use crate::emulator::{
    code, create_request, message, placements_in, text, Emulator, DEFAULT_SIGNING_REGION,
};

/// The error this service models for a fault in the request's own input, which is the one
/// class a token reused for another request is refused in.
const VALIDATION_CODE: &str = "InterconnectValidationException";

/// The status this service answers a fault in the REQUEST with.
const CLIENT_FAULT_STATUS: u16 = 400;

/// A second Region, so a row can offer one endpoint's token to another: a token is scoped
/// to the regional endpoint that first carried it.
const OTHER_REGION: &str = "us-west-2";

/// One `Address` a search row sends.
fn address(street: &str, locality: &str, postal_code: &str, country: &str) -> Value {
    json!({
        "street": street,
        "locality": locality,
        "region": "VA",
        "postalCode": postal_code,
        "country": country,
    })
}

/// An allocating operation of this service: one whose `clientToken` names the resource it
/// allocated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Allocating {
    /// `CreateConnection`, whose token names the connection that create produced.
    Connection,
    /// `StartPartnerAvailabilitySearch`, whose token names the search that start began.
    Search,
}

/// Both allocating operations, so a table spans the whole rule rather than one handler.
const ALLOCATING: [Allocating; 2] = [Allocating::Connection, Allocating::Search];

impl Allocating {
    /// The operation a row calls.
    fn operation(self) -> &'static str {
        match self {
            Allocating::Connection => "CreateConnection",
            Allocating::Search => "StartPartnerAvailabilitySearch",
        }
    }

    /// The identifier of the resource a successful call allocated, read out of the
    /// response the way that operation reports it.
    fn allocated(self, body: &Value) -> String {
        match self {
            Allocating::Connection => text(&body["connection"], "id"),
            Allocating::Search => text(body, "id"),
        }
    }

    /// This operation's own sentence for a token already used for another request.
    fn reused_message(self, token: &str, allocated: &str) -> String {
        match self {
            Allocating::Connection => client_token_reused_message(token, allocated),
            Allocating::Search => search_token_reused_message(token, allocated),
        }
    }

    /// One request this operation allocates on, addressed to `region` and carrying
    /// `token` when the row sends one. Handed back rather than posted, so a row can send
    /// the SAME body twice — which is what judging a repeat takes.
    async fn request(self, emulator: &Emulator, region: &str, token: Option<&str>) -> Value {
        match self {
            Allocating::Connection => {
                // The placement is read off the live catalog of the endpoint the row
                // addresses, because an Environment belongs to the Region that offers it.
                let placements = placements_in(emulator, region).await;
                let placement = placements.first().cloned().unwrap_or_else(|| {
                    panic!("setup {region:?}: expected the catalog to offer a placement a connection can be created on")
                });
                create_request(
                    emulator,
                    region,
                    &placement,
                    0,
                    Some(&json!({ "env": "test" })),
                    token,
                )
                .await
            }
            Allocating::Search => {
                let mut request = Map::new();
                request.insert(
                    "address".to_string(),
                    address("2121 Cooperative Way", "Ashburn", "20147", "US"),
                );
                request.insert("bandwidth".to_string(), json!("1Gbps"));
                if let Some(token) = token {
                    request.insert("clientToken".to_string(), json!(token));
                }
                Value::Object(request)
            }
        }
    }

    /// Repeats of `base` that are a DIFFERENT request, each labelled by what it changes:
    /// one present member changed, one optional member removed, and one more member of
    /// the request the token names — so the refusing branch is driven on more than one
    /// member per resource.
    fn differing_repeats(self, base: &Value) -> Vec<(&'static str, Value)> {
        let changed = |member: &str, value: Value| {
            let mut repeat = base.clone();
            repeat[member] = value;
            repeat
        };
        let removed = |member: &str| {
            let mut repeat = base.clone();
            repeat
                .as_object_mut()
                .expect("the request is a JSON object")
                .remove(member);
            repeat
        };
        match self {
            Allocating::Connection => vec![
                (
                    "a different description",
                    changed(
                        "description",
                        json!("a description the first call did not send"),
                    ),
                ),
                ("no description at all", removed("description")),
                (
                    "different tags",
                    changed("tags", json!({ "env": "a-value-the-first-call-did-not-send" })),
                ),
            ],
            Allocating::Search => vec![
                ("a different bandwidth", changed("bandwidth", json!("10Gbps"))),
                ("no bandwidth at all", removed("bandwidth")),
                (
                    "a different address",
                    changed(
                        "address",
                        address("10 Downing St", "London", "SW1A 2AA", "GB"),
                    ),
                ),
            ],
        }
    }

    /// Every resource of this kind the endpoint of `region` holds, walked page by page —
    /// so a row can show that a refused repeat allocated nothing and that a replay
    /// allocated nothing further.
    async fn allocated_ids(self, emulator: &Emulator, region: &str) -> BTreeSet<String> {
        let (listing, items_member) = match self {
            Allocating::Connection => ("ListConnections", "connections"),
            Allocating::Search => ("ListPartnerAvailabilitySearches", "items"),
        };
        let mut all = BTreeSet::new();
        let mut cursor: Option<String> = None;
        loop {
            let mut request = Map::new();
            request.insert("maxResults".to_string(), json!(100));
            if let Some(cursor) = &cursor {
                request.insert("nextToken".to_string(), json!(cursor));
            }
            let listed = emulator
                .ic_ok_in(region, listing, Value::Object(request))
                .await;
            for item in listed[items_member].as_array().cloned().unwrap_or_default() {
                all.insert(text(&item, "id"));
            }
            cursor = listed["nextToken"].as_str().map(str::to_string);
            if cursor.is_none() {
                return all;
            }
        }
    }
}

/// RULE, the branch that resolves nothing: a `clientToken` that names nothing — none sent
/// at all, or one this endpoint has never carried — is a call that ALLOCATES, so each such
/// call produces a resource of its own, whichever allocating operation it was made on.
#[tokio::test]
async fn a_token_that_names_nothing_is_a_call_that_allocates() {
    let emulator = Emulator::new();

    for allocating in ALLOCATING {
        let before = allocating
            .allocated_ids(&emulator, DEFAULT_SIGNING_REGION)
            .await;

        // No `clientToken` member at all: nothing resolves, twice over.
        let untokened = allocating
            .request(&emulator, DEFAULT_SIGNING_REGION, None)
            .await;
        let mut minted: Vec<String> = Vec::new();
        for attempt in 0..2 {
            let case = format!("{} / no clientToken / attempt {attempt}", allocating.operation());
            let body = emulator
                .ic_ok_in(
                    DEFAULT_SIGNING_REGION,
                    allocating.operation(),
                    untokened.clone(),
                )
                .await;
            let id = allocating.allocated(&body);
            assert!(
                !id.is_empty(),
                "case {case:?}: expected the call to allocate a resource, got {body:?}"
            );
            minted.push(id);
        }
        assert_ne!(
            minted[0], minted[1],
            "case {:?}: expected two untokened calls to allocate two resources, got {minted:?}",
            allocating.operation()
        );

        // A token this endpoint has never carried names nothing either.
        let token = format!("unseen-token-{}", allocating.operation());
        let body = emulator
            .ic_ok_in(
                DEFAULT_SIGNING_REGION,
                allocating.operation(),
                allocating
                    .request(&emulator, DEFAULT_SIGNING_REGION, Some(&token))
                    .await,
            )
            .await;
        let fresh = allocating.allocated(&body);
        assert!(
            !minted.contains(&fresh) && !fresh.is_empty(),
            "case {:?}: expected a token this endpoint never carried to allocate a resource of its own, got {fresh:?} beside {minted:?}",
            allocating.operation()
        );

        let after = allocating
            .allocated_ids(&emulator, DEFAULT_SIGNING_REGION)
            .await;
        let allocated: BTreeSet<String> = after.difference(&before).cloned().collect();
        let expected: BTreeSet<String> = minted.iter().cloned().chain([fresh]).collect();
        assert_eq!(
            allocated, expected,
            "case {:?}: expected the endpoint to hold exactly the three resources those calls allocated, got {allocated:?}",
            allocating.operation()
        );
    }
}

/// RULE, the replaying branch: a repeat of the request a `clientToken` was first used with
/// is answered with the resource that token allocated, byte for byte, and allocates nothing
/// further — while the same token sent to ANOTHER Region's endpoint names nothing there, so
/// it allocates a resource of its own.
#[tokio::test]
async fn a_repeat_of_the_same_request_replays_what_the_token_allocated() {
    let emulator = Emulator::new();

    for allocating in ALLOCATING {
        let token = format!("replay-token-{}", allocating.operation());
        let base = allocating
            .request(&emulator, DEFAULT_SIGNING_REGION, Some(&token))
            .await;
        let first = emulator
            .ic_ok_in(DEFAULT_SIGNING_REGION, allocating.operation(), base.clone())
            .await;
        let id = allocating.allocated(&first);
        let case = format!("{} / {token}", allocating.operation());
        assert!(
            !id.is_empty(),
            "case {case:?}: expected the first call to allocate a resource, got {first:?}"
        );

        let before = allocating
            .allocated_ids(&emulator, DEFAULT_SIGNING_REGION)
            .await;
        let replay = emulator
            .ic_ok_in(DEFAULT_SIGNING_REGION, allocating.operation(), base.clone())
            .await;
        assert_eq!(
            replay, first,
            "case {case:?}: expected the repeat to be answered with the first response, got {replay:?}"
        );
        let after = allocating
            .allocated_ids(&emulator, DEFAULT_SIGNING_REGION)
            .await;
        assert_eq!(
            after, before,
            "case {case:?}: expected the replay to allocate nothing further, got {after:?} for {before:?} before"
        );

        // The resolution is scoped to the endpoint the token was first carried by.
        let elsewhere = emulator
            .ic_ok_in(
                OTHER_REGION,
                allocating.operation(),
                allocating
                    .request(&emulator, OTHER_REGION, Some(&token))
                    .await,
            )
            .await;
        let elsewhere_id = allocating.allocated(&elsewhere);
        assert_ne!(
            elsewhere_id, id,
            "case {case:?} on {OTHER_REGION}: expected the same token on another endpoint to allocate a resource of its own, got {elsewhere:?}"
        );
    }
}

/// RULE, the refusing branch: a repeat carrying a `clientToken` that allocated a resource
/// for a DIFFERENT request is refused — HTTP 400 `InterconnectValidationException`, worded
/// by the operation's own sentence naming the token and the resource it allocated — and
/// allocates nothing; both allocating operations answer that one fault with one status and
/// one error code.
#[tokio::test]
async fn a_repeat_under_one_token_with_another_request_is_refused_in_one_class() {
    let emulator = Emulator::new();
    let mut verdicts: Vec<(&'static str, u16, String)> = Vec::new();

    for allocating in ALLOCATING {
        let token = format!("mismatch-token-{}", allocating.operation());
        let base = allocating
            .request(&emulator, DEFAULT_SIGNING_REGION, Some(&token))
            .await;
        let first = emulator
            .ic_ok_in(DEFAULT_SIGNING_REGION, allocating.operation(), base.clone())
            .await;
        let id = allocating.allocated(&first);
        let before = allocating
            .allocated_ids(&emulator, DEFAULT_SIGNING_REGION)
            .await;

        for (label, repeat) in allocating.differing_repeats(&base) {
            let case = format!("{} / {token} / {label}", allocating.operation());
            let (status, body) = emulator
                .ic_in(DEFAULT_SIGNING_REGION, allocating.operation(), repeat)
                .await;
            assert_eq!(
                status, CLIENT_FAULT_STATUS,
                "case {case:?}: expected HTTP {CLIENT_FAULT_STATUS} for a token already used for another request, got {status} with {body:?}"
            );
            assert!(
                code(&body).contains(VALIDATION_CODE),
                "case {case:?}: expected {VALIDATION_CODE}, got {:?}",
                code(&body)
            );
            assert_eq!(
                message(&body),
                allocating.reused_message(&token, &id),
                "case {case:?}: expected this operation's one wording for a token already used, got {:?}",
                message(&body)
            );
            verdicts.push((allocating.operation(), status, code(&body)));
        }

        let after = allocating
            .allocated_ids(&emulator, DEFAULT_SIGNING_REGION)
            .await;
        assert_eq!(
            after, before,
            "case {:?}: expected every refused repeat to have allocated nothing, got {after:?} for {before:?} before",
            allocating.operation()
        );
    }

    // One fault, one verdict: the status and the error code are the same whichever
    // allocating operation the repeat was made on.
    let (first_operation, first_status, first_code) = verdicts
        .first()
        .cloned()
        .expect("the table drives at least one differing repeat");
    for (operation, status, wire_code) in &verdicts[1..] {
        assert_eq!(
            (*status, wire_code.as_str()),
            (first_status, first_code.as_str()),
            "case {operation:?} against {first_operation:?}: expected one status and one error code for one fault, got ({status}, {wire_code:?})"
        );
    }
    assert!(
        verdicts.len() >= 6,
        "case \"the differing-repeat table\": expected every differing form to be driven through both allocating operations, got {} rows",
        verdicts.len()
    );
}
