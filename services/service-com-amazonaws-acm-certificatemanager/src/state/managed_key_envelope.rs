// SPDX-License-Identifier: CC0-1.0

//! The Amazon Web Services managed key this service keeps a certificate's PRIVATE KEY
//! encrypted under, and what the account's event history says about the call that encrypted
//! it.
//!
//! # The rule this module implements
//!
//! A caller that hands this service private key material — the `PrivateKey` an import
//! carries, which "must be unencrypted" on the wire (`ImportCertificate` doc) — hands over a
//! secret this service then HOLDS. It is not held in the clear: the account has one Amazon
//! Web Services managed key for this service, the key its predefined alias
//! ([`ACM_MANAGED_KEY_ALIAS`]) names, and the material a caller imports is encrypted under
//! THAT key, under an encryption context naming the certificate it belongs to
//! ([`CERTIFICATE_ARN_CONTEXT_KEY`]). So:
//!
//! * the key is the account's own, created the first time something asks for it — "if you
//!   specify a predefined Amazon Web Services alias (an Amazon Web Services alias with no key
//!   ID), KMS associates the alias with an Amazon Web Services managed key"
//!   (`smithy_query(query="doc",shape="DescribeKeyRequest",member="KeyId",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`)
//!   — and taking custody of imported material is such an ask, so the key exists from the
//!   first import whether or not anything described the alias first;
//! * EVERY import is encrypted under it, a reimport included: the material a reimport brings
//!   replaces the material the record held, so the replacement is encrypted exactly as the
//!   first one was;
//! * the encryption context names the CERTIFICATE, which is what binds one certificate's key
//!   material to it: material sealed for one certificate cannot be opened by presenting
//!   another's context. It is the same entry the grant a service presenting that certificate
//!   holds on this key is constrained by, so a key owner reads one name for one certificate
//!   across the grant and the calls made under it.
//!
//! What this service's own record holds afterwards is the SEALED copy
//! ([`EncryptedPrivateKey`]) — only that key opens it, and only under that context. The
//! DECRYPTED copy a handshake is run with belongs to the service that PRESENTS the
//! certificate, which holds its own standing permission on this very key for it
//! (`::service_common::acm_certificate_key_material`), so neither copy is a second record of
//! the other's fact.
//!
//! # Where the encryption happens
//!
//! In the KEY SERVICE's own store, over the shared engine: the material is sealed under the
//! named key's own material, so the sealed copy is one that service's `Decrypt` opens. What
//! a key admits is that service's own judgement, made per call — a key whose key state
//! admits no cryptographic operation seals nothing for as long as it stays that way. An
//! engine carrying no key service seals nothing, and the import it was asked for is served
//! exactly as it would be otherwise: the custody record is an aid to the account's auditor,
//! never part of this operation's answer.
//!
//! # What the account's event history says about these calls
//!
//! The call is not one a client made, and it is not one this service made on a client's
//! behalf either: the client asked this service to HOLD a certificate, and the encryption
//! that custody consists of is this service's own doing — it is performed for a resource of
//! the account rather than as part of answering a request, and a reimport years later is the
//! same call. CloudTrail records such a call with the SERVICE as the identity: `eventSource`
//! `kms.amazonaws.com` and `eventName` the KMS operation for the service that was CALLED,
//! and a `userIdentity` that is the service principal alone — no credential, no ARN and no
//! account id — which is how a key owner tells a use of their key by the service itself from
//! one a principal of the account asked for
//! ([`::service_common::on_behalf_of_calls::record_by_service_principal`]). The record names
//! the key in its `Resources`, so a lookup by that key reports it, and carries the encryption
//! context the call was made under, so a key owner can tell which certificate each use of
//! their key was for. No record carries key material: the plaintext of a cryptographic
//! operation reaches no record, and neither does its ciphertext. Recording is best effort,
//! like every recorder in this tree.
//!
//! LOCKING: the key service's store is taken with no guard of this service's store held, and
//! this service's own store is then taken on its own for the one write — the order every
//! other caller of that store keeps.

