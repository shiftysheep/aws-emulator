// SPDX-License-Identifier: CC0-1.0

//! What a read of one network answers for ONE `networkId` as that id's resolution changes
//! under it, driven over HTTP against one running emulator.
//!
//! The rule under test: a read of one network resolves the `networkId` path label against
//! the caller's own account before it reports anything, and the CLASS of its answer follows
//! that RESOLUTION — never the label's digits. The same eight-digit label therefore gets
//! three different answers over the lifetime of one store:
//!
//! * before this store can place it as a network of this account — the AUTHENTICATION
//!   class, the modelled `UnauthorizedError` (`@httpError(401)`, from
//!   `smithy_query(query="operation",operation="GetNetwork")`) with this API's fixed denial
//!   sentence: the resolution that failed is the one against the caller's own account, and
//!   the refusal discloses nothing about whether such a network exists;
//! * while this store holds a network under it — the network is reported, HTTP 200;
//! * once this account has deleted that network — the PERMISSION class, the modelled
//!   `ForbiddenError` (`@httpError(403)`) with the service's "gone" sentence: the label
//!   still places as a network of this account, and the resource behind it is gone.
//!
//! What this suite adds beside the tables in `get_network_refusal_class.rs`,
//! `get_network_refusal_class_by_resolution.rs` and `get_network_unplaceable_id_denial.rs`,
//! which ask about a DIFFERENT label per resolution, is that one and the same label walks
//! all three: so no answer can be a function of the digits asked about, and the two
//! refusal classes cannot collapse into one — the three answers to the one label are three
//! distinct (status, shape, sentence) triples.
//!
//! The rows differ in how many networks this store minted before the one under test, so the
//! label under test is the first, the second and the fourth id the store mints, and the
//! networks minted beside it are the control: they are still reported, unchanged, after
//! every refused read.
//!
//! Every case goes through the real multi-service router — route resolution, restJson1
//! deserialization, modelled-constraint validation, the handler and response serialization
//! — so what it asserts is the wire behaviour a client sees.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_wickr_wickradminapi::state::{
    ACCESS_DENIED_MESSAGE, NETWORK_GONE_MESSAGE,
};
use smithy_server_runtime::MultiServiceRouter;

/// The status the model declares for `UnauthorizedError` (`@httpError(401)`) — the
/// authentication class.
const UNAUTHORIZED_STATUS: u16 = 401;

/// The status the model declares for `ForbiddenError` (`@httpError(403)`) — the permission
/// class.
const FORBIDDEN_STATUS: u16 = 403;

/// The first `networkId` a fresh store mints: this service mints the ids of its networks in
/// ascending order from the low end of its own range, so the id the n-th create of a fresh
/// store mints is this plus n — which is how a case below can ask about a label BEFORE the
/// create that mints it. Every case checks that against the id its create actually returned,
/// so a change to how ids are minted fails the case rather than passing it silently.
const FIRST_MINTED_NETWORK_ID: u32 = 10_000_000;

/// How many networks a row mints before the one under test — so the label under test is the
/// first, the second and the fourth id this store mints.
const MINTED_BEFORE: &[(&str, u32)] = &[
    ("the first id this store mints", 0),
    ("the second id this store mints", 1),
    ("the fourth id this store mints", 3),
];

/// One answer as a client sees it: the status, the `x-amzn-errortype` header restJson1
/// resolves an error shape from, and the parsed body.
struct Answer {
    status: u16,
    error_type: String,
    body: Value,
}

impl Answer {
    /// The `message` member of the body, or `""` when there is none.
    fn message(&self) -> &str {
        self.body["message"].as_str().unwrap_or_default()
    }

    /// The `__type` discriminator of the body, or `""` when there is none.
    fn wire_code(&self) -> &str {
        self.body["__type"].as_str().unwrap_or_default()
    }
}

