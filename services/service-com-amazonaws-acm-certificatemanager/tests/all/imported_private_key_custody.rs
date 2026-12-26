// SPDX-License-Identifier: CC0-1.0

//! What this service does with the PRIVATE KEY a caller imports: it takes custody of it under
//! the account's Amazon Web Services managed key for this service, and the account's event
//! history reports the call that encrypted it.
//!
//! RULE under test: every import of private key material — a new certificate and a reimport
//! alike — leaves the material encrypted under the key the predefined `alias/aws/acm` alias
//! names in that Region, bound to the certificate it belongs to by an encryption context
//! naming it, and leaves exactly ONE `Encrypt` record of `kms.amazonaws.com` in the account's
//! event history: a call this service made FOR that caller, so the record names the caller's
//! own identity with `invokedBy` naming this service, carries the key among its `Resources`
//! and the certificate in its `requestParameters.encryptionContext`, and holds no key
//! material at all. An import this service REFUSES takes custody of nothing and reports no
//! such call.
//!
//! The rows span the classes the rule generalises over rather than the one case a report
//! quoted: the key families and sizes a third-party certificate is brought in under, a first
//! import and a reimport of the same certificate, and a refused import as the control.
//!
//! The stores read here are the SHARED ones in the engine — the key service's own store,
//! which `kms:DescribeKey` and `kms:ListAliases` report that key from, and the management
//! event log, which `cloudtrail:LookupEvents` reports from — so what is asserted here is what
//! those services answer a client.

use std::sync::Arc;

use serde_json::{json, Value};
use service_com_amazonaws_acm_certificatemanager::state;
use service_com_amazonaws_kms_trentservice::state as kms_state;
use service_common::management_events::{ManagementEvent, ManagementEventLog};

use crate::certificate_import::{blob, generate_with_key, import, import_body, Blueprint};
use crate::certificate_lifecycle::{call, error_message, router_with_engine, ACCOUNT, REGION};
use crate::import_material_window_against_the_clock::Key;

/// The `eventSource` of the service the encrypting call is made TO, and the service
/// PRINCIPAL that made it — this service's own event source
/// (`smithy_query(query="service_info")` -> `cloudTrailEventSource: acm.amazonaws.com`).
const KMS_EVENT_SOURCE: &str = "kms.amazonaws.com";
const ACM_SERVICE_PRINCIPAL: &str = "acm.amazonaws.com";

/// The predefined alias of the managed key the material is encrypted under, and the
/// encryption-context key the certificate is named under — the two values this service's own
/// custody module states, read here as text so the test asserts the published form rather than
/// the constant.
const MANAGED_KEY_ALIAS: &str = "alias/aws/acm";
const CERTIFICATE_ARN_CONTEXT_KEY: &str = "aws:acm:arn";

/// The type an event's `Resources` names a KMS key by.
const KMS_KEY_RESOURCE_TYPE: &str = "AWS::KMS::Key";

/// Every record the account's event history holds, as the documents a lookup reports them in.
fn records(engine: &Arc<engine::InMemoryEngine>) -> Vec<Value> {
    let log = engine.state::<ManagementEventLog>();
    let held = log.lock();
    held.iter()
        .map(ManagementEvent::to_cloudtrail_event_json)
        .collect()
}

/// The `Encrypt` records of the key service in that history, in the order they were made.
fn encrypt_records(engine: &Arc<engine::InMemoryEngine>) -> Vec<Value> {
    records(engine)
        .into_iter()
        .filter(|event| {
            event.get("eventSource") == Some(&json!(KMS_EVENT_SOURCE))
                && event.get("eventName") == Some(&json!("Encrypt"))
        })
        .collect()
}

/// The ARN of the Amazon Web Services managed key the predefined alias names in `region`, read
/// out of the key service's own store — `None` while nothing has asked for it, which is what a
/// store holding no such key answers.
fn managed_key_arn(engine: &Arc<engine::InMemoryEngine>, region: &str) -> Option<String> {
    let keys = kms_state::service_state(&**engine)?;
    let store = keys.lock();
    let alias = store.alias(region, MANAGED_KEY_ALIAS)?;
    match store.resolve(region, &alias.target_key_id) {
        kms_state::KeyRef::Found(key) => Some(key.arn.clone()),
        _ => None,
    }
}

/// What this service HOLDS for the certificate `arn`: the ARN of the key its private key is
/// encrypted under and how many bytes that sealed copy carries, or `None` for a certificate
/// holding no sealed material.
fn custody(engine: &Arc<engine::InMemoryEngine>, arn: &str) -> Option<(String, usize)> {
    let store = engine.state::<state::ComAmazonawsAcmCertificatemanagerState>();
    let held = store.lock();
    let certificate = held.certificates.get(arn)?;
    let encrypted = certificate.encrypted_private_key.as_ref()?;
    Some((encrypted.key_arn.clone(), encrypted.sealed_len()))
}