use ::std::collections::HashMap;
use ::std::time::SystemTime;

use ::service_com_amazonaws_kms_trentservice::state as kms_store;
use ::service_common::management_events::AuditedResource;
use ::service_common::on_behalf_of_calls::{record_by_service_principal, ServicePrincipalApiCall};

use super::*;

/// The predefined alias of the Amazon Web Services managed key this service's material is
/// encrypted under.
///
/// `alias/aws/<service-name>` is the form of such an alias — "you can recognize Amazon Web
/// Services aliases because their names have the format aws/<service-name>"
/// (`smithy_query(query="doc",shape="ListAliases",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`)
/// — and the segment naming this service is the [`SIGNING_NAME`] its own endpoint and ARNs
/// carry.
pub const ACM_MANAGED_KEY_ALIAS: &str = "alias/aws/acm";

/// The encryption-context key the CERTIFICATE whose material is being encrypted is named
/// under.
///
/// The entry that says WHICH certificate is what binds that certificate's key material to
/// it, and it is the same entry the grant a service presenting the certificate holds on this
/// key is constrained by
/// (`service_com_amazonaws_apigateway_backplanecontrolservice::state` states the grant side
/// of it), so the grant and the calls made under it name one certificate.
pub const CERTIFICATE_ARN_CONTEXT_KEY: &str = "aws:acm:arn";

/// The KMS operation that encrypts material under a key, as KMS's model names it.
const ENCRYPT_OPERATION: &str = "Encrypt";

/// The `eventSource` of the service these calls are made TO, in CloudTrail's
/// `<endpoint-prefix>.amazonaws.com` form.
const KMS_EVENT_SOURCE: &str = "kms.amazonaws.com";

/// The resource type an event's `Resources` names a KMS key under, in the
/// `AWS::<service>::<resource>` form CloudTrail reports — the type the key service's own
/// records name a key by
/// (`service_com_amazonaws_kms_trentservice::service::acted_on_keys`).
const KMS_KEY_RESOURCE_TYPE: &str = "AWS::KMS::Key";

/// Whether a cryptographic operation on a KMS key only REPORTS the key: it changes nothing
/// the account holds, which is what CloudTrail records as the event's `readOnly` — the same
/// reading the key service makes of its own cryptographic operations.
const A_KEY_CALL_IS_READ_ONLY: bool = true;

/// The encryption algorithm the call is made under: "the default value, SYMMETRIC_DEFAULT,
/// is the algorithm used for symmetric encryption KMS keys"
/// (`smithy_query(query="doc",shape="EncryptRequest",member="EncryptionAlgorithm",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`),
/// and an Amazon Web Services managed key is a symmetric encryption key.
const ENCRYPTION_ALGORITHM: &str = "SYMMETRIC_DEFAULT";

/// The most material one call encrypts: the modelled bound on what a KMS encryption takes
/// (`PlaintextType`, `@length(1..4096)`). Every private key this service admits is a key
/// document well inside it; material past it is held unencrypted by nobody — nothing is
/// sealed and no call is reported for it.
const MAX_ENCRYPTED_BYTES: usize = 4096;

/// The private key of ONE certificate, as this service holds it: encrypted under the
/// account's Amazon Web Services managed key for this service.
///
/// It names the material rather than holding it: what is kept is the SEALED copy, which only
/// that key opens, and only under the encryption context it was sealed under.
#[derive(Clone)]
pub struct EncryptedPrivateKey {
    /// The ARN of the KMS key the material was encrypted under, as the key service reports
    /// that key.
    pub key_arn: String,
    /// The certificate the material belongs to: the value of the
    /// [`CERTIFICATE_ARN_CONTEXT_KEY`] entry the sealed copy authenticates, which an open has
    /// to present again.
    pub certificate_arn: String,
    /// The Region the key lives in, which is where the call was made and the Region the
    /// record of it is filed in.
    pub region: String,
    /// The sealed copy of the private key.
    sealed: Vec<u8>,
}

