// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for creating a KMS key IN A CUSTOM KEY STORE, driven over the wire
//! through the shared [`super::harness`].
//!
//! The rule under test: `CreateKey` judges the combination of `Origin`, `CustomKeyStoreId`,
//! `XksKeyId`, `KeySpec` and `MultiRegion` the request carries — each of those members
//! states which of the others it belongs with — BEFORE it resolves the key store the
//! request names, so a request whose parameters cannot hold together is refused as the
//! request defect it is (`ValidationException`) whatever store its id names, and only a
//! request whose parameters DO hold together is answered about the key store
//! (`CustomKeyStoreNotFoundException`, which this service answers with the error code
//! alone wherever it answers it).
//!
//! The rows differ along what the rule generalises over: which of the two custom-key-store
//! origins is asked for, which of the three members is present and which is missing, the
//! key spec (symmetric, HMAC, each asymmetric family) and whether the key is multi-Region —
//! each with a key store id that names NO key store, so every row is decided by the
//! parameters alone. One further row seeds a key store that DOES exist, which is where the
//! lookup succeeds and the key material of a key in a custom key store — material that
//! lives in a CloudHSM cluster or behind an external key store's proxy, neither of which
//! this emulator holds — is reported as not implemented.
//!
//! No row may mint a key: every refusal is asserted against the keys `ListKeys` reports
//! afterwards.

use std::sync::Arc;

use serde_json::{json, Value};

use service_com_amazonaws_kms_trentservice::state::{
    mint_custom_key_store_id, service_state, CloudHsmCluster, CustomKeyStore,
    CustomKeyStoreBacking,
};

use super::harness::{call, error_code, error_message, ok, router_with_engine, REGION};

/// A key store id of the form `CreateCustomKeyStore` mints, naming no key store this
/// account and Region holds: every parameter row sends this one, so what each row is
/// refused for is its parameters and never the store.
const ABSENT_CUSTOM_KEY_STORE_ID: &str = "cks-1234567890abcdef0";

/// An external key id of the form an external key store's proxy publishes
/// (`smithy_query(query="shape",shape="XksKeyIdType")`: `@length(1..128)`,
/// `^[a-zA-Z0-9-_.]+$`).
const XKS_KEY_ID: &str = "external-key-1";

/// How many keys the Region holds, so a refused create can be shown to have minted none.
async fn key_count(router: &smithy_server_runtime::MultiServiceRouter) -> usize {
    let listed = ok(router, "ListKeys", &json!({})).await;
    listed["Keys"].as_array().map_or(0, Vec::len)
}

/// One row: the case, the `CreateKey` request, and the refusal it earns.
struct Row {
    case: &'static str,
    request: Value,
    code: &'static str,
    /// The whole `message` the refusal carries, which for every class here is fixed text or
    /// the two values the request gave.
    message: String,
}

impl Row {
    /// A row refused for the combination of parameters it carries.
    fn invalid(case: &'static str, request: Value, message: &str) -> Self {
        Self {
            case,
            request,
            code: "ValidationException",
            message: message.to_string(),
        }
    }

    /// A row refused because the key store its (holding-together) parameters name does not
    /// exist, which this service answers with the error code alone.
    fn no_such_key_store(case: &'static str, request: Value) -> Self {
        Self {
            case,
            request,
            code: "CustomKeyStoreNotFoundException",
            message: String::new(),
        }
    }
}

