// SPDX-License-Identifier: CC0-1.0

//! End-to-end tests for the FORM of the `ProfileObjectUniqueKey` the service mints, and for
//! resolving the `ProfileId` a profile-object read is addressed at.
//!
//! Two rules are under test:
//!
//! 1. The `ProfileObjectUniqueKey` minted for an ingested object — by the single put and by
//!    a batch item alike — is the standard, padded base64 of a 32-byte value: 43 characters
//!    of `[A-Za-z0-9+/]` followed by one `=`, which sits inside the member's modelled
//!    1..255 characters (`string1To255`, `smithy_query(query="shape",
//!    shape="ListProfileObjectsItem")`). The VALUE is per-object and is not asserted; the
//!    form is, because a client round-trips the key it was handed into the reads that take
//!    one and sizes its storage from it.
//! 2. A read addressed at ONE profile of a domain resolves that `ProfileId` against the
//!    domain first: an id the domain never minted, or no longer holds, names no resource
//!    and is `ResourceNotFoundException` (404) with the sentence that absence is worded
//!    with, rather than an empty page that cannot be told apart from a profile holding
//!    nothing.
//!
//! Every case goes through the real router, so what is asserted is the wire behaviour a
//! client sees. The HTTP plumbing and the create helpers are this crate's one test harness,
//! in `tests/all/domain_profile_lifecycle.rs`; the object type these tests ingest through is
//! the contact record of `tests/all/profile_objects.rs`.

use serde_json::{json, Value};

use crate::domain_profile_lifecycle::{error_code, error_message, Emulator};
use crate::profile_objects::{contact, ingest, put_contact_type};

/// The object type every case below ingests through.
const OBJECT_TYPE: &str = "Contact_Record";

/// How many characters a minted key carries: the base64 of 32 bytes.
const KEY_LENGTH: usize = 44;

/// `ListProfileObjects` over the wire: `POST /domains/{DomainName}/profiles/objects`.
async fn list_objects(emulator: &Emulator, domain: &str, profile_id: &str) -> (u16, Value) {
    emulator
        .send(
            "POST",
            &format!("/domains/{domain}/profiles/objects"),
            Some(json!({ "ObjectTypeName": OBJECT_TYPE, "ProfileId": profile_id })),
        )
        .await
}

/// `ListCalculatedAttributesForProfile` over the wire, the other read addressed at one
/// profile of a domain: `GET /domains/{DomainName}/profile/{ProfileId}/calculated-attributes`.
async fn list_calculated_attributes(
    emulator: &Emulator,
    domain: &str,
    profile_id: &str,
) -> (u16, Value) {
    emulator
        .send(
            "GET",
            &format!("/domains/{domain}/profile/{profile_id}/calculated-attributes"),
            None,
        )
        .await
}

/// `BatchPutProfileObject` over the wire:
/// `PUT /domains/{DomainName}/profiles/objects/batch-put-profile-object`.
async fn batch_put(emulator: &Emulator, domain: &str, items: Vec<Value>) -> (u16, Value) {
    emulator
        .send(
            "PUT",
            &format!("/domains/{domain}/profiles/objects/batch-put-profile-object"),
            Some(json!({ "ObjectTypeName": OBJECT_TYPE, "Items": items })),
        )
        .await
}

/// Whether `key` has the form the service hands a `ProfileObjectUniqueKey` out in: the
/// standard, padded base64 of 32 bytes.
fn is_base64_of_32_bytes(key: &str) -> bool {
    let bytes = key.as_bytes();
    bytes.len() == KEY_LENGTH
        && bytes[KEY_LENGTH - 1] == b'='
        && bytes[..KEY_LENGTH - 1]
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'+' || *byte == b'/')
}

/// The `ProfileObjectUniqueKey`s a listing reports for one profile, asserting it succeeded.
async fn listed_keys(emulator: &Emulator, domain: &str, profile_id: &str) -> Vec<String> {
    let (status, body) = list_objects(emulator, domain, profile_id).await;
    assert_eq!(
        status, 200,
        "listing the objects of {profile_id}: expected 200, got {status} {body:?}"
    );
    body.get("Items")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
        .iter()
        .map(|item| {
            item.get("ProfileObjectUniqueKey")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        })
        .collect()
}

/// A domain holding the contact-record type, ready to ingest into.
async fn seeded(domain: &str) -> Emulator {
    let emulator = Emulator::new();
    emulator.create_domain(domain, 90).await;
    put_contact_type(&emulator, domain, OBJECT_TYPE, true).await;
    emulator
}

