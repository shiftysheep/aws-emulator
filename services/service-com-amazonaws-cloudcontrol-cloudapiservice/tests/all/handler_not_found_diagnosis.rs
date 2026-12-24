// SPDX-License-Identifier: CC0-1.0

//! WHOSE words a not-found refusal carries, and WHICH resource that diagnostic names.
//!
//! Cloud Control API acts on a resource through the resource type's own handler, so the
//! diagnostic inside a refusal is that HANDLER's. Three rules follow, one per shape a
//! handler's answer takes, and each suite here holds the service to one of them:
//!
//! * **a handler that reports an absence as its own bare diagnosis states exactly that, with
//!   nothing of the request in it** — nothing is echoed back, so no reference the caller sent
//!   is reflected as a resolved-but-missing resource;
//! * **a handler that reaches the owning service through that service's SDK RELAYS what the
//!   call answered: the owning service's own sentence about the record it addresses, inside
//!   its client's account of the refused call (the service, the status it answered, the id of
//!   the call and the attempts made at it)** — so a caller learns which service refused and
//!   with what status;
//! * **a handler reporting through the generic resource-provider base class states the
//!   uniform sentence naming the type and the resource's OWN primary identifier — which for a
//!   type whose `primaryIdentifier` is a COMBINATION of properties is the value of the pointer
//!   the schema lists first, the rest of the combination naming the context the resource hangs
//!   in rather than the resource.**
//!
//! Each suite's rows differ along what its rule generalises over: which reference the request
//! addressed the absent resource by, how it came to be absent, and — for the compound rule —
//! which values the combination carries. Every suite's control is a resource that IS there,
//! so the refusals are a lookup's answer rather than a blanket one.

use serde_json::json;

use super::emulator::{code, message, text, Emulator};
use super::refusal_wording::{
    assert_handler_not_found, generic_not_found, handler_failure, relayed_call,
};

/// The type whose handler reports an absence as its own bare diagnosis.
const KEY_PAIR: &str = "AWS::EC2::KeyPair";

/// The whole diagnosis that handler states, which names nothing of the request.
const KEY_PAIR_DIAGNOSIS: &str = "NotFound";

/// The type whose handler relays Amazon API Gateway's own answer.
const REST_API: &str = "AWS::ApiGateway::RestApi";

/// The name that service's SDK client carries, which its rendering of an exception names the
/// service by.
const API_GATEWAY_CLIENT: &str = "ApiGateway";

/// The status that service answers a read of a record it does not hold with.
const NOT_FOUND_STATUS: u16 = 404;

/// The type whose schema points `primaryIdentifier` at the certificate's own ARN and the ARN of
/// the authority that issued it — the pair `acm-pca:GetCertificate` takes.
const CERTIFICATE: &str = "AWS::ACMPCA::Certificate";

/// The delimiter the registry joins the values of a compound primary identifier with.
const DELIMITER: char = '|';

/// One certificate authority ARN, and the certificate ARN one of its issued certificates
/// carries: the forms AWS Private CA builds for each.
fn certificate_arns(authority: &str, serial: &str) -> (String, String) {
    let authority =
        format!("arn:aws:acm-pca:us-east-1:000000000000:certificate-authority/{authority}");
    (format!("{authority}/certificate/{serial}"), authority)
}

#[tokio::test]
async fn a_handler_that_states_a_bare_diagnosis_echoes_nothing_of_the_request() {
    let emulator = Emulator::with_ec2();
    // One key pair that exists, so a row can address a resource that WAS there, and one
    // reference that resolves to nothing while naming a real id.
    let held = emulator
        .provision(KEY_PAIR, &json!({ "KeyName": "diagnosis-held-key" }))
        .await;
    let held_id = text(&emulator.properties(KEY_PAIR, &held).await, "KeyPairId");
    let removed = emulator
        .provision(KEY_PAIR, &json!({ "KeyName": "diagnosis-removed-key" }))
        .await;
    emulator.delete_and_settle(KEY_PAIR, &removed).await;

    // (case, the reference the request carries)
    let rows: Vec<(&str, String)> = vec![
        ("a name no key pair of this Region answers to", "diagnosis-absent-key".to_string()),
        ("the name of a key pair this case deleted", removed.clone()),
        // The id Amazon EC2 assigned is a SECONDARY identifier: as a bare string it is the
        // type's primary identifier, which no key pair answers to.
        ("the id of a key pair that exists, as a bare string", held_id.clone()),
        ("an id nothing was ever assigned", "key-0123456789abcdef0".to_string()),
    ];
    for (case, reference) in rows {
        let (status, body) = emulator.get(KEY_PAIR, &reference).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException, got {:?}",
            code(&body)
        );
        let stated = message(&body);
        assert_handler_not_found(&stated, KEY_PAIR, KEY_PAIR_DIAGNOSIS, case);
        // Nothing of the reference reaches the diagnosis, which is the point of this rule.
        assert!(
            !stated.contains(reference.as_str()),
            "case {case:?}: expected the diagnosis to name nothing of the request, got \
             {stated:?}"
        );
    }

    // The control: the key pair that IS there reads, so each refusal above is a lookup's
    // answer. Its minted id names it through the JSON form, which is the form a secondary
    // identifier names a resource in.
    for (case, reference) in [
        ("the primary identifier", held.clone()),
        (
            "the schema's secondary identifier as JSON",
            json!({ "KeyPairId": held_id }).to_string(),
        ),
    ] {
        let (status, body) = emulator.get(KEY_PAIR, &reference).await;
        assert_eq!(
            status, 200,
            "case {case:?}: the key pair that exists must read, got {status} with body {body:?}"
        );
        assert_eq!(
            text(&body["ResourceDescription"], "Identifier"),
            held,
            "case {case:?}: expected the resource the reference names, got {body:?}"
        );
    }
}

