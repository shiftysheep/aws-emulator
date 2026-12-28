// SPDX-License-Identifier: CC0-1.0

//! WHICH alphabet the identifiers IAM mints for a SAML provider are drawn from, and what
//! those identifiers are — and are not — a function of, end to end over the awsQuery wire.
//!
//! Every assertion drives a `MultiServiceRouter` holding this service over one shared
//! `InMemoryEngine`, exactly as the production router does, so what is under test is the
//! HTTP behaviour (status, XML members) of providers that were PERSISTED by
//! `CreateSAMLProvider`, never a handler called directly. The awsQuery harness is the one
//! `tests/all/user_lifecycle.rs` owns and the other suites in this crate share.
//!
//! The rule under test: an identifier member whose name says the value is a UUID carries a
//! uuid, so where the member's type admits no `-` the value is that uuid's 32 hex digits in
//! upper case and nothing else — `GetSAMLProvider$SAMLProviderUUID` targets
//! `privateKeyIdType` (len 22..64, pattern `^[A-Z0-9]+$`, `smithy_query(query="shape",
//! shape="privateKeyIdType")`), so its value parses back into a 128-bit uuid. An identifier
//! of that same type whose member names it only a unique identifier
//! (`SAMLPrivateKey$KeyId`) is OPAQUE and is drawn from the whole alphabet the type
//! publishes. Either way the identifier is MINTED, so it is a function of nothing the caller
//! sent: two providers created from one byte-identical metadata document hold two different
//! identifiers, and replacing a provider's document leaves its identifier where it was.
//!
//! Each suite is a TABLE whose rows differ along what the rule generalises over — the
//! provider's name and its alphabet, how the metadata document is spelled, the issuer it
//! names, whether it states an expiration, whether a private key was uploaded (so both id
//! families of the type are covered), and whether two rows share one document.

use smithy_server_runtime::MultiServiceRouter;

use crate::role_lifecycle::{borrowed, param};
use crate::saml_providers::{MetadataForm, assert_private_key_id_shape, metadata_document};
use crate::user_lifecycle::{call, element, elements, router};

/// The sixteen characters a uuid's digits are spelled in, uppercase: the subset of
/// `privateKeyIdType`'s `^[A-Z0-9]+$` a value that IS a uuid is confined to, and the one an
/// identifier the type leaves opaque is not.
const UPPERCASE_HEX_ALPHABET: &str = "0123456789ABCDEF";

/// How many characters a provider's `SAMLProviderUUID` carries: the 32 hex digits of a
/// uuid's 128 bits, once the four separators `privateKeyIdType`'s `^[A-Z0-9]+$` admits none
/// of are dropped, which sits inside that type's len 22..64.
const PROVIDER_UUID_CHARACTERS: usize = 32;

/// A private key body a create may upload: "the private key must be a .pem file"
/// (`CreateSAMLProvider$AddPrivateKey`), whose pattern admits this ASCII body.
fn private_key_body() -> String {
    format!(
        "-----BEGIN PRIVATE KEY----- {} -----END PRIVATE KEY-----",
        "QUJDREVGR0hJSktMTU5PUFFSU1RVVldYWVph".repeat(8)
    )
}

/// One provider a row creates.
struct MintedIdCase {
    /// `Name` — pattern `^[\w._-]+$` (`CreateSAMLProvider$Name`).
    name: &'static str,
    /// How the row's metadata document is spelled.
    form: MetadataForm,
    /// The issuer the document names in `entityID`.
    entity_id: &'static str,
    /// The document's `validUntil`, when it states one.
    valid_until: Option<&'static str>,
    /// Whether the create uploads a private key, which mints a `KeyId` of the same type.
    private_key: bool,
}

impl MintedIdCase {
    fn document(&self) -> String {
        metadata_document(self.form, self.entity_id, self.valid_until)
    }

    fn params(&self) -> Vec<(String, String)> {
        let mut params = vec![
            param("Name", self.name),
            param("SAMLMetadataDocument", &self.document()),
        ];
        if self.private_key {
            params.push(param("AddPrivateKey", &private_key_body()));
        }
        params
    }
}

