// SPDX-License-Identifier: CC0-1.0

//! The certificates ANOTHER Amazon Web Services service puts in this account on the account's
//! behalf, and the one seam it issues and releases them through.
//!
//! Some certificates of an account are not requested by a `RequestCertificate` call at all: a
//! service that manages ingress for a workload of the account obtains one itself, for a
//! hostname IT publishes the workload at, and reports only its ARN — and the account is told
//! to read "the current state of a resource" from "the corresponding Amazon Web Services
//! service (Elastic Load Balancing, Amazon EC2, or Amazon Web Services Certificate Manager)".
//! So the resource such an ARN names has to be a certificate THIS service holds:
//! `DescribeCertificate` is what answers for it, and a second copy kept by the managing
//! service would be a resource no reader of this store can see.
//!
//! This is therefore the writer seam such a service goes through, exactly as
//! [`super::private_ca`] is the path a private request's material is signed through: the id,
//! the ARN, the subject, the key pair, the validity window and the material itself are derived
//! HERE, by the service that owns certificates, so a managed certificate differs from a
//! requested one only in who asked for it and in what proves the hostname.
//!
//! WHAT PROVES IT. A public request waits on evidence the ACCOUNT publishes for a name the
//! public DNS delegates to it, which is why a request for a name the PROVIDER operates fails
//! ([`super::domain_is_provider_operated`]). A certificate a managing service obtains covers a
//! hostname that service itself publishes the workload at, so the proof of control is the
//! provider's own and there is nothing for the account to publish: the certificate is issued
//! when it is provisioned ([`super::Certificate::materialize_due`] applying the outcome the
//! provision owes it), which is the state the managing service reports infrastructure in.
//!
//! LOCKING. This takes THIS store's lock for the one write and drops it before returning. The
//! managing service calls in with no guard of its own store held, so no cycle exists.

use ::std::time::SystemTime;

use super::*;

/// The `KeyAlgorithm` a certificate this seam issues is minted under, in the model enum's
/// spelling.
///
/// An elliptic-curve pair rather than the [`DEFAULT_KEY_ALGORITHM`] a caller's own request
/// takes when it names none: the managing service names no algorithm, nothing in its
/// configuration chooses one, and this pair is minted while another service's call is being
/// served — searching for RSA primes there would hold that call up for as long as the search
/// takes.
const MANAGED_KEY_ALGORITHM: &str = "EC_prime256v1";

/// What a managing service asks this seam for: ONE certificate, for the hostname it publishes
/// its workload at.
#[derive(Debug, Clone)]
pub struct ServiceManagedCertificateSpec {
    /// The hostname the certificate certifies, which is its `DomainName` and the common name
    /// of its subject.
    pub domain_name: String,
    /// The Region the certificate is held in.
    pub region: String,
}

