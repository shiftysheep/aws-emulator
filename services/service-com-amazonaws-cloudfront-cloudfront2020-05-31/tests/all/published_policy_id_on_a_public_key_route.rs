// SPDX-License-Identifier: CC0-1.0

//! An identifier AWS itself PUBLISHES for another kind of CloudFront resource, submitted where a
//! public key `Id` belongs, end to end over HTTP.
//!
//! RULE under test: **a route addressed by a resource identifier reports the identifier it cannot
//! READ only for a value that CLAIMS a namespace of the mint the addressed kind's own identifiers
//! are issued from which that kind does not own — a kind OTHER than the addressed one's namespace
//! letter over a body of the issued width — because no record of the
//! addressed
//! kind could ever have answered to such a value; every other value it cannot resolve is the
//! resource reported ABSENT, including an identifier of this service's other mint (the UUID its
//! key groups, policy kinds and key value stores are keyed by), which names that kind's record and
//! no resource of the addressed kind — a lookup that MISSES.** The
//! public key
//! routes model `AccessDenied` (403) and `NoSuchPublicKey` (404) and no argument error at all over
//! an `Id` that is a plain `string` `@httpLabel` with no `@pattern` and no `@length`
//! (`smithy_query(query="operation",operation="GetPublicKey,GetPublicKeyConfig,UpdatePublicKey,\
//! DeletePublicKey",model_path="services/service-com-amazonaws-cloudfront-cloudfront2020-05-31/\
//! smithy-model/com-amazonaws-cloudfront-cloudfront2020-05-31.json")`), so one code and one
//! status carry both conditions and the MESSAGE is the whole of what tells them apart.
//!
//! What this suite adds beside its siblings, which drive identifiers THIS ACCOUNT minted
//! ([`crate::uuid_form_identifier_names_another_kinds_record`],
//! [`crate::public_key_id_keyed_outside_the_entity_mint`]): the values here are the ones AWS
//! publishes for its MANAGED CACHE POLICIES — every entry of the catalogue this crate holds, each
//! one an identifier CloudFront issued that names a record in every account and that no call of
//! this one created. Each is read back through the cache policy's OWN reader in the same run, so
//! every row crosses a working identifier of another kind rather than a value written to look like
//! one, and then through all four operations addressed by a public key `Id`.
//!
//! The rows differ along what the rule generalises over: WHICH published policy the identifier
//! belongs to (the whole catalogue, so no row is the only evidence and the entries the sibling
//! suites cite are not the only ones covered), and — as the boundary either side — a value of the
//! public key's OWN issued form that was never minted and a value that only LOOKS like a published
//! policy's identifier, both of which are the store's to answer for like the published ones, and a
//! value written
//! exactly as another kind of the ENTITY mint has its identifier issued, which these routes report
//! they cannot read.
//!
//! Both sentences are fixed text, so no row may see its value echoed back, and the key this
//! account really holds is read back afterwards under the version its create handed out: these are
//! reporting calls and refused mutations, so none of them may change what a later caller sees.
//!
//! The wire harness, the create helpers and the catalogue are the crate's own, reused rather than
//! copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    ENTITY_ID_PREFIX, ISSUED_ENTITY_ID_LEN, MANAGED_CACHE_POLICIES, PUBLIC_KEY_ID_PREFIX,
};
use smithy_server_runtime::MultiServiceRouter;

use crate::cache_policy_lifecycle::get_policy as get_cache_policy;
use crate::distribution_lifecycle::{call, emulator, is_minted_uuid, Answer, API_VERSION};
use crate::public_key_delete::delete_key;
use crate::public_key_lifecycle::{create_key, get_key, pem, Key};

/// The sentence `NoSuchPublicKey` carries for an `Id` the account holds no key under, written out
/// here rather than read off the crate under test: the WORDING is what these rows are held to.
const NO_SUCH_PUBLIC_KEY: &str = "The specified CloudFront public key does not exist.";

/// The sentence a route reports an identifier it cannot READ with, written out for the same
/// reason.
const UNREADABLE_IDENTIFIER: &str = "Id format is invalid";

/// The caller reference and name the one key this suite stands up is created under.
const REFERENCE: &str = "published-policy-id-on-a-public-key-route";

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

/// RULE: see the module docs — every identifier AWS publishes for a managed cache policy is drawn
/// as a UUID, which claims no namespace of the mint a public key's own identifier is issued from,
/// so each of the four routes
/// addressed by a public
/// key `Id` carries it through to the key store and reports the key that is ABSENT, as it does for
/// a value of the public key's own issued form that was never minted; a value written exactly as
/// another kind of the entity mint has its identifier issued is the identifier these routes report
/// they cannot READ.
#[tokio::test]
async fn an_identifier_aws_publishes_for_another_kind_is_resolved_against_the_key_store() {
    let router = emulator();

    // The one key the account holds: the positive control, and the record every refusal below must
    // leave alone.
    let present = Key {
        case: "the one key the account holds".to_string(),
        caller_reference: REFERENCE.to_string(),
        name: REFERENCE.to_string(),
        encoded_key: pem(3, 'P'),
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

    assert!(
        !MANAGED_CACHE_POLICIES.is_empty(),
        "expected the catalogue of policies AWS publishes to hold entries"
    );

    // (case, the `Id` submitted, the sentence its characters earn) — every published policy of the
    // catalogue, then the boundary either side.
    let mut rows: Vec<(String, String, &str)> = Vec::new();
    for policy in MANAGED_CACHE_POLICIES {
        // Each published identifier really resolves through the cache policy's OWN reader, so the
        // row crosses a working identifier of another kind.
        let own = get_cache_policy(&router, policy.id).await;
        assert_eq!(
            own.status, 200,
            "case {name:?} at its own id ({id:?}): expected the cache policy's own reader to \
             resolve it, got {status} with {raw}",
            name = policy.name,
            id = policy.id,
            status = own.status,
            raw = own.raw
        );
        assert!(
            is_minted_uuid(policy.id),
            "case {name:?}: expected a published identifier of the UUID form, got {id:?}",
            name = policy.name,
            id = policy.id
        );
        rows.push((
            format!("the id AWS publishes for {}", policy.name),
            policy.id.to_string(),
            NO_SUCH_PUBLIC_KEY,
        ));
    }
    rows.push((
        "the public key's own issued form, never minted".to_string(),
        format!(
            "{PUBLIC_KEY_ID_PREFIX}{}",
            "4".repeat(ISSUED_ENTITY_ID_LEN - 1)
        ),
        NO_SUCH_PUBLIC_KEY,
    ));
    // The one other form these routes report they cannot read: another kind of the
    // ENTITY mint's own namespace letter over a body of the issued width, composed from the mint's
    // constants.
    rows.push((
        "another kind's entity identifier, the form the rule stops at".to_string(),
        format!("{ENTITY_ID_PREFIX}{}", "5".repeat(ISSUED_ENTITY_ID_LEN - 1)),
        UNREADABLE_IDENTIFIER,
    ));
    // The boundary of the published form: the first catalogue entry's identifier with its
    // separators removed, which is of neither form this service issues an identifier in.
    rows.push((
        "a published policy's id with its separators removed, of no issued form".to_string(),
        MANAGED_CACHE_POLICIES
            .first()
            .expect("the catalogue holds entries")
            .id
            .replace('-', ""),
        NO_SUCH_PUBLIC_KEY,
    ));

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