/// Assert everything the rule states about the one `Encrypt` record the import of
/// `certificate_arn` made, which is `record`.
fn assert_encrypt_record(case: &str, record: &Value, certificate_arn: &str, key_arn: &str) {
    // The alias the call named the key by, as the key service's own ARN form writes it.
    let alias_arn = format!("arn:aws:kms:{REGION}:{ACCOUNT}:{}", MANAGED_KEY_ALIAS);
    for (member, expected) in [
        ("eventSource", json!(KMS_EVENT_SOURCE)),
        ("eventName", json!("Encrypt")),
        ("awsRegion", json!(REGION)),
        ("recipientAccountId", json!(ACCOUNT)),
        // A cryptographic operation changes nothing the account holds.
        ("readOnly", json!(true)),
        ("eventCategory", json!("Management")),
    ] {
        assert_eq!(
            record.get(member),
            Some(&expected),
            "case {case:?}: expected {member} {expected}, got {:?} in {record}",
            record.get(member)
        );
    }
    // The identity is the SERVICE itself and nothing else: no credential of the account made
    // this call, so the record names no principal of it.
    assert_eq!(
        record.get("userIdentity"),
        Some(&json!({ "type": "AWSService", "invokedBy": ACM_SERVICE_PRINCIPAL })),
        "case {case:?}: expected the service's own identity, got {:?}",
        record.get("userIdentity")
    );
    assert_eq!(
        record["requestParameters"].get("keyId"),
        Some(&json!(alias_arn)),
        "case {case:?}: expected the managed key's own alias {alias_arn} as the keyId, got {:?}",
        record["requestParameters"]
    );
    assert_eq!(
        record["requestParameters"]["encryptionContext"].get(CERTIFICATE_ARN_CONTEXT_KEY),
        Some(&json!(certificate_arn)),
        "case {case:?}: expected the encryption context to name {certificate_arn}, got {:?}",
        record["requestParameters"]
    );
    assert_eq!(
        record.get("resources"),
        Some(&json!([
            { "accountId": ACCOUNT, "type": KMS_KEY_RESOURCE_TYPE, "ARN": key_arn },
        ])),
        "case {case:?}: expected the key the alias resolved to as the one resource, got {:?}",
        record.get("resources")
    );
    assert_eq!(
        record.get("responseElements"),
        Some(&Value::Null),
        "case {case:?}: a cryptographic answer reaches no record, got {:?}",
        record.get("responseElements")
    );
    assert_eq!(
        record.get("errorCode"),
        None,
        "case {case:?}: the key service served this call, so no errorCode, got {record}"
    );
}

/// RULE: every imported private key is held encrypted under the account's one managed key for
/// this service, bound to its certificate, and each import reports exactly one such call in
/// event history.
#[tokio::test]
async fn every_imported_private_key_is_encrypted_under_the_acm_managed_key() {
    let (router, engine) = router_with_engine();

    // Nothing has asked for the account's managed key yet, so the key service holds none: the
    // key below exists because an import needed it.
    assert_eq!(
        managed_key_arn(&engine, REGION),
        None,
        "case \"before any import\": the predefined alias names no key until something asks, \
         got one"
    );

    // One row per key family and size a third-party certificate is brought in under.
    let rows: Vec<(&str, Key, &str)> = vec![
        ("an elliptic-curve P-256 key", Key::EcP256, "p256.custody.example.com"),
        ("an elliptic-curve P-384 key", Key::EcP384, "p384.custody.example.com"),
        ("an RSA-2048 key", Key::Rsa2048, "rsa2048.custody.example.com"),
    ];

    let mut keys_used: Vec<String> = Vec::new();
    for (case, key, common_name) in rows {
        let before = encrypt_records(&engine).len();
        let generated = generate_with_key(
            &Blueprint {
                common_name: Some(common_name),
                ..Blueprint::default()
            },
            &key.pair(),
        );
        let arn = import(&router, case, &import_body(&generated)).await;

        let key_arn = managed_key_arn(&engine, REGION).unwrap_or_else(|| {
            panic!("case {case:?}: an import must leave the account holding its managed key")
        });
        let (held_under, sealed_bytes) = custody(&engine, &arn).unwrap_or_else(|| {
            panic!("case {case:?}: the certificate must hold its key encrypted, and holds nothing")
        });
        assert_eq!(
            held_under, key_arn,
            "case {case:?}: expected the material held under {key_arn}, got {held_under}"
        );
        assert!(
            sealed_bytes > 0,
            "case {case:?}: the sealed copy must carry the material, got {sealed_bytes} bytes"
        );

        let made = encrypt_records(&engine);
        assert_eq!(
            made.len(),
            before + 1,
            "case {case:?}: one import encrypts once, got {} record(s) where {} were held before",
            made.len(),
            before
        );
        assert_encrypt_record(case, &made[before], &arn, &key_arn);
        keys_used.push(key_arn);
    }

    // The account has ONE managed key for this service in a Region: every import is encrypted
    // under that same key rather than under a key of its own.
    let distinct: std::collections::BTreeSet<&String> = keys_used.iter().collect();
    assert_eq!(
        distinct.len(),
        1,
        "case \"every import in one Region\": expected one managed key, got {keys_used:?}"
    );

    // No record anywhere in event history carries key material, sealed or not.
    let held = serde_json::to_string(&records(&engine)).expect("the records serialize");
    assert!(
        !held.contains("PRIVATE KEY"),
        "case \"the whole history\": no record may carry key material, and it holds {held}"
    );
}