impl ::std::fmt::Debug for EncryptedPrivateKey {
    /// The sealed copy is rendered as its LENGTH: nothing reads key material, sealed or not,
    /// out of a debug line.
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("EncryptedPrivateKey")
            .field("key_arn", &self.key_arn)
            .field("certificate_arn", &self.certificate_arn)
            .field("region", &self.region)
            .field("sealed_bytes", &self.sealed.len())
            .finish()
    }
}

impl EncryptedPrivateKey {
    /// How many bytes the sealed copy carries, which is what a reader of this record can learn
    /// about it without the key that opens it.
    #[must_use]
    pub fn sealed_len(&self) -> usize {
        self.sealed.len()
    }
}

/// The encryption context a call on this account's managed key is made under for the
/// certificate `certificate_arn` (see the module docs).
#[must_use]
pub fn encryption_context(certificate_arn: &str) -> HashMap<String, String> {
    HashMap::from([(
        CERTIFICATE_ARN_CONTEXT_KEY.to_string(),
        certificate_arn.to_string(),
    )])
}

impl ComAmazonawsAcmCertificatemanagerState {
    /// Keep `encrypted` as the private key the certificate `certificate_arn` holds, and
    /// answer whether it was kept.
    ///
    /// Keeps nothing for a certificate this store no longer holds: the material belongs to a
    /// STORED certificate, so there is nothing to hold it on otherwise.
    pub fn keep_encrypted_private_key(
        &mut self,
        certificate_arn: &str,
        encrypted: EncryptedPrivateKey,
    ) -> bool {
        let Some(certificate) = self.certificates.get_mut(certificate_arn) else {
            return false;
        };
        certificate.encrypted_private_key = Some(encrypted);
        true
    }
}

/// Take custody of the private key `private_key_pem` the import of `certificate_arn` carried:
/// encrypt it under the account's managed key for this service, hold the sealed copy on that
/// certificate's record, and report the call in the account's event history as one this
/// service made as itself.
///
/// Called with this service's own store RELEASED, which is the lock order the key service's
/// store is reached under everywhere. Nothing is held — and nothing is reported — for an
/// engine carrying no key service, for a key that admits no cryptographic operation, and for
/// a certificate this store no longer holds by the time the sealed copy is written (see the
/// module docs).
pub fn hold_imported_private_key<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    store: &::engine::ServiceState<ComAmazonawsAcmCertificatemanagerState>,
    region: &str,
    certificate_arn: &str,
    private_key_pem: &[u8],
    now: SystemTime,
) {
    let Some(encrypted) = encrypted_private_key(engine, region, certificate_arn, private_key_pem)
    else {
        return;
    };
    if !store
        .lock()
        .keep_encrypted_private_key(certificate_arn, encrypted.clone())
    {
        return;
    }
    record_encrypted(engine, &encrypted, now);
}

/// The private key `private_key_pem` of `certificate_arn`, encrypted under the account's
/// managed key for this service in `region`.
///
/// The one place this service encrypts a caller's material, so every plane an import arrives
/// on asks the same thing of the same key under the same encryption context.
///
/// What is encrypted is the key DOCUMENT the PEM frames — the DER a reader of the key decodes
/// from — rather than its framing, so one key is one plaintext whichever line endings or
/// label spacing the request carried. A body that frames no key document is encrypted by
/// nothing: such a request is refused before it reaches here, so this is the belt on it.
fn encrypted_private_key<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    region: &str,
    certificate_arn: &str,
    private_key_pem: &[u8],
) -> Option<EncryptedPrivateKey> {
    let material = key_document(private_key_pem)?;
    if material.is_empty() || material.len() > MAX_ENCRYPTED_BYTES {
        return None;
    }
    let keys = kms_store::service_state(engine)?;
    let context = encryption_context(certificate_arn);
    // The guard on the key service's store is BOUND to this block, so it is released before
    // anything is kept or recorded with what was sealed under it.
    let (key_arn, sealed) = {
        let mut store = keys.lock();
        let key = store.associate_predefined_aws_alias(region, ACM_MANAGED_KEY_ALIAS)?;
        // What a key admits is the key service's own judgement: a key that is not a symmetric
        // encryption key encrypts no material under an encryption context, and one whose key
        // state admits no cryptographic operation admits none of these either.
        if !key.is_symmetric_encryption() || !key.is_usable() {
            return None;
        }
        (
            key.arn.clone(),
            kms_store::seal(key, &material, Some(&context))?,
        )
    };
    Some(EncryptedPrivateKey {
        key_arn,
        certificate_arn: certificate_arn.to_string(),
        region: region.to_string(),
        sealed,
    })
}