/// A fresh emulator holding only this service, over its own engine, so one case's networks
/// are invisible to another's — and so the ids this case mints start at the low end of the
/// range.
fn emulator() -> MultiServiceRouter {
    let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
    let mut router = MultiServiceRouter::new();
    // The signature is not the subject here: every request below is an AUTHENTICATED one,
    // and what is under test is how the read resolves the label it carries.
    router.set_request_authentication(false);
    router.register_service(service_com_amazonaws_wickr_wickradminapi::EmulatedService::new(
        engine,
    ));
    router
}

/// One request/response round trip.
async fn call(router: &MultiServiceRouter, method: &str, uri: &str, body: Option<Value>) -> Answer {
    let payload = body
        .map(|value| serde_json::to_vec(&value).expect("serialize the request body"))
        .unwrap_or_default();
    let request = http::Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "admin.wickr.us-east-1.amazonaws.com")
        // The SigV4 credential scope is how the router picks the service.
        .header(
            "authorization",
            "AWS4-HMAC-SHA256 Credential=AKIDEXAMPLE/20260102/us-east-1/wickr/aws4_request, \
             SignedHeaders=host, Signature=00",
        )
        .header("content-type", "application/json")
        .body(bytes::Bytes::from(payload))
        .expect("build the request");

    let response = router.dispatch(request).await;
    let status = response.status().as_u16();
    let error_type = response
        .headers()
        .get("x-amzn-errortype")
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    let raw = response.into_body();
    let body = if raw.is_empty() {
        Value::Null
    } else {
        serde_json::from_slice(&raw)
            .unwrap_or_else(|_| Value::String(String::from_utf8_lossy(&raw).into_owned()))
    };
    Answer {
        status,
        error_type,
        body,
    }
}

/// Create a network and return its minted id, failing the case if it was refused.
async fn create_network(router: &MultiServiceRouter, case: &str, name: &str) -> String {
    let answer = call(
        router,
        "POST",
        "/networks",
        Some(json!({ "networkName": name, "accessLevel": "STANDARD" })),
    )
    .await;
    assert!(
        (200..300).contains(&answer.status),
        "case {case:?}: CreateNetwork {name:?} expected a success, got {} with {}",
        answer.status,
        answer.body
    );
    answer.body["networkId"]
        .as_str()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: CreateNetwork {name:?} returned no networkId in {}",
                answer.body
            )
        })
        .to_string()
}

/// Assert `answer` is this API's refusal of a label it cannot serve: the class this
/// resolution decides, the modelled shape in both places it travels, the fixed sentence for
/// the outcome, and a body that says nothing else — in particular nothing naming the label
/// it was asked about, and never a not-found report or a validation failure.
fn assert_refused(
    case: &str,
    answer: &Answer,
    status: u16,
    shape: &str,
    message: &str,
    asked: &str,
) {
    assert_eq!(
        answer.status, status,
        "case {case:?}: expected the class this resolution decides ({status}), got {} with {}",
        answer.status, answer.body
    );
    assert_eq!(
        answer.wire_code(),
        shape,
        "case {case:?}: expected the modelled {shape} in the body, got {}",
        answer.body
    );
    assert_eq!(
        answer.error_type, shape,
        "case {case:?}: expected x-amzn-errortype {shape}, got {:?}",
        answer.error_type
    );
    assert_eq!(
        answer.message(),
        message,
        "case {case:?}: expected the fixed sentence {message:?}, got {:?}",
        answer.message()
    );
    assert!(
        !answer.body.to_string().contains(asked),
        "case {case:?}: the refusal must not disclose the id it was asked about, got {}",
        answer.body
    );
    for never in ["ResourceNotFoundError", "ValidationError"] {
        assert_ne!(
            answer.wire_code(),
            never,
            "case {case:?}: a read this API refuses is never a {never}, got {}",
            answer.body
        );
    }
    let members: Vec<&str> = answer
        .body
        .as_object()
        .unwrap_or_else(|| {
            panic!(
                "case {case:?}: expected a modelled error body, got {}",
                answer.body
            )
        })
        .keys()
        .map(String::as_str)
        .collect();
    assert!(
        members
            .iter()
            .all(|member| *member == "__type" || *member == "message"),
        "case {case:?}: a refusal must disclose nothing beyond its shape and its fixed \
         sentence, got {members:?} in {}",
        answer.body
    );
}