/// RULE, the reimport half: a reimport replaces the material the record held, so its
/// replacement is taken into custody exactly as the first one was — under the same key, bound
/// to the same certificate, and reported as one more call.
#[tokio::test]
async fn a_reimport_encrypts_the_replacement_key_under_the_same_certificate() {
    let (router, engine) = router_with_engine();

    let first = generate_with_key(
        &Blueprint {
            common_name: Some("reimported.custody.example.com"),
            ..Blueprint::default()
        },
        &Key::EcP256.pair(),
    );
    let arn = import(&router, "the first import", &import_body(&first)).await;
    let (first_key, first_bytes) = custody(&engine, &arn)
        .expect("case \"the first import\": the certificate holds its key encrypted");

    // A second certificate for the same name, carrying a DIFFERENT key pair: the material the
    // record holds afterwards is this one's.
    let replacement = generate_with_key(
        &Blueprint {
            common_name: Some("reimported.custody.example.com"),
            ..Blueprint::default()
        },
        &Key::EcP384.pair(),
    );
    let before = encrypt_records(&engine).len();
    let (status, response) = call(
        &router,
        "ImportCertificate",
        &json!({
            "Certificate": blob(&replacement.certificate),
            "PrivateKey": blob(&replacement.private_key),
            "CertificateArn": &arn,
        }),
    )
    .await;
    assert_eq!(
        status, 200,
        "case \"the reimport\": ImportCertificate must answer 200, got {status} {response}"
    );

    let key_arn = managed_key_arn(&engine, REGION).expect("the account holds its managed key");
    let (held_under, sealed_bytes) =
        custody(&engine, &arn).expect("case \"the reimport\": the replacement is held encrypted");
    assert_eq!(
        (held_under.as_str(), first_key.as_str()),
        (key_arn.as_str(), key_arn.as_str()),
        "case \"the reimport\": both imports are held under the account's managed key, got \
         {held_under} after {first_key}"
    );
    assert!(
        sealed_bytes > 0 && first_bytes > 0,
        "case \"the reimport\": both sealed copies carry material, got {sealed_bytes} after \
         {first_bytes}"
    );

    let made = encrypt_records(&engine);
    assert_eq!(
        made.len(),
        before + 1,
        "case \"the reimport\": a reimport encrypts once more, got {} record(s) where {before} \
         were held before",
        made.len()
    );
    assert_encrypt_record("the reimport", &made[before], &arn, &key_arn);
}

/// RULE, the control: an import this service REFUSES stores no certificate, so there is no
/// material to take custody of and no call to report.
#[tokio::test]
async fn a_refused_import_encrypts_nothing() {
    let (router, engine) = router_with_engine();

    // A certificate and a private key that do not belong together: the key is a real key, and
    // the import is refused for not matching the certificate.
    let certificate = generate_with_key(
        &Blueprint {
            common_name: Some("mismatched.custody.example.com"),
            ..Blueprint::default()
        },
        &Key::EcP256.pair(),
    );
    let other = generate_with_key(
        &Blueprint {
            common_name: Some("other.custody.example.com"),
            ..Blueprint::default()
        },
        &Key::EcP384.pair(),
    );
    let (status, response) = call(
        &router,
        "ImportCertificate",
        &json!({
            "Certificate": blob(&certificate.certificate),
            "PrivateKey": blob(&other.private_key),
        }),
    )
    .await;
    assert_eq!(
        status, 400,
        "case \"a key that is not the certificate's\": expected HTTP 400, got {status} {response}"
    );
    assert_eq!(
        error_message(&response),
        "Key provided does not match the certificate.",
        "case \"a key that is not the certificate's\": unexpected refusal, got {response}"
    );

    let made = encrypt_records(&engine);
    assert!(
        made.is_empty(),
        "case \"a key that is not the certificate's\": a refused import encrypts nothing, got \
         {made:?}"
    );
    assert_eq!(
        managed_key_arn(&engine, REGION),
        None,
        "case \"a key that is not the certificate's\": nothing asked for the managed key, so the \
         account holds none"
    );
}
