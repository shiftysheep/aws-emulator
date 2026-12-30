// SPDX-License-Identifier: CC0-1.0

//! What a public key route answers an `Id` that is a WELL-FORMED identifier of a DIFFERENT
//! CloudFront resource kind, end to end over HTTP.
//!
//! RULE under test: the four operations addressed by a public key `Id` — `GetPublicKey`,
//! `GetPublicKeyConfig`, `UpdatePublicKey` and `DeletePublicKey` — take an `Id` that is a plain
//! `string` `@httpLabel` with no `@pattern` and no `@length` and model `AccessDenied` (403) and
//! `NoSuchPublicKey` (404) and no argument error at all
//! (`smithy_query(query="operation",operation="GetPublicKey,GetPublicKeyConfig,UpdatePublicKey,\
//! DeletePublicKey",model_path="services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/\
//! smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json")`), so ONE code and ONE status
//! cover two conditions and the MESSAGE is the whole of what tells them apart. These routes read
//! the NAMESPACE the submitted value CLAIMS within the mint a public key's own identifier is
//! issued from — a namespace letter over a body of the issued width — and, for a value that claims
//! none of it, the RECORD this account holds under it: a value
//! claiming a namespace this kind does not own was written as an identifier issued for another kind
//! of that mint and is the identifier the route reports it cannot READ, and so is a value this
//! account really HOLDS another kind's record under. An identifier CloudFront issued for a kind of
//! the service's OTHER mint — the 8-4-4-4-12 lowercase hex its key groups, its policy kinds and its
//! key value stores are keyed by — claims no namespace of the letter mint, so what says a public key
//! was never issued it is that it NAMES that kind's record: an identifier this service issued names
//! exactly one resource, whichever mint minted it. A value of that form no record of this account
//! answers to names nothing and is carried through to the KEY STORE, where the key is reported
//! ABSENT.
//!
//! The rows span what the rule generalises over — WHICH resource kind of that other mint the
//! submitted identifier was really issued for. Each is created through its OWN API in this run, so
//! every row carries a working identifier of another kind rather than a value written to look like
//! one: a key group, a cache policy, an origin request policy, a response headers policy and a key
//! value store. Beside them stand both controls of the boundary: a value written as a public key's
//! OWN identifier that was never minted, which the key store answers for as the key that is absent,
//! and
//! a value written under another kind's namespace LETTER of the mint a public key is issued from,
//! which is the identifier these routes report they cannot read on its form alone.
//!
//! Every row is driven through all four operations addressed by a public key `Id`, the sentences
//! are fixed text so no row may see its value echoed back, and afterwards every record this
//! account holds is read at its own identifier: these are reporting calls and refused mutations,
//! so none of them may change what a later caller sees.
//!
//! The wire harness and the create helpers are the crate's own, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    ENTITY_ID_PREFIX, ISSUED_ENTITY_ID_LEN, PUBLIC_KEY_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cache_policy_lifecycle::{
    create_policy as create_cache_policy, get_policy as get_cache_policy, Policy as CachePolicy,
};
use crate::distribution_lifecycle::{call, emulator, is_minted_uuid, Answer, API_VERSION};
use crate::key_group_lifecycle::{create_group, get_group, Group};
use crate::key_value_store_lifecycle::{
    create_key_value_store, describe_key_value_store, Create as KeyValueStore,
};
use crate::origin_request_policy_lifecycle::{
    create_policy as create_origin_request_policy, get_policy as get_origin_request_policy,
    Policy as OriginRequestPolicy,
};
use crate::public_key_delete::delete_key;
use crate::public_key_lifecycle::{create_key, get_key, pem, Key};
use crate::response_headers_policy_lifecycle::get_policy as get_headers_policy;
use crate::response_headers_policy_refusal_message::create_one as create_headers_policy;

/// The sentence `NoSuchPublicKey` carries for an `Id` the account holds no key under, written out
/// here rather than read off the crate under test: the WORDING is what these rows are held to.
const NO_SUCH_PUBLIC_KEY: &str = "The specified CloudFront public key does not exist.";

/// The sentence a route reports an identifier it cannot READ with, written out for the same
/// reason.
const UNREADABLE_IDENTIFIER: &str = "Id format is invalid";

/// The caller reference and name every record this suite stands up is created under.
const REFERENCE: &str = "public-key-cross-kind-identifier";

/// `GET /2020-05-31/public-key/{Id}/config` — the second reader of a stored key.
async fn get_key_config(router: &MultiServiceRouter, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/public-key/{id}/config"),
        None,
        None,
    )
    .await
}

