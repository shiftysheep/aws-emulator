// SPDX-License-Identifier: CC0-1.0

//! WHEN a `CreateInstance` `clientToken` stops naming the instance it created, driven end to
//! end over the real wire path (a restJson1 request through the multi-service router into the
//! mounted service), so every assertion is about what a client observes.
//!
//! THE RULE UNDER TEST: a recorded idempotency token is reclaimed WITH the record it names,
//! not with the call that asks for that record's deletion. `DeleteInstance` only ACCEPTS the
//! deletion, so for the whole settling window the token still names its instance and a replay
//! carrying it is answered with that instance — in `Deleting`, creating nothing — and only
//! once the clock has taken the record out of the store does the same token name nothing, so
//! the next create carrying it mints a NEW instance.
//!
//! That is the observable form of the invariant the store's token cap rests on: an entry of
//! the idempotency table exists exactly while the instance it names does, which is why the
//! table never holds more entries than there are stored instances. Neither half of it was
//! pinned by a test before: the suites around this one cover a replay and the cap, and the
//! deletion suites cover the window, but nothing asserted which call drops the token.

use std::sync::Arc;
use std::time::{Duration, Instant};

use bytes::Bytes;
use serde_json::{json, Value};
use service_com_amazonaws_supplychain_galaxypublicapigateway::state::{
    INSTANCE_STATE_ACTIVE, INSTANCE_STATE_DELETING,
};
use service_com_amazonaws_supplychain_galaxypublicapigateway::EmulatedService;
use smithy_server_runtime::MultiServiceRouter;

/// A SigV4 `Authorization` header whose credential scope names this service (`scn`), which is
/// how the router picks the service that claims the request. Signature verification is
/// switched off for the test router, so the signature itself is never read.
const SCN_CREDENTIAL: &str = "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260101/us-east-1/scn/aws4_request, SignedHeaders=host, Signature=00";

/// The bounds `ClientToken` is modelled with — `smithy_query(query="shape",
/// shape="ClientToken")` reports `length 33..126` and no pattern — so the rows below can span
/// the whole admissible range of the key this table is keyed by.
const CLIENT_TOKEN_MIN_LENGTH: usize = 33;
const CLIENT_TOKEN_MAX_LENGTH: usize = 126;

/// How long a poll loop waits for the condition it is about before giving up, and how long it
/// waits between looks.
///
/// Generous on purpose: each loop below waits for a CONDITION the emulator has reached, so the
/// deadline is only there to end a case that can never satisfy it and never a budget the host
/// has to beat.
const POLL_DEADLINE: Duration = Duration::from_secs(30);
const POLL_INTERVAL: Duration = Duration::from_millis(25);