/// RULE 1: every minted `ProfileObjectUniqueKey` is the standard padded base64 of a 32-byte
/// value, whichever ingest minted it and whichever read reports it.
///
/// The table spans what the key is derived over: the identity the object carries, how much
/// data sits beside it, how deeply nested that data is, and the JSON kinds the members hold.
#[tokio::test]
async fn a_minted_unique_key_is_the_padded_base64_of_a_32_byte_value() {
    let emulator = seeded("keyformdom").await;

    // (case, the object ingested). Every row carries the type's UNIQUE and PROFILE key
    // values, so what differs between rows is only the data the key is derived over.
    let rows: Vec<(&str, Value)> = vec![
        (
            "a minimal object",
            contact("k-1", json!({ "phone": "+15550000001" }), json!({})),
        ),
        (
            "an identifier of one character",
            contact("x", json!({ "phone": "+15550000002" }), json!({})),
        ),
        (
            "an identifier carrying characters outside the base64 alphabet",
            contact("k/3+id=", json!({ "phone": "+15550000003" }), json!({})),
        ),
        (
            "an object carrying every mapped member",
            contact(
                "k-4",
                json!({
                    "phone": "+15550000004",
                    "email": "k4@example.com",
                    "firstName": "Ada",
                    "city": "Lisbon",
                }),
                json!({ "accountNumber": "A-0004" }),
            ),
        ),
        (
            "an object carrying numbers and booleans beside its keys",
            contact(
                "k-5",
                json!({ "phone": "+15550000005" }),
                json!({ "seen": 42, "verified": true, "score": 1.5 }),
            ),
        ),
        (
            "an object carrying a deeply nested member",
            contact(
                "k-6",
                json!({ "phone": "+15550000006" }),
                json!({ "trail": { "a": { "b": { "c": ["deep", "deeper"] } } } }),
            ),
        ),
        (
            "an object carrying a long member",
            contact(
                "k-7",
                json!({ "phone": "+15550000007" }),
                json!({ "notes": "n".repeat(20_000) }),
            ),
        ),
    ];

    let mut minted: Vec<String> = Vec::new();
    for (case, object) in &rows {
        // The single put mints it...
        let key = ingest(&emulator, "keyformdom", OBJECT_TYPE, object).await;
        assert!(
            is_base64_of_32_bytes(&key),
            "case {case:?}: expected a key of {KEY_LENGTH} characters, 43 of \
             [A-Za-z0-9+/] and one '=' pad, got {key:?} ({} characters)",
            key.chars().count()
        );
        assert!(
            !key.is_empty() && key.len() <= 255,
            "case {case:?}: the key must sit within the modelled 1..255 characters, \
             got {key:?}"
        );

        // ...and so does the batch, for the same object: one mint behind both ingests.
        let (status, body) = batch_put(
            &emulator,
            "keyformdom",
            vec![json!({ "Id": "same-object", "Object": object.to_string() })],
        )
        .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the batch to be served, got {status} {body:?}"
        );
        let batched = body
            .get("Successful")
            .and_then(Value::as_array)
            .and_then(|entries| entries.first().cloned())
            .unwrap_or_default();
        let batched_key = batched
            .get("ProfileObjectUniqueKey")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        assert!(
            is_base64_of_32_bytes(&batched_key),
            "case {case:?}: the batch must mint a key of the same form, got \
             {batched_key:?} in {body:?}"
        );
        assert_eq!(
            batched_key, key,
            "case {case:?}: the batch and the single put mint one key for one object"
        );

        assert!(
            !minted.contains(&key),
            "case {case:?}: each object has its own key, got {key:?} among {minted:?}"
        );
        minted.push(key);
    }

    // The keys a READ reports have the same form, so a client round-tripping one of them is
    // handed back what it was given.
    for (case, profile) in [
        ("+15550000001", "+15550000001"),
        ("+15550000007", "+15550000007"),
    ] {
        let (status, body) = emulator
            .search("keyformdom", json!({ "KeyName": "_phone", "Values": [profile] }), "")
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: expected the search to be served, got {status} {body:?}"
        );
        let profile_id = body
            .get("Items")
            .and_then(Value::as_array)
            .and_then(|items| items.first().cloned())
            .and_then(|item| item.get("ProfileId").and_then(Value::as_str).map(str::to_string))
            .unwrap_or_else(|| panic!("case {case:?}: no profile for {profile:?} in {body:?}"));
        let reported = listed_keys(&emulator, "keyformdom", &profile_id).await;
        assert!(
            !reported.is_empty(),
            "case {case:?}: expected the profile to report its objects, got {reported:?}"
        );
        for key in &reported {
            assert!(
                is_base64_of_32_bytes(key),
                "case {case:?}: a reported key must carry the minted form, got {key:?}"
            );
            assert!(
                minted.contains(key),
                "case {case:?}: a reported key must be one that was minted, got {key:?}"
            );
        }
    }
}

