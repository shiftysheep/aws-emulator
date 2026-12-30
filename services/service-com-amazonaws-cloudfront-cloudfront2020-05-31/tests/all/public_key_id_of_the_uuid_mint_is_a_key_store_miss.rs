// SPDX-License-Identifier: CC0-1.0

//! What a public key route answers an `Id` CloudFront issued from its OTHER mint — the UUID its
//! key groups and its policy kinds are keyed by — end to end over HTTP, and what the RECORD held
//! under such a value says about it.
//!
//! RULE under test: `GetPublicKey`, `GetPublicKeyConfig`, `UpdatePublicKey` and `DeletePublicKey`
//! address their key by an `Id` that is a plain `string` `@httpLabel` with no `@pattern` and no
//! `@length`, and model `AccessDenied` (403) and `NoSuchPublicKey` (404) and no argument error at
//! all (`smithy_query(query="operation",operation="GetPublicKey,GetPublicKeyConfig,\
//! UpdatePublicKey,DeletePublicKey",model_path="services/\
//! service-com-amazonaws-cloudfront-cloudfront2020-05-31/smithy-model/\
//! com-amazonaws-cloudfront-cloudfront2020-05-31.json")`), so ONE code and ONE status cover two
//! conditions and the MESSAGE is what tells them apart. Which sentence the code carries is settled
//! by the NAMESPACE the submitted VALUE claims within the mint a public key's own identifier is
//! issued from and, for a value that claims none of it, by the RECORD this account holds under it:
//! a
//! public key is
//! issued its identifier under a namespace letter of the entity mint over a body of the issued
//! width, so a value claiming a namespace of THAT mint a public key does not own is the identifier
//! the route reports it cannot READ, while a value of the UUID mint claims no namespace of it at
//! all — so what says whether a public key could have answered to it is whether another kind's
//! record of this account does: an
//! identifier issued for a key group or a policy NAMES that record and no public key, so the route
//! reports the identifier it cannot read, and a value of that form nobody holds a record under
//! names nothing, which is a lookup the key store answers by reporting the key ABSENT.
//!
//! The rows span what the rule generalises over:
//!
//! * the KIND of the UUID mint the submitted identifier was really issued for — a key group, a
//!   response headers policy and an origin request policy, each minted by its OWN create here and
//!   read back through its own reader, so every row carries a working identifier of another kind
//!   rather than a value written to look like one;
//! * the PROVENANCE of the value: an identifier this account's own create minted, and one of the
//!   same form nobody was ever issued;
//! * whether the record the value names STILL EXISTS: the key group is deleted half way and the
//!   identical value is submitted again, which is the rule read the other way — the sentence moves
//!   to the absent-key one, because the value now names no record of another kind at all;
//! * the CONTROLS either side of the boundary: a value written exactly as the entity mint issues
//!   an identifier for another kind, which stays the identifier the route cannot read on its form
//!   alone, and a value
//!   written as a public key's own identifier that was never minted, which is the key that is
//!   absent — the sentence every UUID row nobody holds a record under earns, and for the same
//!   reason: the store answers
//!   for it.
//!
//! Every row is driven through all four operations addressed by a public key `Id`. Both sentences
//! are fixed text, so no row may see its value echoed back, and the key the account really holds
//! is read back under the version its create handed out: these are reporting calls and refused
//! mutations, so none of them may change what a later caller sees.
//!
//! The wire harness and the create helpers are the crate's own, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    ENTITY_ID_PREFIX, ISSUED_ENTITY_ID_LEN, PUBLIC_KEY_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, is_minted_uuid, Answer, API_VERSION};
use crate::key_group_lifecycle::{create_group, get_group, Group};
use crate::origin_request_policy_lifecycle::{
    create_policy as create_origin_request_policy, get_policy as get_origin_request_policy, Policy,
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
const REFERENCE: &str = "public-key-id-of-the-uuid-mint";

/// `GET /2020-05-31/public-key/{Id}/config` — the second reader of the one stored record.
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

/// `DELETE /2020-05-31/key-group/{Id}` under the version token `if_match` — how this account stops
/// holding the record one of the submitted values names.
async fn delete_group(router: &MultiServiceRouter, id: &str, if_match: &str) -> Answer {
    call(
        router,
        "DELETE",
        &format!("/{API_VERSION}/key-group/{id}"),
        None,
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

/// RULE: an identifier of the UUID mint submitted where a public key `Id` belongs claims no
/// namespace of the mint a public key's own identifier is issued from, so nothing in the way it is
/// WRITTEN says which kind could have answered to it and what settles the sentence is the RECORD:
/// a value this account really holds a key group or a policy under NAMES that record — an
/// identifier this service issued names exactly one — so no public key was ever issued it and the
/// route reports the identifier it cannot READ, while a value of that form no record of this
/// account answers to is carried through to the key store and the key is reported ABSENT. A value
/// written as the ENTITY mint
/// issues an identifier for
/// another kind is the identifier the route cannot read on its FORM alone; a value written as a
/// public key's OWN
/// identifier is the key store's to answer for.
#[tokio::test]
async fn an_identifier_of_the_uuid_mint_is_read_against_the_records_it_names() {
    let router = emulator();

    // The one key the account holds: the positive control, and the record every refusal below must
    // leave alone.
    let present = Key {
        case: "the one key the account holds".to_string(),
        caller_reference: REFERENCE.to_string(),
        name: REFERENCE.to_string(),
        encoded_key: pem(4, 'M'),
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

    // The positive control the issue this suite answers pins beside the refusal: the key's own id
    // resolves, and reports itself.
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

    // A key group over that key, a response headers policy and an origin request policy: three
    // kinds of the UUID mint, each created through its OWN surface.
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
    let group_etag = group_answer.header("etag").to_string();
    assert_ne!(
        group_id, stored,
        "the two mints issue different identifiers, so the group's id must not be the key's"
    );

    let (headers_policy_id, _) = create_headers_policy(&router, REFERENCE).await;

    let origin_request_answer = create_origin_request_policy(
        &router,
        &Policy {
            case: "the origin request policy this account holds",
            name: format!("{REFERENCE}-origin-request"),
            ..Policy::default()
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
        .text_at("Id")
        .unwrap_or_default()
        .to_string();

    // Each of the three really resolves through its OWN kind's reader, so the rows below cross
    // working identifiers rather than invented values — and each really is of the UUID mint.
    for (kind, id, answer) in [
        (
            "the key group",
            group_id.as_str(),
            get_group(&router, &group_id).await,
        ),
        (
            "the response headers policy",
            headers_policy_id.as_str(),
            get_headers_policy(&router, &headers_policy_id).await,
        ),
        (
            "the origin request policy",
            origin_request_policy_id.as_str(),
            get_origin_request_policy(&router, &origin_request_policy_id).await,
        ),
    ] {
        assert_eq!(
            answer.status, 200,
            "case {kind} at its own id ({id:?}): expected its own reader to resolve it, got {} \
             with {}",
            answer.status, answer.raw
        );
        assert!(
            is_minted_uuid(id),
            "case {kind}: expected an id drawn from the UUID mint, got {id:?}"
        );
    }

    // (case, the `Id` submitted, the sentence it earns while this account holds the key group, and
    // the sentence it earns once the account holds no key group under it).
    let rows: Vec<(String, String, &str, &str)> = vec![
        (
            "a key group id this account really holds".to_string(),
            group_id.clone(),
            UNREADABLE_IDENTIFIER,
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a response headers policy id this account really holds".to_string(),
            headers_policy_id.clone(),
            UNREADABLE_IDENTIFIER,
            UNREADABLE_IDENTIFIER,
        ),
        (
            "an origin request policy id this account really holds".to_string(),
            origin_request_policy_id.clone(),
            UNREADABLE_IDENTIFIER,
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a UUID of that same mint's form nobody was ever issued".to_string(),
            "2b7f4a16-91c8-4d0e-9a35-61f0c2d4e8b7".to_string(),
            NO_SUCH_PUBLIC_KEY,
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a value written as the entity mint issues another kind's identifier".to_string(),
            format!("{ENTITY_ID_PREFIX}{}", "5".repeat(ISSUED_ENTITY_ID_LEN - 1)),
            UNREADABLE_IDENTIFIER,
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a value written as a public key's own identifier, never minted".to_string(),
            format!(
                "{PUBLIC_KEY_ID_PREFIX}{}",
                "5".repeat(ISSUED_ENTITY_ID_LEN - 1)
            ),
            NO_SUCH_PUBLIC_KEY,
            NO_SUCH_PUBLIC_KEY,
        ),
    ];

    for (case, id, expected, _) in &rows {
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
                &format!("{operation} with {case} ({id:?}), while the other mint's records stand"),
                expected,
                id,
            );
        }
    }

    // The account stops holding the key group, and the identical values are submitted again: the
    // group's id is now a value of that mint's form NOBODY holds a record under, so the key store
    // answers for it and reports the key ABSENT — which is the rule read the other way, since what
    // decides the sentence for a value of this mint is the record it names.
    let removed = delete_group(&router, &group_id, &group_etag).await;
    assert_eq!(
        removed.status, 204,
        "expected HTTP 204 from DeleteKeyGroup, got {} with {}",
        removed.status, removed.raw
    );
    assert_eq!(
        get_group(&router, &group_id).await.status,
        404,
        "case the deleted key group: expected its own reader to stop resolving it"
    );
    for (case, id, _, expected) in &rows {
        for (operation, answer) in [
            ("GetPublicKey", get_key(&router, id).await),
            ("GetPublicKeyConfig", get_key_config(&router, id).await),
        ] {
            assert_refusal(
                &answer,
                &format!("{operation} with {case} ({id:?}), once the key group is gone"),
                expected,
                id,
            );
        }
    }

    // The control: the key the account really holds still answers at its own id, under the version
    // its create handed out.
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
}