#[tokio::test]
async fn a_handler_that_relays_its_clients_rendering_carries_the_owning_services_answer() {
    let emulator = Emulator::with_apigateway();
    let api = emulator
        .provision(REST_API, &json!({ "Name": "diagnosis-api" }))
        .await;
    let removed = emulator
        .provision(REST_API, &json!({ "Name": "diagnosis-removed-api" }))
        .await;
    emulator.delete_and_settle(REST_API, &removed).await;

    // The account the relayed sentence names the record by, read from the one place every
    // answer of this emulator reads it from.
    let account = engine::emulator_account_id();

    // (case, the reference the request carries)
    let rows: Vec<(&str, String)> = vec![
        // An api's NAME is not its identifier: the type's `primaryIdentifier` is the id that
        // service minted, so the name reaches `apigateway:GetRestApi` as an api identifier it
        // does not hold.
        ("the Name of an api that exists", "diagnosis-api".to_string()),
        ("the id of an api this case deleted", removed.clone()),
        ("an id nothing was ever minted for", "abcdefghij".to_string()),
    ];
    for (case, reference) in rows {
        let (status, body) = emulator.get(REST_API, &reference).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException, got {:?}",
            code(&body)
        );
        let (detail, handler_error_code, _) = handler_failure(&message(&body), REST_API, case);
        assert_eq!(
            handler_error_code, "NotFound",
            "case {case:?}: expected the NotFound handler error code, got \
             {handler_error_code:?}"
        );
        let relayed = relayed_call(&detail, case);
        assert_eq!(
            (
                relayed.sentence.as_str(),
                relayed.service.as_str(),
                relayed.status,
                relayed.attempts,
            ),
            (
                format!("Invalid API identifier specified {account}:{reference}").as_str(),
                API_GATEWAY_CLIENT,
                NOT_FOUND_STATUS,
                1,
            ),
            "case {case:?}: expected the owning service's own answer inside its client's \
             account of the refused call, got {detail:?}"
        );
    }

    // The control: the api that IS there reads under the id that service minted.
    let (status, body) = emulator.get(REST_API, &api).await;
    assert_eq!(
        status, 200,
        "the api that exists must read, got {status} with body {body:?}"
    );
}

#[tokio::test]
async fn a_compound_identified_resource_is_named_by_its_own_leading_pointer() {
    let emulator = Emulator::new();
    // The rows differ along the values the combination carries: two certificates of one
    // authority, and one of another, so the segment the diagnostic names is read off the
    // reference rather than fixed.
    let rows = [
        (
            "a certificate of one authority",
            certificate_arns("11111111-2222-4333-8444-555555555555", "aabbccdd01"),
        ),
        (
            "a second certificate of that same authority",
            certificate_arns("11111111-2222-4333-8444-555555555555", "ffeeddcc02"),
        ),
        (
            "a certificate of another authority",
            certificate_arns("99999999-8888-4777-8666-555555555555", "0f0f0f0f03"),
        ),
    ];
    for (case, (certificate, authority)) in rows {
        let reference = format!("{certificate}{DELIMITER}{authority}");
        let (status, body) = emulator.get(CERTIFICATE, &reference).await;
        assert_eq!(
            status, 400,
            "case {case:?}: expected HTTP 400, got {status} with body {body:?}"
        );
        assert_eq!(
            code(&body),
            "ResourceNotFoundException",
            "case {case:?}: expected a ResourceNotFoundException, got {:?}",
            code(&body)
        );
        // The resource's OWN identity is what the sentence names: the certificate, not the
        // reference the request carried.
        assert_handler_not_found(
            &message(&body),
            CERTIFICATE,
            &generic_not_found(CERTIFICATE, &certificate),
            case,
        );
    }

    // A type identified by ONE property is named by that one value, so the rule above is
    // about the COMBINATION rather than about the sentence.
    let parameter = "AWS::SSM::Parameter";
    let (status, body) = emulator.get(parameter, "/diagnosis/absent").await;
    assert_eq!(
        status, 400,
        "a parameter nothing holds must not resolve, got {status} with body {body:?}"
    );
    assert_handler_not_found(
        &message(&body),
        parameter,
        &generic_not_found(parameter, "/diagnosis/absent"),
        "a type identified by one property",
    );
}