/// RULE 2: a read addressed at one profile resolves the `ProfileId` against the domain, so
/// an id the domain never minted is refused instead of answered with an empty page.
///
/// The table spans the forms a well-formed id takes, an id another domain minted, and an id
/// this domain did mint and no longer holds.
#[tokio::test]
async fn a_profile_id_the_domain_never_minted_is_refused_by_the_reads_addressed_at_one_profile() {
    let emulator = seeded("resolvedom").await;
    // A second domain, whose own profile is a well-formed id this domain never minted.
    emulator.create_domain("elsewheredom", 90).await;
    let elsewhere = emulator
        .create_profile("elsewheredom", json!({ "PhoneNumber": "+15551119999" }))
        .await;
    // A profile this domain minted and then deleted.
    let deleted = emulator
        .create_profile("resolvedom", json!({ "PhoneNumber": "+15551118888" }))
        .await;
    let (status, body) = emulator.delete_profile("resolvedom", &deleted).await;
    assert_eq!(
        status, 200,
        "expected the profile delete to be served, got {status} {body:?}"
    );

    // `ProfileId` is `uuid`, pattern `^[a-f0-9]{32}$` (`smithy_query(query="operation",
    // operation="ListProfileObjects")`), so every row below is well formed and differs only
    // in WHICH id it is.
    let rows: Vec<(&str, String)> = vec![
        ("an all-zero id", "0".repeat(32)),
        ("an all-f id", "f".repeat(32)),
        (
            "an id mixing digits and hexadecimal letters",
            "0a1b2c3d4e5f60718293a4b5c6d7e8f9".to_string(),
        ),
        ("an id of hexadecimal letters only", "abcdef".repeat(5) + "ab"),
        ("an id another domain minted", elsewhere.clone()),
        ("an id this domain no longer holds", deleted.clone()),
    ];

    for (case, profile_id) in &rows {
        let expected = format!("Profile {profile_id} is not found");
        let (status, body) = list_objects(&emulator, "resolvedom", profile_id).await;
        assert_eq!(
            (status, error_code(&body), error_message(&body)),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected 404 ResourceNotFoundException {expected:?} from the \
             object listing, got {status} {body:?}"
        );

        // The same absence, from the other read addressed at one profile of a domain: one
        // sentence for the class, whoever reports it.
        let (status, body) = list_calculated_attributes(&emulator, "resolvedom", profile_id).await;
        assert_eq!(
            (status, error_code(&body), error_message(&body)),
            (404, "ResourceNotFoundException", expected.as_str()),
            "case {case:?}: expected 404 ResourceNotFoundException {expected:?} from the \
             calculated-attribute listing, got {status} {body:?}"
        );
    }

    // A profile the domain DOES hold is served, whether or not it holds an object of the
    // type: the refusals above are about the id resolving to nothing, not about the listing
    // refusing every id.
    let empty = emulator
        .create_profile("resolvedom", json!({ "PhoneNumber": "+15551117777" }))
        .await;
    let (status, body) = list_objects(&emulator, "resolvedom", &empty).await;
    assert_eq!(
        (status, body.get("Items")),
        (200, Some(&json!([]))),
        "case \"a profile of the domain holding no object\": expected an empty page, \
         got {status} {body:?}"
    );

    let owner = emulator
        .create_profile("resolvedom", json!({ "PhoneNumber": "+15551116666" }))
        .await;
    let key = ingest(
        &emulator,
        "resolvedom",
        OBJECT_TYPE,
        &contact("r-1", json!({ "phone": "+15551116666" }), json!({})),
    )
    .await;
    assert_eq!(
        listed_keys(&emulator, "resolvedom", &owner).await,
        vec![key],
        "case \"a profile of the domain holding one object\": expected that object listed"
    );

    // The profile the other domain minted lists its own objects THERE, so what the refusal
    // above reports is the domain the id was looked up in.
    put_contact_type(&emulator, "elsewheredom", OBJECT_TYPE, true).await;
    let (status, body) = list_objects(&emulator, "elsewheredom", &elsewhere).await;
    assert_eq!(
        (status, body.get("Items")),
        (200, Some(&json!([]))),
        "case \"the other domain's own profile\": expected an empty page, got {status} {body:?}"
    );
}