/// Issue the certificate `spec` asks for and answer its ARN — or `None` when this store could
/// take it (no AWS Certificate Manager is mounted, or the store already holds its quota of
/// certificates), in which case the managing service reports no certificate rather than an ARN
/// nothing resolves.
pub fn provision_service_managed_certificate<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    spec: &ServiceManagedCertificateSpec,
    now: SystemTime,
) -> Option<String> {
    let state = service_state(engine)?;
    // The key pair is minted BEFORE the store is locked, exactly as a request's own is: the
    // material belongs to this certificate and nothing else waits on this store while it is
    // generated.
    let issuance_key_pair = mint_amazon_issued_key_pair(MANAGED_KEY_ALGORITHM);
    let mut store = state.lock();
    // A certificate this seam already holds for that hostname is the one the managing service
    // asked for: it obtains ONE certificate per hostname it publishes, so asking twice does not
    // leave the account with two — answered BEFORE the quota below, since a certificate that
    // already exists is not a further one.
    if let Some(held) = store
        .certificates
        .values()
        .find(|certificate| is_managed_for(certificate, &spec.domain_name))
    {
        return Some(held.arn.clone());
    }
    if store.certificates.len() >= CERTIFICATE_LIMIT
        || store.certificates.len() >= CERTIFICATE_STORE_LIMIT
    {
        return None;
    }
    let certificate_id = ::uuid::Uuid::new_v4().to_string();
    let arn = certificate_arn(&spec.region, &certificate_id);
    let mut certificate = Certificate {
        arn: arn.clone(),
        domain_name: spec.domain_name.clone(),
        subject_alternative_names: vec![spec.domain_name.clone()],
        status: STATUS_PENDING_VALIDATION.to_string(),
        // ACM's own public authority signs it, which is the `CertificateType` such a
        // certificate carries and the authority its `Issuer` names.
        cert_type: TYPE_AMAZON_ISSUED.to_string(),
        subject: Some(subject_distinguished_name(&spec.domain_name)),
        issuer: issuer_name(None),
        issuer_distinguished_name: None,
        signature_algorithm: signature_algorithm(MANAGED_KEY_ALGORITHM),
        key_algorithm: MANAGED_KEY_ALGORITHM.to_string(),
        // ACM minted the pair, which is what this origin says of a certificate.
        key_pair_origin: KEY_PAIR_ORIGIN_AWS_MANAGED.to_string(),
        validation_method: Some(VALIDATION_METHOD_DNS.to_string()),
        domain_validations: vec![domain_validation_record(
            &certificate_id,
            &spec.domain_name,
            VALIDATION_METHOD_DNS,
            None,
            now,
        )],
        options: None,
        certificate_authority_arn: None,
        managed_by: None,
        renewal: None,
        failure_reason: None,
        // The outcome this provision owes the record, applied below: the hostname is the
        // provider's own to prove, so nothing is waited on.
        pending_validation: Some(PendingValidation {
            due_at: now,
            outcome: ValidationOutcome::Issued,
        }),
        key_usages: Vec::new(),
        extended_key_usages: Vec::new(),
        exported: false,
        validation_email_sent_at: None,
        pending_validation_email: None,
        revoked_at: None,
        revocation_reason: None,
        created_at: now,
        issued_at: None,
        imported_at: None,
        serial: None,
        not_before: None,
        not_after: None,
        certificate_body: None,
        certificate_chain: None,
        private_key: None,
        // No client handed this certificate key material: ACM minted the pair itself.
        encrypted_private_key: None,
        issuance_key_pair,
        tags: ::std::collections::BTreeMap::new(),
        root_hierarchy_type: None,
        certificate_usage: None,
    };
    // The issuance the provision owes: the validity window opens, every name is proven and
    // ACM's own authority signs the material, through the one pass that applies what the clock
    // owes a certificate — so a managed certificate reaches `ISSUED` exactly as a requested one
    // does.
    certificate.materialize_due(now);
    store.certificates.insert(arn.clone(), certificate);
    // The material a service presenting this certificate runs its handshake with is published
    // to the shared directory that service reads, as every issuance of this store publishes it.
    store.publish_serving_material(engine);
    Some(arn)
}

/// Give back the certificate `certificate_arn` names, for a managing service whose workload is
/// no longer published at the hostname it covers.
///
/// Answers whether this store held it.
pub fn release_service_managed_certificate<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    certificate_arn: &str,
) -> bool {
    let Some(state) = service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    store.remove_certificate(certificate_arn).is_some()
}

/// Whether `certificate` is one this seam issued for `domain_name`: a certificate of ACM's own
/// authority, minted under this seam's key algorithm, covering exactly that hostname.
///
/// What makes the provision idempotent, and narrow enough that a certificate the ACCOUNT
/// requested for the same hostname is never handed to a managing service as its own.
fn is_managed_for(certificate: &Certificate, domain_name: &str) -> bool {
    certificate.cert_type == TYPE_AMAZON_ISSUED
        && certificate.key_algorithm == MANAGED_KEY_ALGORITHM
        && certificate.key_pair_origin == KEY_PAIR_ORIGIN_AWS_MANAGED
        && certificate.subject_alternative_names == [domain_name]
}