/// The rows. Every one of them carries a key store id that names no key store, or no key
/// store id at all, so none of them can be decided by a lookup.
fn rows() -> Vec<Row> {
    vec![
        // An origin whose key material lives in a custom key store needs the id of the
        // store that holds it.
        Row::invalid(
            "AWS_CLOUDHSM with no CustomKeyStoreId",
            json!({"Origin": "AWS_CLOUDHSM"}),
            "Please specify Custom Key Store ID",
        ),
        Row::invalid(
            "EXTERNAL_KEY_STORE with neither XksKeyId nor CustomKeyStoreId",
            json!({"Origin": "EXTERNAL_KEY_STORE"}),
            "Please specify Custom Key Store ID",
        ),
        Row::no_such_key_store(
            // The external key such a key is made of is the key store proxy's own answer,
            // so a request that names none is answered about the key store, not about the
            // member: this one names a key store that does not exist.
            "EXTERNAL_KEY_STORE with a key store but no XksKeyId",
            json!({"Origin": "EXTERNAL_KEY_STORE",
                   "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID}),
        ),
        Row::invalid(
            "EXTERNAL_KEY_STORE with an XksKeyId but no key store",
            json!({"Origin": "EXTERNAL_KEY_STORE", "XksKeyId": XKS_KEY_ID}),
            "Please specify Custom Key Store ID",
        ),
        // A key store id under an origin that does not live in one.
        Row::invalid(
            "a CustomKeyStoreId under the default origin",
            json!({"CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID}),
            "If you specify a CustomKeyStoreId, the value of Origin must be AWS_CLOUDHSM or \
             EXTERNAL_KEY_STORE",
        ),
        Row::invalid(
            "a CustomKeyStoreId under Origin AWS_KMS",
            json!({"Origin": "AWS_KMS", "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID}),
            "If you specify a CustomKeyStoreId, the value of Origin must be AWS_CLOUDHSM or \
             EXTERNAL_KEY_STORE",
        ),
        Row::invalid(
            "a CustomKeyStoreId under Origin EXTERNAL",
            json!({"Origin": "EXTERNAL", "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID}),
            "If you specify a CustomKeyStoreId, the value of Origin must be AWS_CLOUDHSM or \
             EXTERNAL_KEY_STORE",
        ),
        // An external key under an origin whose material is not an external key.
        Row::invalid(
            "an XksKeyId under the default origin",
            json!({"XksKeyId": XKS_KEY_ID}),
            "If you specify an XksKeyId, the value of Origin must be EXTERNAL_KEY_STORE",
        ),
        Row::invalid(
            "an XksKeyId under Origin EXTERNAL",
            json!({"Origin": "EXTERNAL", "XksKeyId": XKS_KEY_ID}),
            "If you specify an XksKeyId, the value of Origin must be EXTERNAL_KEY_STORE",
        ),
        Row::invalid(
            "an XksKeyId under Origin AWS_CLOUDHSM",
            json!({"Origin": "AWS_CLOUDHSM", "XksKeyId": XKS_KEY_ID,
                   "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID}),
            "If you specify an XksKeyId, the value of Origin must be EXTERNAL_KEY_STORE",
        ),
        // A key store holds a symmetric encryption key and nothing else, so every other
        // key spec is one that origin does not support. One row per asymmetric family and
        // one for HMAC.
        Row::invalid(
            "an RSA key spec in a CloudHSM key store",
            json!({"Origin": "AWS_CLOUDHSM", "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID,
                   "KeySpec": "RSA_2048", "KeyUsage": "SIGN_VERIFY"}),
            "KeySpec RSA_2048 is not supported for Origin AWS_CLOUDHSM",
        ),
        Row::invalid(
            "an HMAC key spec in a CloudHSM key store",
            json!({"Origin": "AWS_CLOUDHSM", "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID,
                   "KeySpec": "HMAC_256", "KeyUsage": "GENERATE_VERIFY_MAC"}),
            "KeySpec HMAC_256 is not supported for Origin AWS_CLOUDHSM",
        ),
        Row::invalid(
            "an elliptic-curve key spec in an external key store",
            json!({"Origin": "EXTERNAL_KEY_STORE", "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID,
                   "XksKeyId": XKS_KEY_ID, "KeySpec": "ECC_NIST_P256",
                   "KeyUsage": "SIGN_VERIFY"}),
            "KeySpec ECC_NIST_P256 is not supported for Origin EXTERNAL_KEY_STORE",
        ),
        Row::invalid(
            "a post-quantum signing key spec in a CloudHSM key store",
            json!({"Origin": "AWS_CLOUDHSM", "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID,
                   "KeySpec": "ML_DSA_65", "KeyUsage": "SIGN_VERIFY"}),
            "KeySpec ML_DSA_65 is not supported for Origin AWS_CLOUDHSM",
        ),
        // A multi-Region key's material is shared between Regions, which a key store in
        // one Region cannot hold.
        Row::invalid(
            "a multi-Region key in a CloudHSM key store",
            json!({"Origin": "AWS_CLOUDHSM", "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID,
                   "MultiRegion": true}),
            "Multi-Region keys are not supported in custom key stores. ORIGIN is AWS_CLOUDHSM",
        ),
        Row::invalid(
            "a multi-Region key in an external key store",
            json!({"Origin": "EXTERNAL_KEY_STORE", "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID,
                   "XksKeyId": XKS_KEY_ID, "MultiRegion": true}),
            "Multi-Region keys are not supported in custom key stores. ORIGIN is \
             EXTERNAL_KEY_STORE",
        ),
        // A request whose parameters DO hold together is the one that is answered about
        // the key store — with the error code alone.
        Row::no_such_key_store(
            "a symmetric key in a CloudHSM key store that does not exist",
            json!({"Origin": "AWS_CLOUDHSM",
                   "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID}),
        ),
        Row::no_such_key_store(
            "a symmetric key in an external key store that does not exist",
            json!({"Origin": "EXTERNAL_KEY_STORE", "XksKeyId": XKS_KEY_ID,
                   "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID}),
        ),
        // `MultiRegion: false` is the default stated outright, so it is not a key in a
        // custom key store at all and the row is decided by the key store, as the two
        // above are.
        Row::no_such_key_store(
            "a single-Region key stated outright in a key store that does not exist",
            json!({"Origin": "AWS_CLOUDHSM", "MultiRegion": false,
                   "CustomKeyStoreId": ABSENT_CUSTOM_KEY_STORE_ID}),
        ),
    ]
}

/// The rule: the parameter combination is judged first, the key store second, and no
/// refused request mints a key.
#[tokio::test]
async fn create_key_judges_its_parameters_before_the_custom_key_store() {
    let (router, _engine) = router_with_engine();

    for row in rows() {
        let case = row.case;
        let (status, payload) = call(&router, REGION, "CreateKey", &row.request).await;
        assert_eq!(
            (status, error_code(&payload).as_str()),
            (400, row.code),
            "case {case:?}: expected HTTP 400 {}, got {status} with {payload}",
            row.code
        );
        let message = error_message(&payload);
        assert_eq!(
            message, row.message,
            "case {case:?}: expected the message {:?}, got {message:?}",
            row.message
        );
        assert!(
            payload["KeyMetadata"].is_null(),
            "case {case:?}: a refused create answers no key metadata, got {payload}"
        );
    }

    assert_eq!(
        key_count(&router).await,
        0,
        "case after every refusal: no refused create may mint a key"
    );
}

/// The same rule from the other side: when the key store the request names DOES exist, the
/// parameters are still judged first — and a request that gets past them reaches the one
/// part of this that is not written, the key material a custom key store holds, which is
/// reported as not implemented rather than answered with a key whose material nothing
/// generated.
#[tokio::test]
async fn a_key_store_that_exists_is_reached_only_by_a_request_that_holds_together() {
    let (router, engine) = router_with_engine();

    // A key store of this Region, seeded as a create leaves it — the same record
    // `CreateCustomKeyStore` writes (`super::error_semantics` seeds the family the same
    // way).
    let store = CustomKeyStore::new(
        mint_custom_key_store_id().expect("the platform produces entropy for a key store id"),
        REGION.to_string(),
        "key-creation".to_string(),
        CustomKeyStoreBacking::CloudHsm(CloudHsmCluster {
            cloud_hsm_cluster_id: "cluster-2vkpqmfjzck".to_string(),
            trust_anchor_certificate:
                "-----BEGIN CERTIFICATE-----\nZmlyc3Q=\n-----END CERTIFICATE-----".to_string(),
        }),
    );
    let custom_key_store_id = store.custom_key_store_id.clone();
    seed(&engine, store);

    // A parameter combination that cannot hold is refused as the request defect it is,
    // even though the key store is right there.
    let (status, payload) = call(
        &router,
        REGION,
        "CreateKey",
        &json!({"Origin": "AWS_CLOUDHSM", "CustomKeyStoreId": &custom_key_store_id,
                "KeySpec": "RSA_4096", "KeyUsage": "SIGN_VERIFY"}),
    )
    .await;
    assert_eq!(
        (
            status,
            error_code(&payload).as_str(),
            error_message(&payload).as_str()
        ),
        (
            400,
            "ValidationException",
            "KeySpec RSA_4096 is not supported for Origin AWS_CLOUDHSM"
        ),
        "case an existing key store with a key spec it cannot hold: got {status} with {payload}"
    );

    // One whose parameters hold together reaches the key store, which exists — so what is
    // left is the key material, and that is reported as not implemented.
    let (status, payload) = call(
        &router,
        REGION,
        "CreateKey",
        &json!({"Origin": "AWS_CLOUDHSM", "CustomKeyStoreId": &custom_key_store_id}),
    )
    .await;
    assert_eq!(
        (status, error_code(&payload).as_str()),
        (501, "NotImplemented"),
        "case an existing key store: expected the scaffold's 501, got {status} with {payload}"
    );

    assert_eq!(
        key_count(&router).await,
        0,
        "case after both calls: neither minted a key"
    );
}

/// Seed one key store into the store the router was built over.
fn seed(engine: &Arc<engine::InMemoryEngine>, store: CustomKeyStore) {
    let state = service_state(&**engine).expect("the KMS state store is reachable");
    state.lock().insert_custom_key_store(store);
}
