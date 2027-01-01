// SPDX-License-Identifier: CC0-1.0

//! WHEN the private key a `CreateSAMLProvider` carries is read, end to end over the awsQuery
//! wire.
//!
//! RULE under test: the key is read among the request's own arguments, BEFORE the account's held
//! names are consulted — so a create carrying key material IAM will not take is answered on the
//! key ("the private key must be a .pem file that uses AES-GCM or AES-CBC encryption algorithm
//! to decrypt SAML assertions", `CreateSAMLProvider$AddPrivateKey`, refused 400 `InvalidInput`
//! with the one fixed sentence) whether or not the account already holds the name the request
//! asks for, and only a create whose key IS one reaches the name-uniqueness decision
//! (`EntityAlreadyExistsException`, 409). A caller is told about what it sent rather than pushed
//! to pick another name for a name it has not successfully used, and a refused create leaves no
//! provider behind — which the read of the ARN it would have minted reports.
//!
//! WHAT a private key is, and the character class the member is held to, are the other two
//! readings of the same member, each with its own suite
//! (`tests/all/saml_private_key_form.rs`, `tests/all/published_member_expressions.rs`); this one
//! is about the ORDER the readings happen in, which neither of those can show.
//!
//! The rows differ along what the rule generalises over: whether the name is held, how many
//! times the refused create is repeated, and which of the two answers the request earns. The key
//! every row sends is the one generator of a key in the published form this crate has
//! (`tests/all/saml_private_key_form.rs`), and the awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, param};
use crate::saml_private_key_form::a_private_key;
use crate::saml_providers::{MetadataForm, expected_arn, metadata_document};
use crate::user_lifecycle::{call, element, error_code, router};

/// The error code IAM answers an invalid input PARAMETER with (`InvalidInputException`'s
/// `awsQueryError`, HTTP 400).
const INVALID_INPUT_CODE: &str = "InvalidInput";

/// The code a create for a name the account already holds carries
/// (`EntityAlreadyExistsException`, HTTP 409) — the answer this suite shows the key refusal
/// comes BEFORE.
const ALREADY_EXISTS_CODE: &str = "EntityAlreadyExists";

/// The code a read of a provider the account does not hold carries.
const NO_SUCH_ENTITY_CODE: &str = "NoSuchEntity";

/// The whole sentence IAM refuses a value that is not a private key with, written out here
/// rather than read from the implementation's constant, because what this suite pins is the
/// text on the WIRE.
const INVALID_PRIVATE_KEY: &str = "Invalid private key.";

/// A value inside the member's published character class and published length, and no private
/// key: the PEM framing is intact and the body is not base64, so the request reaches the
/// operation's own reading of the member rather than the input-validation plane.
fn not_a_private_key() -> String {
    "-----BEGIN PRIVATE KEY-----\nnot a base64 body\n-----END PRIVATE KEY-----\n".to_string()
}

/// One `CreateSAMLProvider` call carrying `name` and `key`.
async fn create(router: &MultiServiceRouter, name: &str, key: &str) -> (u16, String) {
    let params = vec![
        param("Name", name),
        param(
            "SAMLMetadataDocument",
            &metadata_document(
                MetadataForm::Entity,
                "https://private-key-order.example.com/saml",
                None,
            ),
        ),
        param("AddPrivateKey", key),
    ];
    call(router, "CreateSAMLProvider", &borrowed(&params)).await
}

/// Assert `body` is the refusal of the KEY: the modelled invalid-input code and IAM's one
/// sentence for a value that is not a private key.
fn assert_refused_on_the_key(case: &str, status: u16, body: &str) {
    assert_eq!(
        status, 400,
        "case {case:?}: expected HTTP 400 on the key, got {status}: {body}"
    );
    assert_eq!(
        error_code(body),
        INVALID_INPUT_CODE,
        "case {case:?}: expected {INVALID_INPUT_CODE}, got {body}"
    );
    assert_eq!(
        element(body, "Message"),
        INVALID_PRIVATE_KEY,
        "case {case:?}: expected {INVALID_PRIVATE_KEY:?}, got {body}"
    );
}

/// RULE: a create whose key IAM will not take is answered on the key every time while the name
/// is free, and nothing is created — so the second attempt is answered exactly as the first and
/// never as a name collision.
#[tokio::test]
async fn a_repeated_create_is_answered_on_the_key_while_the_name_is_free() {
    let router = router();
    let name = "KeyBeforeFreeName";

    for attempt in ["the first attempt", "the second attempt", "the third attempt"] {
        let (status, body) = create(&router, name, &not_a_private_key()).await;
        assert_refused_on_the_key(attempt, status, &body);
    }

    // Nothing was created: the read of the ARN the create would have minted answers the
    // entity-absent refusal.
    let (status, body) = call(
        &router,
        "GetSAMLProvider",
        &[("SAMLProviderArn", &expected_arn(name))],
    )
    .await;
    assert_eq!(
        status, 404,
        "a refused create must leave no provider to read, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        NO_SUCH_ENTITY_CODE,
        "expected {NO_SUCH_ENTITY_CODE} from the read, got {body}"
    );
}

/// RULE, the other side: once the account DOES hold the name, a create whose key is not one is
/// still answered on the key, and a create whose key is one is answered on the name — so the two
/// readings are ordered rather than one masking the other.
#[tokio::test]
async fn the_key_is_read_before_the_name_uniqueness_decision() {
    let router = router();
    let name = "KeyBeforeHeldName";

    let (status, body) = create(&router, name, &a_private_key()).await;
    assert_eq!(
        status, 200,
        "the fixture provider must be created, got {status}: {body}"
    );

    let (status, body) = create(&router, name, &not_a_private_key()).await;
    assert_refused_on_the_key("a held name with a key IAM will not take", status, &body);

    let (status, body) = create(&router, name, &a_private_key()).await;
    assert_eq!(
        status, 409,
        "a create whose key IS one must reach the name-uniqueness decision, got {status}: {body}"
    );
    assert_eq!(
        error_code(&body),
        ALREADY_EXISTS_CODE,
        "expected {ALREADY_EXISTS_CODE} once the key is a private key, got {body}"
    );
    assert_eq!(
        element(&body, "Message"),
        format!("Provider with name {name} already exists."),
        "expected the collision to name the provider the request asked for, got {body}"
    );
}
