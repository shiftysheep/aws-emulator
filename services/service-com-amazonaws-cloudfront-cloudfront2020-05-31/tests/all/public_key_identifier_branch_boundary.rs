// SPDX-License-Identifier: CC0-1.0

//! WHERE the boundary between the two sentences the one public key not-found code carries lies,
//! end to end over HTTP.
//!
//! RULE under test: `GetPublicKey`, `GetPublicKeyConfig`, `UpdatePublicKey` and `DeletePublicKey`
//! model one 404 code for an `Id` they cannot resolve — `NoSuchPublicKey`, beside `AccessDenied`,
//! and no argument error at all
//! (`smithy_query(query="operation",operation="GetPublicKey,GetPublicKeyConfig,UpdatePublicKey,\
//! DeletePublicKey",model_path="services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/\
//! smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json")` reports exactly those, over
//! an `Id` that is a plain `string` `@httpLabel` with NO `@pattern` and NO `@length`) — so one
//! code and one status carry two sentences and the MESSAGE is the whole of what tells them apart.
//! An identifier CloudFront issued is written in the form of the kind it was issued for, so the
//! identifier a route reports it cannot READ is the answer to a value written in a form a public
//! key is issued none of: a namespace of this service's letter mint a public key does not own —
//! another kind's namespace letter, at any width, or the public key's own letter over a body of a
//! width no identifier is issued at — and to a value this account really HOLDS another kind's
//! record under, whichever mint that kind's identifiers are drawn from. Every other value is
//! carried through to the store, under a letter no kind
//! of this service issues an identifier under at any width and the UUID the kinds keyed outside
//! that letter mint carry their identifier in while this account holds no record under it
//! included, and the key the account holds
//! none under is the key reported ABSENT. WHICH identifier of a form this kind IS issued in was
//! ever issued is a property of the STORE.
//!
//! What this suite adds to the sibling tables
//! ([`crate::public_key_identifier_form_decides_the_sentence`],
//! [`crate::public_key_id_form_boundary`]) is the boundary itself, read over ONE value whose
//! characters never change while the records this account holds of another kind do: the id of a
//! key group is drawn as a UUID, which claims no namespace of the letter mint a key is issued
//! from — so what settles the sentence is the RECORD. While this
//! account really holds that group the value names it and earns the identifier the route cannot
//! read; once the group is deleted the identical value earns the key that is ABSENT. A value
//! written as
//! another kind of the letter mint issues its identifiers earns the identifier the route cannot
//! read in both states, because its own characters settle it just as surely.
//!
//! The rows of the absent half span what the rule generalises over — how a value that could have
//! been issued as a public key's and names no record can be written: the public key's own
//! namespace letter over a body at the issued width, a letter no kind of this service issues an
//! identifier under at two widths, the
//! stored id recased, a hyphenated name, a namespace label over an opaque body, and a bare digit.
//! Beside them the widths that could never have been issued under this kind's own letter — one
//! character short of it, one past it and none at all — earn the identifier the route cannot read.
//! Each is driven through all four operations addressed by a public key `Id`, and the key the
//! account really holds is read back afterwards: these are reporting calls and refused mutations,
//! so none of them may change what a later caller sees.
//!
//! The wire harness and the create helpers are the crate's own, reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    ENTITY_ID_PREFIX, ISSUED_ENTITY_ID_LEN, MANAGED_CACHE_POLICIES, PUBLIC_KEY_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{call, emulator, Answer, API_VERSION};
use crate::key_group_lifecycle::{create_group, get_group, Group};
use crate::public_key_delete::delete_key;
use crate::public_key_lifecycle::{create_key, get_key, pem, Key};

/// The sentence `NoSuchPublicKey` carries for an `Id` the account holds no key under, written out
/// here rather than read off the crate under test: the WORDING is what these rows are held to.
const NO_SUCH_PUBLIC_KEY: &str = "The specified CloudFront public key does not exist.";

/// The sentence a route reports an identifier it cannot READ with, written out for the same
/// reason.
const UNREADABLE_IDENTIFIER: &str = "Id format is invalid";

/// The caller reference and name every record this suite stands up is created under.
const REFERENCE: &str = "public-key-branch-boundary";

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

/// `DELETE /2020-05-31/key-group/{Id}` under the version token `if_match` — how the account stops
/// holding the record the crossed id names.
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

/// The key this account holds and the document a refused update submits.
struct Held {
    id: String,
    etag: String,
    document: String,
}

