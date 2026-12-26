// SPDX-License-Identifier: CC0-1.0

//! How a call this service REFUSED is classified in the account's event history.
//!
//! RULE under test: a call refused for want of PERMISSION is recorded under the
//! authorization layer's own code — `AccessDenied` — with the sentence the caller was
//! answered with, while the caller itself is answered the `AccessDeniedException` fault
//! shape; every other refusal is recorded under its own fault shape's name, and a call that
//! was SERVED carries no error at all. The two codes are read by different clients: an SDK
//! branches on the one it was answered with, a detection rule matches on the one in event
//! history.
//!
//! The rows span the classes the rule generalises over rather than one call: two different
//! cryptographic operations refused on two different Amazon Web Services managed keys (whose
//! own key policy admits no direct use at all), a refusal of another class entirely, and a
//! served call as the control.
//!
//! The store read here is the SHARED log in the engine
//! (`service_common::management_events::ManagementEventLog`), which is the one store
//! CloudTrail's `LookupEvents` reports from — so a record found here is a record a lookup
//! serves.

use std::sync::Arc;

use serde_json::{json, Value};
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use super::harness::{call, error_code, error_message, ok, router_with_engine, REGION};

/// The fault shape the CALLER of a refused-for-permission call is answered with.
const ANSWERED_AS: &str = "AccessDeniedException";

/// The `errorCode` the RECORD of such a call carries instead.
const RECORDED_AS: &str = "AccessDenied";

/// A predefined Amazon Web Services alias names the managed key of the service its
/// `aws/<service-name>` segment names, whose key policy confines every cryptographic use of
/// the key to that service's own path to it — so a caller asking this service for one
/// directly is refused whatever else is in force.
const MANAGED_ALIASES: [&str; 2] = ["alias/aws/acm", "alias/aws/s3"];

/// Every record the account's event history holds, as the documents a lookup reports them in.
fn records(engine: &Arc<engine::InMemoryEngine>) -> Vec<Value> {
    let log = engine.state::<ManagementEventLog>();
    let held = log.lock();
    held.iter()
        .map(ManagementEvent::to_cloudtrail_event_json)
        .collect()
}

/// The one record appended after `from`, which is the record of the call just made.
fn record_made_after(case: &str, engine: &Arc<engine::InMemoryEngine>, from: usize) -> Value {
    let held = records(engine);
    let made: Vec<&Value> = held.iter().skip(from).collect();
    assert_eq!(
        made.len(),
        1,
        "case {case:?}: one call must leave exactly one record, got {made:?}"
    );
    made.into_iter().next().cloned().unwrap_or(Value::Null)
}

/// RULE: a refusal for want of permission is recorded under the authorization layer's code,
/// and every other answer under its own.
#[tokio::test]
async fn a_refusal_for_want_of_permission_is_recorded_as_an_authorization_denial() {
    let (router, engine) = router_with_engine();

    // The plaintext a cryptographic row encrypts, and a data key's spec: neither is what the
    // rows differ along — the key and the operation are.
    let plaintext = aws_smithy_types::base64::encode("material");

    for alias in MANAGED_ALIASES {
        // Describing a predefined alias is what associates it with the account's managed key,
        // so the rows below name a key this endpoint really holds.
        let described = ok(&router, "DescribeKey", &json!({ "KeyId": alias })).await;
        let key_arn = described["KeyMetadata"]["Arn"]
            .as_str()
            .unwrap_or_else(|| panic!("case {alias:?}: DescribeKey names the key, got {described}"))
            .to_string();

        for (operation, body) in [
            (
                "Encrypt",
                json!({ "KeyId": alias, "Plaintext": plaintext.clone() }),
            ),
            (
                "GenerateDataKey",
                json!({ "KeyId": alias, "KeySpec": "AES_256" }),
            ),
        ] {
            let case = format!("{operation} on {alias}");
            let before = records(&engine).len();
            let (status, payload) = call(&router, REGION, operation, &body).await;
            assert_eq!(
                (status, error_code(&payload).as_str()),
                (400, ANSWERED_AS),
                "case {case:?}: expected the caller to be answered {ANSWERED_AS}, got {status} \
                 {payload}"
            );
            let answered = error_message(&payload);

            let record = record_made_after(&case, &engine, before);
            assert_eq!(
                record.get("errorCode"),
                Some(&json!(RECORDED_AS)),
                "case {case:?}: expected the record to carry {RECORDED_AS}, got {record}"
            );
            assert_eq!(
                record.get("errorMessage"),
                Some(&json!(answered)),
                "case {case:?}: expected the sentence the caller saw ({answered:?}), got {:?}",
                record.get("errorMessage")
            );
            assert_eq!(
                record.get("eventName"),
                Some(&json!(operation)),
                "case {case:?}: the record names the operation called, got {record}"
            );
            assert!(
                record["errorMessage"]
                    .as_str()
                    .is_some_and(|sentence| sentence.contains(&key_arn)),
                "case {case:?}: the refusal names the key {key_arn}, got {record}"
            );
        }
    }
}

/// RULE, the other half: a refusal of any other class is recorded under its own fault shape's
/// name, and a served call carries no error at all — so the classification above is the
/// permission class's and not every refusal's.
#[tokio::test]
async fn every_other_answer_is_recorded_under_its_own_class() {
    let (router, engine) = router_with_engine();

    // A key id of the right form that names no key of this account and Region: the refusal is
    // a not-found one, which is recorded as itself.
    let absent = "00000000-1111-2222-3333-444444444444";
    let before = records(&engine).len();
    let (status, payload) = call(
        &router,
        REGION,
        "Encrypt",
        &json!({
            "KeyId": absent,
            "Plaintext": aws_smithy_types::base64::encode("material"),
        }),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload).as_str()),
        (400, "NotFoundException"),
        "case \"a key that is not there\": expected NotFoundException, got {status} {payload}"
    );
    let record = record_made_after("a key that is not there", &engine, before);
    assert_eq!(
        record.get("errorCode"),
        Some(&json!("NotFoundException")),
        "case \"a key that is not there\": a record carries the fault shape the caller saw, got \
         {record}"
    );

    // And a call this service SERVED: no error of either spelling.
    let before = records(&engine).len();
    ok(&router, "CreateKey", &json!({})).await;
    let record = record_made_after("a key created", &engine, before);
    for absent_member in ["errorCode", "errorMessage"] {
        assert_eq!(
            record.get(absent_member),
            None,
            "case \"a key created\": a served call records no {absent_member}, got {record}"
        );
    }
}