/// The table: providers whose names, document spellings, issuers, expirations and uploaded
/// keys all differ — and, in the last two rows, two providers whose documents are
/// byte-identical under different names, so no row's identifier can be explained by the
/// inputs it shares with another row.
fn minted_id_cases() -> Vec<MintedIdCase> {
    vec![
        MintedIdCase {
            name: "MintedPlain",
            form: MetadataForm::Entity,
            entity_id: "https://plain.example.com/saml",
            valid_until: None,
            private_key: false,
        },
        MintedIdCase {
            name: "minted.with_punctuation-9",
            form: MetadataForm::PrefixedEntity,
            entity_id: "urn:example:idp:prefixed",
            valid_until: Some("2034-04-04T04:04:04Z"),
            private_key: true,
        },
        MintedIdCase {
            name: "MINTED_GROUP",
            form: MetadataForm::EntityGroup,
            entity_id: "https://group.example.org/metadata",
            valid_until: Some("2035-05-05T05:05:05Z"),
            private_key: true,
        },
        MintedIdCase {
            name: "SharedDocumentFirst",
            form: MetadataForm::Entity,
            entity_id: "https://shared.example.net/idp",
            valid_until: None,
            private_key: false,
        },
        MintedIdCase {
            name: "SharedDocumentSecond",
            form: MetadataForm::Entity,
            entity_id: "https://shared.example.net/idp",
            valid_until: None,
            private_key: false,
        },
    ]
}

/// Create one fixture provider, answering the ARN the create reported.
async fn create_provider(router: &MultiServiceRouter, case: &MintedIdCase) -> String {
    let params = case.params();
    let (status, body) = call(router, "CreateSAMLProvider", &borrowed(&params)).await;
    assert_eq!(
        status, 200,
        "case {:?}: the fixture provider must be created, got {status}: {body}",
        case.name
    );
    element(&body, "SAMLProviderArn")
}

/// Read one provider back through `GetSAMLProvider`.
async fn read_provider(router: &MultiServiceRouter, case: &str, arn: &str) -> String {
    let (status, body) = call(router, "GetSAMLProvider", &[("SAMLProviderArn", arn)]).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from GetSAMLProvider, got {status}: {body}"
    );
    body
}

/// Assert `value` is drawn from an alphabet WIDER than the hexadecimal one: it carries at
/// least one character that alphabet does not contain, which is what an id the model leaves
/// OPAQUE — one whose member does not name it a uuid — is minted over.
fn assert_not_spelled_as_a_uuid(case: &str, member: &str, value: &str) {
    assert!(
        value
            .chars()
            .any(|spelled| !UPPERCASE_HEX_ALPHABET.contains(spelled)),
        "case {case:?}: {member} names no uuid, so it must be minted over the whole alphabet \
         privateKeyIdType allows rather than the {UPPERCASE_HEX_ALPHABET:?} of a uuid, got \
         {value:?}"
    );
}

/// Assert `value` IS a uuid, written the only way `privateKeyIdType` admits: the 32 hex
/// digits of 128 bits in upper case, which parse back into that `u128` and write out again
/// as exactly the reported value.
fn assert_spelled_as_a_uuid(case: &str, member: &str, value: &str) {
    assert_eq!(
        value.len(),
        PROVIDER_UUID_CHARACTERS,
        "case {case:?}: {member} must carry the {PROVIDER_UUID_CHARACTERS} digits of a uuid, \
         got {} in {value:?}",
        value.len()
    );
    assert!(
        value
            .chars()
            .all(|spelled| UPPERCASE_HEX_ALPHABET.contains(spelled)),
        "case {case:?}: {member} is a uuid, so every character must be one of \
         {UPPERCASE_HEX_ALPHABET:?}, got {value:?}"
    );
    // A client that stores the identifier as a uuid parses it back into a 128-bit value and
    // writes it out again; the round trip must land on exactly the value the service
    // reported.
    let parsed = u128::from_str_radix(value, 16);
    let Ok(bits) = parsed else {
        panic!(
            "case {case:?}: {member} must parse as the 128 bits of a uuid, got {value:?} \
             ({parsed:?})"
        );
    };
    let written = format!("{bits:032X}");
    assert_eq!(
        written, value,
        "case {case:?}: {member} must survive a round trip through a 128-bit uuid, got \
         {written:?} back from {value:?}"
    );
}

// ---------------------------------------------------------------------------
// The alphabet a minted identifier is drawn from
// ---------------------------------------------------------------------------