/// The DER key document the PEM body `private_key_pem` frames, or `None` for a body that
/// frames none.
fn key_document(private_key_pem: &[u8]) -> Option<Vec<u8>> {
    let text = ::std::str::from_utf8(private_key_pem).ok()?;
    let (_label, document) = ::pkcs8::SecretDocument::from_pem(text).ok()?;
    Some(document.as_bytes().to_vec())
}

/// Record the encryption `encrypted` came from in the account's event history, as a call
/// this service made as its own service principal (see the module docs).
fn record_encrypted<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    encrypted: &EncryptedPrivateKey,
    now: SystemTime,
) {
    // The ARN of the alias the call named, built by the key service's own builder so the two
    // cannot spell one alias differently.
    let alias_arn = kms_store::alias_arn(&encrypted.region, ACM_MANAGED_KEY_ALIAS);
    record_by_service_principal(
        engine,
        ServicePrincipalApiCall {
            event_name: ENCRYPT_OPERATION.to_string(),
            event_source: KMS_EVENT_SOURCE.to_string(),
            principal: crate::service::management_events::EVENT_SOURCE.to_string(),
            aws_region: encrypted.region.clone(),
            read_only: A_KEY_CALL_IS_READ_ONLY,
            request_parameters: ::serde_json::json!({
                // The key is named the way this service addresses it: by the predefined
                // ALIAS, which is the identifier that resolves to the account's managed key
                // whatever key id that key was minted with — so the record reports the
                // identifier the call carried rather than one it did not.
                "keyId": alias_arn,
                "encryptionAlgorithm": ENCRYPTION_ALGORITHM,
                "encryptionContext": {
                    CERTIFICATE_ARN_CONTEXT_KEY: encrypted.certificate_arn,
                },
            }),
            // The answer is a ciphertext of key material, which no record carries.
            response_elements: None,
            // The KEY the call acted on, which this service resolved the alias to before it
            // made the call: a lookup by that key reports this record, and the key is the one
            // resource such a call acts on — the alias is how the key was ADDRESSED, which is
            // what the parameters above say, and not a second resource the material was
            // encrypted under.
            resources: vec![AuditedResource::new(
                KMS_KEY_RESOURCE_TYPE,
                &encrypted.key_arn,
            )],
            // Only a call the key service SERVED is recorded here.
            answered_as: None,
        },
        now,
    );
}

#[cfg(test)]
mod tests {
    use ::service_com_amazonaws_acmpca_acmprivateca::state::encode_pem;

    use super::*;

    /// The PEM label a private key document is framed under (RFC 7468 section 10), which is
    /// the framing `ImportCertificate` takes material in.
    const PRIVATE_KEY_PEM_LABEL: &str = "PRIVATE KEY";

    /// The key algorithms the rows below mint material under: the elliptic curves and the RSA
    /// size a third-party certificate is brought in under, so the rule is exercised across key
    /// families and sizes rather than one — the `KeyAlgorithm` members this emulator mints
    /// (`crate::ops::types::KEY_ALGORITHM_VALUES`).
    const MINTED_KEY_ALGORITHMS: &[&str] = &["EC_prime256v1", "EC_secp384r1", "RSA_2048"];

    /// One private key of `key_algorithm`, framed as an import carries it, beside the key
    /// document that framing holds.
    fn minted_key(key_algorithm: &str) -> (String, Vec<u8>) {
        let pair = LeafKeyPair::generate(key_algorithm)
            .unwrap_or_else(|| panic!("case {key_algorithm:?}: the provider mints this pair"));
        let document = pair.private_key().pkcs8_der().to_vec();
        (
            encode_pem(PRIVATE_KEY_PEM_LABEL, &document),
            document,
        )
    }