/// The emulator under test: one engine, one service, driven through the router.
struct Emulator {
    router: MultiServiceRouter,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        // Keep the case independent of how this process was launched: no authenticator, so a
        // request routes on its credential scope alone.
        router.set_request_authentication(false);
        router.register_service(EmulatedService::new(engine));
        Self { router }
    }

    /// Send one request and return its HTTP status and JSON body.
    async fn send(&self, method: &str, path_and_query: &str, body: Option<Value>) -> (u16, Value) {
        let body_bytes = match &body {
            Some(value) => Bytes::from(serde_json::to_vec(value).expect("serialize request body")),
            None => Bytes::new(),
        };
        let request = http::Request::builder()
            .method(method)
            .uri(format!("https://scn.us-east-1.amazonaws.com{path_and_query}"))
            .header("host", "scn.us-east-1.amazonaws.com")
            .header("authorization", SCN_CREDENTIAL)
            .header("content-type", "application/json")
            .body(body_bytes)
            .expect("build the request");

        let response = self.router.dispatch(request).await;
        let status = response.status().as_u16();
        let bytes = response.into_body();
        let parsed = if bytes.is_empty() {
            Value::Null
        } else {
            serde_json::from_slice(&bytes).unwrap_or_else(|error| {
                panic!(
                    "{method} {path_and_query}: body is not JSON ({error}): {}",
                    String::from_utf8_lossy(&bytes)
                )
            })
        };
        (status, parsed)
    }

    /// `CreateInstance` with `request` as its body, asserting the 200 and returning the
    /// `instance` member.
    async fn create(&self, case: &str, request: Value) -> Value {
        let (status, body) = self.send("POST", "/api/instance", Some(request)).await;
        assert_eq!(
            status, 200,
            "case {case:?}: CreateInstance expected 200, got {status} with {body}"
        );
        instance_of(case, &body)
    }

    async fn delete(&self, case: &str, id: &str) -> Value {
        let (status, body) = self
            .send("DELETE", &format!("/api/instance/{id}"), None)
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DeleteInstance expected 200, got {status} with {body}"
        );
        instance_of(case, &body)
    }

    /// The state `GetInstance` reports for `id`, or `None` once it answers 404.
    async fn state(&self, case: &str, id: &str) -> Option<String> {
        let (status, body) = self.send("GET", &format!("/api/instance/{id}"), None).await;
        if status == 404 {
            return None;
        }
        assert_eq!(
            status, 200,
            "case {case:?}: GetInstance expected 200 or 404, got {status} with {body}"
        );
        Some(string_of(case, &instance_of(case, &body), "state"))
    }

    /// Every `instanceId` this store holds, as `ListInstances` reports them.
    async fn listed_ids(&self, case: &str) -> Vec<String> {
        let (status, body) = self.send("GET", "/api/instance?maxResults=20", None).await;
        assert_eq!(
            status, 200,
            "case {case:?}: ListInstances expected 200, got {status} with {body}"
        );
        body["instances"]
            .as_array()
            .unwrap_or_else(|| panic!("case {case:?}: response carries no `instances` list: {body}"))
            .iter()
            .map(|instance| string_of(case, instance, "instanceId"))
            .collect()
    }

    /// Look again until `id` reports `state`, or until [`POLL_DEADLINE`].
    async fn wait_until_state(&self, case: &str, id: &str, state: &str) {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            if self.state(case, id).await.as_deref() == Some(state) {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: {id} never reported {state}"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Look again until the accepted deletion of `id` has SETTLED — until `GetInstance` answers
    /// 404 — or until [`POLL_DEADLINE`].
    async fn wait_until_deleted(&self, case: &str, id: &str) {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            if self.state(case, id).await.is_none() {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the deletion of {id} never settled"
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

/// The `instance` member of a response body.
fn instance_of(case: &str, body: &Value) -> Value {
    body.get("instance")
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: response carries no `instance` member: {body}"))
}

/// A string member of a payload.
fn string_of(case: &str, payload: &Value, member: &str) -> String {
    payload
        .get(member)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("case {case:?}: payload reports no `{member}`: {payload}"))
        .to_string()
}

/// A `ClientToken` of exactly `length` characters built from `seed`, so a row can sit on a
/// modelled bound of the shape rather than near it.
fn client_token(seed: &str, length: usize) -> String {
    let token: String = seed.chars().cycle().take(length).collect();
    assert_eq!(
        token.chars().count(),
        length,
        "the row's token must be {length} characters, got {token:?}"
    );
    assert!(
        (CLIENT_TOKEN_MIN_LENGTH..=CLIENT_TOKEN_MAX_LENGTH).contains(&token.chars().count()),
        "the row's token must satisfy the modelled length, got {token:?}"
    );
    token
}

/// RULE: a recorded `clientToken` names its instance for exactly as long as the store holds
/// that instance — through the whole `Deleting` window the accepted deletion opens, and no
/// longer — so a replay in the window answers with the record being deleted and a replay after
/// the removal mints a new one.
///
/// Rows differ along the token itself (its length, at both modelled bounds and between them,
/// and its characters) and along the STATE the instance was in when the deletion was accepted,
/// because the rule is about which CALL reclaims the entry and not about either of those.
#[tokio::test]
async fn a_client_token_names_its_instance_until_the_clock_removes_the_record() {
    // The states a delete is accepted from. `Initializing` is the state a create leaves an
    // instance in; `Deleting` is reached by waiting for `Active` first, so the two rows cover
    // an instance deleted before and after it finished initializing.
    let rows = [
        (
            "the shortest token the shape admits",
            client_token("a", CLIENT_TOKEN_MIN_LENGTH),
            false,
        ),
        (
            "the longest token the shape admits",
            client_token("0123456789abcdef-", CLIENT_TOKEN_MAX_LENGTH),
            true,
        ),
        (
            "a mixed-case token between the bounds",
            client_token("TokenAlpha-Beta_", 64),
            false,
        ),
        (
            "an all-digit token between the bounds",
            client_token("9", 40),
            true,
        ),
    ];

    for (case, token, wait_for_active) in rows {
        // A store of its own per row, so a count of what the store holds is about this row.
        let emulator = Emulator::new();
        let created = emulator
            .create(
                case,
                json!({ "instanceName": "first-call", "clientToken": token }),
            )
            .await;
        let first_id = string_of(case, &created, "instanceId");
        if wait_for_active {
            emulator
                .wait_until_state(case, &first_id, INSTANCE_STATE_ACTIVE)
                .await;
        }

        let accepted = emulator.delete(case, &first_id).await;
        assert_eq!(
            string_of(case, &accepted, "state"),
            INSTANCE_STATE_DELETING,
            "case {case:?}: the accepted deletion must report Deleting, got {accepted}"
        );

        // IN THE WINDOW: the record is still in the store, so the token still names it. The
        // replay carries a different name, which a replay never applies, so the answer being
        // the stored record is visible in the name as well as the id.
        let replayed = emulator
            .create(
                case,
                json!({ "instanceName": "second-call", "clientToken": token }),
            )
            .await;
        assert_eq!(
            string_of(case, &replayed, "instanceId"),
            first_id,
            "case {case:?}: a replay while the deletion settles must answer with the instance \
             the token created, got {replayed}"
        );
        assert_eq!(
            string_of(case, &replayed, "instanceName"),
            "first-call",
            "case {case:?}: a replay reports the stored record, not the replayed request, got \
             {replayed}"
        );
        assert_eq!(
            string_of(case, &replayed, "state"),
            INSTANCE_STATE_DELETING,
            "case {case:?}: the replay must report the record as it stands, in Deleting, got \
             {replayed}"
        );
        let listed = emulator.listed_ids(case).await;
        assert_eq!(
            listed,
            vec![first_id.clone()],
            "case {case:?}: a replay in the deletion window must create no second instance, \
             got {listed:?}"
        );

        // AFTER THE REMOVAL: the clock takes the record out and the token with it, so the same
        // request is no longer a replay of anything.
        emulator.wait_until_deleted(case, &first_id).await;
        let after = emulator
            .create(
                case,
                json!({ "instanceName": "third-call", "clientToken": token }),
            )
            .await;
        let second_id = string_of(case, &after, "instanceId");
        assert_ne!(
            second_id, first_id,
            "case {case:?}: once the removal has settled the token names nothing, so the create \
             must mint a new instance, got {after}"
        );
        assert_eq!(
            string_of(case, &after, "instanceName"),
            "third-call",
            "case {case:?}: the new instance carries the request's own members, got {after}"
        );
        let listed = emulator.listed_ids(case).await;
        assert_eq!(
            listed,
            vec![second_id.clone()],
            "case {case:?}: the removed instance must be gone and only the new one held, got \
             {listed:?}"
        );

        // And the token now names the NEW record, for as long as the store holds it: the entry
        // was rebuilt by this create rather than left dangling at the removed id.
        let replayed_again = emulator
            .create(
                case,
                json!({ "instanceName": "fourth-call", "clientToken": token }),
            )
            .await;
        assert_eq!(
            string_of(case, &replayed_again, "instanceId"),
            second_id,
            "case {case:?}: the token must now name the instance this create minted, got \
             {replayed_again}"
        );
    }
}