/// RULE: every identifier the service mints for `privateKeyIdType` sits inside that type's
/// length and alphabet; the member NAMED a uuid carries one (32 hex digits that parse back
/// into 128 bits), the member named only a unique identifier is opaque and drawn from the
/// type's whole alphabet; each is its own, and each belongs to the provider rather than to
/// the call that reports it.
#[tokio::test]
async fn a_minted_saml_identifier_is_spelled_as_the_family_its_member_names() {
    let router = router();
    // Every identifier this suite observes, named by the row and member it came from, so a
    // collision between two of them names both sides.
    let mut minted: Vec<(String, String)> = Vec::new();

    for case in minted_id_cases() {
        let arn = create_provider(&router, &case).await;
        let read = read_provider(&router, case.name, &arn).await;

        let uuid = element(&read, "SAMLProviderUUID");
        assert_private_key_id_shape(case.name, "SAMLProviderUUID", &uuid);
        assert_spelled_as_a_uuid(case.name, "SAMLProviderUUID", &uuid);
        minted.push((format!("{}/SAMLProviderUUID", case.name), uuid.clone()));

        let key_ids = elements(&read, "KeyId");
        assert_eq!(
            key_ids.len(),
            usize::from(case.private_key),
            "case {:?}: expected {} private key entries, got {key_ids:?}",
            case.name,
            usize::from(case.private_key)
        );
        for key_id in &key_ids {
            assert_private_key_id_shape(case.name, "KeyId", key_id);
            assert_not_spelled_as_a_uuid(case.name, "KeyId", key_id);
            minted.push((format!("{}/KeyId", case.name), key_id.clone()));
        }

        // The identifier is the provider's, not the read's.
        let again = read_provider(&router, case.name, &arn).await;
        let reread = element(&again, "SAMLProviderUUID");
        assert_eq!(
            reread, uuid,
            "case {:?}: two reads must report one SAMLProviderUUID, got {reread:?} after \
             {uuid:?}",
            case.name
        );
        assert_eq!(
            elements(&again, "KeyId"),
            key_ids,
            "case {:?}: two reads must report the same KeyId, got {key_ids:?} first",
            case.name
        );
    }

    for (position, (member, value)) in minted.iter().enumerate() {
        for (other_member, other) in minted.iter().skip(position + 1) {
            assert_ne!(
                value, other,
                "case {member:?} against {other_member:?}: every minted id must be its own"
            );
        }
    }
}

// ---------------------------------------------------------------------------
// What a minted identifier is NOT a function of
// ---------------------------------------------------------------------------

/// RULE, continued: the identifier is minted, so it is a function of nothing the caller
/// sent. Two providers created from one byte-identical metadata document — the content a
/// digest would be taken over — hold two different identifiers.
#[tokio::test]
async fn two_providers_sharing_one_metadata_document_hold_different_identifiers() {
    let router = router();

    for case in minted_id_cases() {
        let document = case.document();
        let first_arn = create_provider(&router, &case).await;
        // The same document under a different name: a digest over the document would make
        // these two providers one identity.
        let copy_name = format!("{}_Copy", case.name);
        let copy_params = vec![
            param("Name", &copy_name),
            param("SAMLMetadataDocument", &document),
        ];
        let (status, created) = call(&router, "CreateSAMLProvider", &borrowed(&copy_params)).await;
        assert_eq!(
            status, 200,
            "case {copy_name:?}: the second provider must be created, got {status}: {created}"
        );
        let copy_arn = element(&created, "SAMLProviderArn");

        let first_body = read_provider(&router, case.name, &first_arn).await;
        let copy_body = read_provider(&router, &copy_name, &copy_arn).await;
        let first = element(&first_body, "SAMLProviderUUID");
        let copy = element(&copy_body, "SAMLProviderUUID");
        assert_ne!(
            first, copy,
            "case {:?} against {copy_name:?}: two providers holding one document must hold \
             two identifiers, got {first:?} twice",
            case.name
        );
    }
}

/// RULE, continued: the identifier is the provider's for as long as the provider exists, so
/// REPLACING the metadata document a digest would have been taken over leaves it where it
/// was.
#[tokio::test]
async fn replacing_a_providers_metadata_document_leaves_its_identifier_where_it_was() {
    let router = router();

    for case in minted_id_cases() {
        let arn = create_provider(&router, &case).await;
        let before_body = read_provider(&router, case.name, &arn).await;
        let before = element(&before_body, "SAMLProviderUUID");

        // A replacement document differing in every part a digest could be taken over: its
        // spelling, its issuer and its expiration.
        let replacement = metadata_document(
            MetadataForm::EntityGroup,
            "https://replaced.example.com/saml",
            Some("2036-06-06T06:06:06Z"),
        );
        let update_params = vec![
            param("SAMLProviderArn", &arn),
            param("SAMLMetadataDocument", &replacement),
        ];
        let (status, updated) =
            call(&router, "UpdateSAMLProvider", &borrowed(&update_params)).await;
        assert_eq!(
            status, 200,
            "case {:?}: the update must be served, got {status}: {updated}",
            case.name
        );

        let read = read_provider(&router, case.name, &arn).await;
        let document = element(&read, "SAMLMetadataDocument");
        assert_eq!(
            document, replacement,
            "case {:?}: the update must replace the stored document, got {document:?}",
            case.name
        );
        let after = element(&read, "SAMLProviderUUID");
        assert_eq!(
            after, before,
            "case {:?}: a replaced document must leave the SAMLProviderUUID where it was, \
             got {after:?} after {before:?}",
            case.name
        );
    }
}