    /// RULE: the private key a caller hands this service is held encrypted under the account's
    /// Amazon Web Services managed key for this service, bound to the certificate it belongs to
    /// — so the sealed copy opens under THAT key under THAT certificate's encryption context,
    /// and under nothing else.
    ///
    /// The rows differ along the key family and size of the material, and each is checked by
    /// opening the sealed copy through the key service's own reader rather than through
    /// anything this module wrote.
    #[test]
    fn an_imported_key_is_sealed_under_the_managed_key_and_bound_to_its_certificate() {
        let region = "us-west-2";
        let engine = ::engine::InMemoryEngine::new();
        for key_algorithm in MINTED_KEY_ALGORITHMS {
            let case = *key_algorithm;
            let arn = certificate_arn(region, &format!("sealed-{case}"));
            let (pem, document) = minted_key(case);
            let encrypted = encrypted_private_key(&engine, region, &arn, pem.as_bytes())
                .unwrap_or_else(|| panic!("case {case:?}: the material must be sealed"));
            assert_eq!(
                encrypted.certificate_arn, arn,
                "case {case:?}: expected the sealed copy to name {arn}, got {encrypted:?}"
            );

            // The key it was sealed under is the account's managed key for this service: the
            // key the predefined alias names, read back out of the key service's own store.
            let keys = kms_store::service_state(&engine)
                .unwrap_or_else(|| panic!("case {case:?}: the engine carries the key store"));
            let store = keys.lock();
            let alias = store
                .alias(region, ACM_MANAGED_KEY_ALIAS)
                .unwrap_or_else(|| panic!("case {case:?}: the predefined alias names a key"));
            let kms_store::KeyRef::Found(key) = store.resolve(region, &alias.target_key_id) else {
                panic!("case {case:?}: the alias must resolve to a key of this endpoint");
            };
            assert_eq!(
                (key.arn.as_str(), key.key_manager.as_str()),
                (encrypted.key_arn.as_str(), kms_store::KEY_MANAGER_AWS),
                "case {case:?}: expected the Amazon Web Services managed key {}, got {key:?}",
                encrypted.key_arn
            );

            // It opens under that key under this certificate's own context, and yields the key
            // document the caller handed over.
            let envelope = kms_store::parse_envelope(&encrypted.sealed)
                .unwrap_or_else(|| panic!("case {case:?}: the sealed copy is an envelope"));
            let opened = kms_store::unseal(key, &envelope, Some(&encryption_context(&arn)))
                .unwrap_or_else(|| {
                    panic!("case {case:?}: the sealed copy opens under its own context")
                });
            assert_eq!(
                opened.plaintext, document,
                "case {case:?}: expected the imported key document back, got {} bytes",
                opened.plaintext.len()
            );

            // And under ANOTHER certificate's context it opens for nobody: the context binds
            // the material to the one certificate it belongs to.
            let foreign = encryption_context(&certificate_arn(region, "another-certificate"));
            let opened = kms_store::unseal(key, &envelope, Some(&foreign));
            assert!(
                opened.is_none(),
                "case {case:?}: material bound to one certificate must not open under another's \
                 context"
            );
        }
    }

    /// RULE, the other half: a body that frames no key document seals nothing, so no custody
    /// record and no call is reported for material this service never took.
    #[test]
    fn material_that_frames_no_key_document_seals_nothing() {
        let region = "eu-west-1";
        let engine = ::engine::InMemoryEngine::new();
        let arn = certificate_arn(region, "no-material");
        for (case, body) in [
            ("an empty body", String::new()),
            ("text that is not PEM at all", "not a private key".to_string()),
            (
                "a PEM body framing something else",
                encode_pem("CERTIFICATE", b"not a key document"),
            ),
        ] {
            let sealed = encrypted_private_key(&engine, region, &arn, body.as_bytes());
            assert!(
                sealed.is_none(),
                "case {case:?}: nothing must be sealed, got {sealed:?}"
            );
        }
    }
}