/// `PUT /2020-05-31/public-key/{Id}/config` with the `PublicKeyConfig` document `body`, under the
/// version token `if_match`.
async fn update_key(router: &MultiServiceRouter, id: &str, body: &str, if_match: &str) -> Answer {
    call(
        router,
        "PUT",
        &format!("/{API_VERSION}/public-key/{id}/config"),
        Some(body),
        Some(if_match),
    )
    .await
}

/// Assert one refusal: HTTP 404, the one modelled not-found code, the sentence `expected`, and
/// that nothing of the submitted value is echoed back.
fn assert_refusal(answer: &Answer, case: &str, expected: &str, id: &str) {
    assert_eq!(
        answer.status, 404,
        "case {case}: expected HTTP 404, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "NoSuchPublicKey",
        "case {case}: expected NoSuchPublicKey, got {}",
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case}: expected {expected:?}, got {message:?}"
    );
    assert!(
        !message.contains(id),
        "case {case}: both sentences are fixed text, so the refusal must not echo {id:?}, got \
         {message:?}"
    );
}

/// RULE: an identifier CloudFront issued for a kind of this service's UUID mint names that kind's
/// record and no public key, so every operation addressed by a public key `Id` reports the
/// identifier it cannot READ for one this account really holds such a record under — whichever kind
/// of that mint it was issued for — while a value of that form no record answers to is the key
/// store's to answer for, and a value claiming another
/// kind's namespace of the mint a public key IS issued from is the identifier the route reports it
/// cannot READ on its form alone.
#[tokio::test]
async fn an_identifier_of_another_kind_is_not_an_identifier_a_public_key_route_can_read() {
    let router = emulator();

    // The one key the account holds: the positive control, and the record every refusal below must
    // leave alone.
    let present = Key {
        case: "the one key the account holds".to_string(),
        caller_reference: REFERENCE.to_string(),
        name: REFERENCE.to_string(),
        encoded_key: pem(2, 'X'),
        comment: Some("the key every refusal below must leave alone".to_string()),
    };
    let created = create_key(&router, &present.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreatePublicKey, got {} with {}",
        created.status, created.raw
    );
    let stored = created.root().text_at("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();
    let document = Key {
        comment: Some("never stored".to_string()),
        ..present
    }
    .xml();

    // The positive control the recorded case pins beside the refusal: the key's own id resolves,
    // and the read reports that same id.
    let control = get_key(&router, &stored).await;
    assert_eq!(
        control.status, 200,
        "case the key's own id: expected HTTP 200, got {} with {}",
        control.status, control.raw
    );
    assert_eq!(
        control.root().find_text("Id").unwrap_or_default(),
        stored,
        "case the key's own id: expected the read to report {stored:?}, got {}",
        control.raw
    );

    // One record of every kind of the UUID mint this account can create, each through its own API.
    let group_answer = create_group(
        &router,
        &Group {
            case: "the key group this account holds".to_string(),
            name: REFERENCE.to_string(),
            items: vec![stored.clone()],
            comment: None,
        }
        .xml(),
    )
    .await;
    assert_eq!(
        group_answer.status, 201,
        "expected HTTP 201 from CreateKeyGroup, got {} with {}",
        group_answer.status, group_answer.raw
    );
    let group_id = group_answer
        .root()
        .text_at("Id")
        .unwrap_or_default()
        .to_string();

    let cache_answer = create_cache_policy(
        &router,
        &CachePolicy {
            case: "the cache policy this account holds",
            name: format!("{REFERENCE}-cache"),
            comment: None,
            min_ttl: 1,
            default_ttl: None,
            max_ttl: None,
            parameters: None,
        }
        .xml(),
    )
    .await;
    assert_eq!(
        cache_answer.status, 201,
        "expected HTTP 201 from CreateCachePolicy, got {} with {}",
        cache_answer.status, cache_answer.raw
    );
    let cache_policy_id = cache_answer
        .root()
        .find_text("Id")
        .unwrap_or_default()
        .to_string();

    let origin_request_answer = create_origin_request_policy(
        &router,
        &OriginRequestPolicy {
            case: "the origin request policy this account holds",
            name: format!("{REFERENCE}-origin-request"),
            ..OriginRequestPolicy::default()
        }
        .xml(),
    )
    .await;
    assert_eq!(
        origin_request_answer.status, 201,
        "expected HTTP 201 from CreateOriginRequestPolicy, got {} with {}",
        origin_request_answer.status, origin_request_answer.raw
    );
    let origin_request_policy_id = origin_request_answer
        .root()
        .find_text("Id")
        .unwrap_or_default()
        .to_string();

    let (headers_policy_id, _) = create_headers_policy(&router, &format!("{REFERENCE}-headers")).await;

    let store_name = format!("{REFERENCE}-store");
    let store_answer = create_key_value_store(
        &router,
        &KeyValueStore {
            case: "the key value store this account holds",
            name: store_name.clone(),
            comment: None,
            tags: Vec::new(),
        }
        .xml(),
    )
    .await;
    assert_eq!(
        store_answer.status, 201,
        "expected HTTP 201 from CreateKeyValueStore, got {} with {}",
        store_answer.status, store_answer.raw
    );
    let store_id = store_answer
        .root()
        .find_text("Id")
        .unwrap_or_default()
        .to_string();

    // Each identifier really resolves through its OWN kind's reader, and each really is drawn from
    // the UUID mint — so the rows below cross working identifiers of other kinds rather than values
    // written to look like one.
    for (kind, id, resolved) in [
        (
            "the key group",
            group_id.as_str(),
            get_group(&router, &group_id).await.status,
        ),
        (
            "the cache policy",
            cache_policy_id.as_str(),
            get_cache_policy(&router, &cache_policy_id).await.status,
        ),
        (
            "the origin request policy",
            origin_request_policy_id.as_str(),
            get_origin_request_policy(&router, &origin_request_policy_id)
                .await
                .status,
        ),
        (
            "the response headers policy",
            headers_policy_id.as_str(),
            get_headers_policy(&router, &headers_policy_id).await.status,
        ),
        (
            "the key value store",
            store_id.as_str(),
            describe_key_value_store(&router, &store_name).await.status,
        ),
    ] {
        assert_eq!(
            resolved, 200,
            "case {kind} at its own identifier ({id:?}): expected its own reader to resolve it, \
             got {resolved}"
        );
        assert!(
            is_minted_uuid(id),
            "case {kind}: expected an identifier drawn from the UUID mint, got {id:?}"
        );
    }

    // (case, the `Id` submitted, the sentence the one code carries for it).
    let rows: Vec<(String, String, &str)> = vec![
        (
            "a key group id this account really holds".to_string(),
            group_id.clone(),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a cache policy id this account really holds".to_string(),
            cache_policy_id.clone(),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "an origin request policy id this account really holds".to_string(),
            origin_request_policy_id.clone(),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a response headers policy id this account really holds".to_string(),
            headers_policy_id.clone(),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a key value store id this account really holds".to_string(),
            store_id.clone(),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a UUID of that same mint's form nobody was ever issued".to_string(),
            "6f1d0b4c-85ab-4a7e-9c2f-0d3e5a7b1c28".to_string(),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a public key's own issued form, never minted".to_string(),
            format!(
                "{PUBLIC_KEY_ID_PREFIX}{}",
                "6".repeat(ISSUED_ENTITY_ID_LEN - 1)
            ),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a value written under another kind's namespace letter of the mint a key is issued \
             from"
                .to_string(),
            format!("{ENTITY_ID_PREFIX}{}", "6".repeat(ISSUED_ENTITY_ID_LEN - 1)),
            UNREADABLE_IDENTIFIER,
        ),
    ];

    for (case, id, expected) in &rows {
        assert_ne!(
            *id, stored,
            "case {case:?}: the value submitted must not be the id the account holds"
        );
        for (operation, answer) in [
            ("GetPublicKey", get_key(&router, id).await),
            ("GetPublicKeyConfig", get_key_config(&router, id).await),
            (
                "UpdatePublicKey",
                update_key(&router, id, &document, &etag).await,
            ),
            (
                "DeletePublicKey",
                delete_key(&router, id, Some(&etag)).await,
            ),
        ] {
            assert_refusal(
                &answer,
                &format!("{operation} with {case} ({id:?})"),
                expected,
                id,
            );
        }
    }

    // The controls: every record this account holds still answers at its own identifier, the key
    // under the version its create handed out — not one of those refusals changed what a later
    // caller sees.
    let still = get_key(&router, &stored).await;
    assert_eq!(
        still.status, 200,
        "case the held key after every refusal: expected HTTP 200, got {} with {}",
        still.status, still.raw
    );
    assert_eq!(
        still.header("etag"),
        etag,
        "case the held key after every refusal: expected the version its create handed out \
         ({etag:?}), got {:?}",
        still.header("etag")
    );
    for (kind, status) in [
        ("the key group", get_group(&router, &group_id).await.status),
        (
            "the cache policy",
            get_cache_policy(&router, &cache_policy_id).await.status,
        ),
        (
            "the origin request policy",
            get_origin_request_policy(&router, &origin_request_policy_id)
                .await
                .status,
        ),
        (
            "the response headers policy",
            get_headers_policy(&router, &headers_policy_id).await.status,
        ),
        (
            "the key value store",
            describe_key_value_store(&router, &store_name).await.status,
        ),
    ] {
        assert_eq!(
            status, 200,
            "case {kind} after every refusal: expected its own reader to still resolve it, got \
             {status}"
        );
    }
}