/// Address `id` through every operation addressed by a public key `Id`.
async fn address(router: &MultiServiceRouter, id: &str, held: &Held) -> Vec<(&'static str, Answer)> {
    vec![
        ("GetPublicKey", get_key(router, id).await),
        ("GetPublicKeyConfig", get_key_config(router, id).await),
        (
            "UpdatePublicKey",
            update_key(router, id, &held.document, &held.etag).await,
        ),
        (
            "DeletePublicKey",
            delete_key(router, id, Some(&held.etag)).await,
        ),
    ]
}

/// Assert `answer` is the one 404 code under `expected`, echoing nothing of `id`.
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

/// Upload the one key this account holds.
async fn hold(router: &MultiServiceRouter) -> Held {
    let key = Key {
        case: "the one key the account holds".to_string(),
        caller_reference: REFERENCE.to_string(),
        name: REFERENCE.to_string(),
        encoded_key: pem(3, 'B'),
        comment: Some("the key every refusal below must leave alone".to_string()),
    };
    let created = create_key(router, &key.xml()).await;
    assert_eq!(
        created.status, 201,
        "expected HTTP 201 from CreatePublicKey, got {} with {}",
        created.status, created.raw
    );
    let id = created.root().text_at("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();
    Held {
        id,
        etag,
        document: Key {
            comment: Some("never stored".to_string()),
            ..key
        }
        .xml(),
    }
}

/// Read the key back at its own id, under the version its create handed out: the control that
/// every refusal answered a value rather than a store this suite broke.
async fn assert_key_survives(router: &MultiServiceRouter, held: &Held, stage: &str) {
    let read = get_key(router, &held.id).await;
    assert_eq!(
        read.status, 200,
        "case the held key {stage}: expected HTTP 200 from GetPublicKey, got {} with {}",
        read.status, read.raw
    );
    assert_eq!(
        read.root().text_at("Id"),
        Some(held.id.as_str()),
        "case the held key {stage}: expected the read to answer at {:?}, got {}",
        held.id,
        read.raw
    );
    assert_eq!(
        read.header("etag"),
        held.etag,
        "case the held key {stage}: expected the version its create handed out ({:?}), got {:?}",
        held.etag,
        read.header("etag")
    );
}

/// RULE: a value that could have been issued as a public key's and that this account holds no
/// record under is the key reported ABSENT on all four routes — under this kind's own letter at
/// the issued width, and under any letter of no namespace of this mint at any width — while a
/// value under this kind's own letter at a width no identifier is issued at could never have been
/// issued and is the identifier the route reports it cannot read.
#[tokio::test]
async fn a_value_naming_no_record_is_the_key_that_is_absent() {
    let router = emulator();
    let held = hold(&router).await;
    let body_width = held
        .id
        .strip_prefix(PUBLIC_KEY_ID_PREFIX)
        .unwrap_or_else(|| panic!("a minted public key id carries its namespace letter: {:?}", held.id))
        .chars()
        .count();
    assert!(
        body_width > 2,
        "expected a minted id with a body to measure, got {:?}",
        held.id
    );

    // (case, the `Id` submitted, the sentence the one code carries for it) — every way a value
    // that names nothing can be written. The
    // widths are read off the id this account's own create minted rather than written out here.
    let rows: Vec<(String, String, &str)> = vec![
        (
            "this kind's letter over a body of the issued width, never minted".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width)),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "this kind's letter over a body one character short of the issued width".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width - 1)),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "this kind's letter over a body one character past the issued width".to_string(),
            format!("{PUBLIC_KEY_ID_PREFIX}{}", "A".repeat(body_width + 1)),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "this kind's letter with no body at all".to_string(),
            PUBLIC_KEY_ID_PREFIX.to_string(),
            UNREADABLE_IDENTIFIER,
        ),
        (
            "a letter no kind of this service issues an identifier under, at the issued width"
                .to_string(),
            format!("W{}", "7".repeat(body_width)),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "that same letter over a body far wider than the issued width".to_string(),
            format!("W{}", "7".repeat(body_width * 3)),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "the held id in lower case".to_string(),
            held.id.to_lowercase(),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a hyphenated name, as a caller names a resource of its own".to_string(),
            format!("{REFERENCE}-absent"),
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a namespace label over an opaque body nobody was issued".to_string(),
            "dt_2YS1aQb41Kc3CZi8YRi7qcwG4Xb".to_string(),
            NO_SUCH_PUBLIC_KEY,
        ),
        ("a bare digit".to_string(), "8".to_string(), NO_SUCH_PUBLIC_KEY),
    ];

    for (case, id, expected) in &rows {
        assert_ne!(
            *id, held.id,
            "case {case:?}: the value submitted must not be the id the account holds"
        );
        for (operation, answer) in address(&router, id, &held).await {
            assert_refusal(
                &answer,
                &format!("{operation} with {case} ({id:?})"),
                expected,
                id,
            );
        }
    }

    assert_key_survives(&router, &held, "after every refusal").await;
}