#[tokio::test]
async fn one_label_is_answered_in_the_class_its_current_resolution_decides() {
    for (which, minted_before) in MINTED_BEFORE {
        let router = emulator();
        // The networks minted before the one under test: they occupy the ids below it and
        // are the control that a read of the label under test disturbs nothing.
        let mut beside = Vec::new();
        for index in 0..*minted_before {
            beside.push(
                create_network(&router, which, &format!("beside-{minted_before}-{index}")).await,
            );
        }

        // The one label this case asks about in every phase below.
        let label = (FIRST_MINTED_NETWORK_ID + minted_before).to_string();

        // Phase one: this store cannot place the label as a network of this account yet.
        let case = format!("{which}, before this store can place it");
        let before_it_exists = call(&router, "GET", &format!("/networks/{label}"), None).await;
        assert_refused(
            &case,
            &before_it_exists,
            UNAUTHORIZED_STATUS,
            "UnauthorizedError",
            ACCESS_DENIED_MESSAGE,
            &label,
        );

        // Phase two: the store holds a network under that very label.
        // Short and plain: this service refuses a `networkName` outside what it accepts,
        // which the create suites are the subject of, not this one.
        let name = format!("lifecycle-{minted_before}");
        let minted = create_network(&router, which, &name).await;
        assert_eq!(
            minted, label,
            "case {which:?}: this store mints its ids in ascending order, so the create after \
             {minted_before} network(s) must mint {label}, got {minted}"
        );
        let case = format!("{which}, while this store holds it");
        let while_held = call(&router, "GET", &format!("/networks/{label}"), None).await;
        assert_eq!(
            while_held.status, 200,
            "case {case:?}: expected the network to be reported, got {} with {}",
            while_held.status, while_held.body
        );
        assert_eq!(
            while_held.body["networkId"].as_str(),
            Some(label.as_str()),
            "case {case:?}: expected the network back, got {}",
            while_held.body
        );
        assert_eq!(
            while_held.body["networkName"].as_str(),
            Some(name.as_str()),
            "case {case:?}: expected its own record, got {}",
            while_held.body
        );

        // Phase three: this account deleted the network the label places as.
        let deleted = call(&router, "DELETE", &format!("/networks/{label}"), None).await;
        assert!(
            (200..300).contains(&deleted.status),
            "case {which:?}: DeleteNetwork expected a success, got {} with {}",
            deleted.status,
            deleted.body
        );
        let case = format!("{which}, once this account deleted it");
        let once_gone = call(&router, "GET", &format!("/networks/{label}"), None).await;
        assert_refused(
            &case,
            &once_gone,
            FORBIDDEN_STATUS,
            "ForbiddenError",
            NETWORK_GONE_MESSAGE,
            &label,
        );

        // The three answers to the ONE label are three distinct answers, so neither refusal
        // class stands in for the other and neither is the reported network.
        let answers = [
            ("before this store can place it", &before_it_exists),
            ("while this store holds it", &while_held),
            ("once this account deleted it", &once_gone),
        ];
        for (first, one) in answers.iter().enumerate() {
            for second in answers.iter().skip(first + 1) {
                assert_ne!(
                    (one.1.status, one.1.wire_code()),
                    (second.1.status, second.1.wire_code()),
                    "case {which:?}: the label {label} answered {:?} the same way as {:?}: {} {}",
                    one.0,
                    second.0,
                    one.1.status,
                    one.1.body
                );
            }
        }

        // The control: the networks minted beside it are reported exactly as before, so a
        // refused read of one label neither mints, deletes nor disturbs anything.
        for id in &beside {
            let answer = call(&router, "GET", &format!("/networks/{id}"), None).await;
            assert_eq!(
                answer.status, 200,
                "case {which:?}: the network {id} this store holds must still be reported, got {} \
                 with {}",
                answer.status, answer.body
            );
            assert_eq!(
                answer.body["networkId"].as_str(),
                Some(id.as_str()),
                "case {which:?}: expected the network {id} back, got {}",
                answer.body
            );
        }
    }
}