/// RULE, read over values whose characters never change while the records this account holds of
/// another kind do: WHICH sentence the one not-found code carries is settled by the submitted
/// VALUE and by the record this account really HOLDS under it. A key group's id is drawn as the
/// UUID this service's other mint keys its records by, which claims no namespace of the letter
/// mint, so while this account HOLDS that group the value names that group and the route reports
/// the identifier it cannot read; once the group is deleted the identical value names no record of
/// any kind and is the key reported ABSENT. The identifier AWS PUBLISHES for a managed cache
/// policy is of that same form and is a record this account holds none of, so it is the absent key
/// in both states;
/// a value written exactly as another kind of this service's letter mint issues its
/// identifiers is the identifier the route cannot read in both states, its own characters settling
/// it.
#[tokio::test]
async fn the_sentence_follows_the_value_rather_than_another_mints_record() {
    let router = emulator();
    let held = hold(&router).await;

    // A value written exactly as the kinds of this service's shared-form family issue their
    // identifiers — that namespace letter over a body of the issued width — composed from the
    // mint's own constants rather than written out. No record of any kind is ever created under
    // it: what rules a public key out is the form alone.
    let another_kinds_form =
        format!("{ENTITY_ID_PREFIX}{}", "3".repeat(ISSUED_ENTITY_ID_LEN - 1));
    // The identifier AWS publishes for a managed cache policy, taken from the crate's own catalog
    // rather than written out: it names that policy in every account, and it is drawn as a UUID,
    // the form that claims no namespace of the mint a public key is issued from.
    let published = MANAGED_CACHE_POLICIES
        .first()
        .expect("the catalog of policies AWS publishes")
        .id;

    // A key group over that key: its id is a UUID, the form the kinds keyed outside the letter
    // mint have their identifiers issued in, which claims no namespace of that mint at all.
    let created_group = create_group(
        &router,
        &Group {
            case: "the key group this account holds".to_string(),
            name: REFERENCE.to_string(),
            items: vec![held.id.clone()],
            comment: None,
        }
        .xml(),
    )
    .await;
    assert_eq!(
        created_group.status, 201,
        "expected HTTP 201 from CreateKeyGroup, got {} with {}",
        created_group.status, created_group.raw
    );
    let crossed = created_group
        .root()
        .text_at("Id")
        .unwrap_or_default()
        .to_string();
    let group_etag = created_group.header("etag").to_string();
    let resolved = get_group(&router, &crossed).await;
    assert_eq!(
        resolved.status, 200,
        "case the key group at its own id ({crossed:?}): expected its own reader to resolve it, \
         got {} with {}",
        resolved.status, resolved.raw
    );

    // (case, the `Id` submitted, the sentence it earns while this account HOLDS the key group,
    // the sentence it earns once the account holds no record under it)
    let rows: Vec<(&str, &str, &str, &str)> = vec![
        (
            "the id of a key group of this account",
            crossed.as_str(),
            UNREADABLE_IDENTIFIER,
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "the id of a policy AWS publishes",
            published,
            NO_SUCH_PUBLIC_KEY,
            NO_SUCH_PUBLIC_KEY,
        ),
        (
            "a value written as another kind of this service's mint issues its identifiers",
            another_kinds_form.as_str(),
            UNREADABLE_IDENTIFIER,
            UNREADABLE_IDENTIFIER,
        ),
    ];

    for (case, id, expected, _) in &rows {
        for (operation, answer) in address(&router, id, &held).await {
            assert_refusal(
                &answer,
                &format!("{operation} with {case} ({id:?}), while the key group is held"),
                expected,
                id,
            );
        }
    }

    let removed = delete_group(&router, &crossed, &group_etag).await;
    assert_eq!(
        removed.status, 204,
        "expected HTTP 204 from DeleteKeyGroup, got {} with {}",
        removed.status, removed.raw
    );
    assert_eq!(
        get_group(&router, &crossed).await.status,
        404,
        "case the deleted key group: expected its own reader to stop resolving it"
    );

    // The identical values, now naming no record of any kind: each earns the sentence its own
    // characters and the records this account holds leave it with — the key group's id among them,
    // which names nothing once the group is gone and is the key store's to answer for.
    for (case, id, _, expected) in &rows {
        for (operation, answer) in address(&router, id, &held).await {
            assert_refusal(
                &answer,
                &format!("{operation} with {case} ({id:?}), once the key group is gone"),
                expected,
                id,
            );
        }
    }

    assert_key_survives(&router, &held, "after both halves of the boundary").await;
}
