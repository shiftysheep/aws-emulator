// SPDX-License-Identifier: CC0-1.0

//! What a recording pass OBSERVES in AWS Certificate Manager: the certificates this
//! account holds in the Region the recorder records.
//!
//! Read through ACM's own API over the in-process callback
//! ([`smithy_server_runtime::OperationContext::callback`]), exactly as the Amazon S3,
//! Amazon SQS, Amazon EC2, IAM and Amazon Lightsail observations beside it are
//! (`super::recording`, `super::observed_ec2`, `super::observed_iam`,
//! `super::observed_lightsail`): this crate names no other service crate, and a member ACM
//! does not report is not recorded at all rather than recorded as something else.
//!
//! The LISTING is read with every key algorithm and key-pair origin ACM declares named,
//! because its own defaults withhold certificates a recorder records: "default filtering
//! returns only RSA_1024 and RSA_2048 certificates that have at least one domain"
//! (`Filters$keyTypes`) and "default filtering returns only certificates with key pair
//! origin of AWS_MANAGED and CUSTOMER_PROVIDED"
//! (`ListCertificatesRequest$CertificateKeyPairOrigins`). A certificate the account holds
//! is a certificate Config records, whatever key it was issued over and wherever that key
//! came from.
//!
//! A certificate is identified by the ARN ACM minted for it — `CertificateSummary` reports
//! no id member, and the ARN is what every ACM read takes a certificate by — so the ARN is
//! both the recorded resource id and the item's `arn`.
use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use super::recording::instant;
use super::{DiscoveredResourceEntry, ObservedResources};

/// The resource type Config records an ACM certificate under, a
/// `com.amazonaws.configservice#ResourceType` value.
pub const ACM_CERTIFICATE_RESOURCE_TYPE: &str = "AWS::ACM::Certificate";

/// The member of the recorded configuration document that carries the algorithm the
/// certificate's key pair was generated with (`CertificateDetail$KeyAlgorithm`), which is
/// what a managed rule about a certificate's key reads.
///
/// Stated here, beside the write that renders it, so the observation and the check cannot
/// disagree about which member carries it.
pub const CERTIFICATE_KEY_ALGORITHM: &str = "keyAlgorithm";

/// The key FAMILY an RSA key pair's algorithm names, matched in full and case-insensitively
/// (`com.amazonaws.acm#KeyAlgorithm`, whose RSA entries are `RSA_1024` … `RSA_4096`).
const RSA_KEY_FAMILY: &str = "RSA";

/// How many pages of the certificate listing one pass reads before it stops asking for
/// more.
///
/// A HOST bound, like the one on the pages of queues and of instances a pass reads
/// (`super::recording`, [`super::observed_ec2`]): the inventory a pass writes into is
/// bounded ([`super::DISCOVERED_RESOURCES_KEPT`]), so one pass reads at most the pages
/// that can fill it rather than following a token without end.
const MAX_CERTIFICATE_PAGES: usize = 20;

/// The length in bits of the RSA key pair `key_algorithm` names, or `None` when it names a
/// key pair of another family or no length at all.
///
/// A `KeyAlgorithm` joins the family and the parameter that completes it, and the two
/// spellings of one value are the model enum's underscored name (`RSA_2048`) and the X.509
/// algorithm descriptor ACM reports (`RSA-2048`), so both separators read the same
/// algorithm. An elliptic-curve key pair's parameter is a curve rather than a length
/// (`EC_prime256v1`), which is why it has no length to answer.
pub fn rsa_key_bits(key_algorithm: &str) -> Option<u32> {
    let (family, parameter) = key_algorithm.trim().split_once(['_', '-'])?;
    if !family.eq_ignore_ascii_case(RSA_KEY_FAMILY) {
        return None;
    }
    parameter.parse().ok()
}

/// The configuration items the recorder observes for this account's ACM certificates, or
/// `None` when ACM could not be read in full — which is not the same as an account with no
/// certificate.
///
/// Every member of the recorded configuration document comes from the ACM read named on
/// it; nothing else is recorded, because nothing else is observed. A certificate the
/// listing reported and a later read could not answer for is named as UNREAD
/// ([`ObservedResources::unread`]) rather than recorded from the little the listing
/// carried: nothing says what state that certificate is in, and nothing whatever about the
/// others.
/// `only` NARROWS the observation to the certificate ARNs it carries, as it does for every
/// other type a recorder observes (`super::recording`): a request about one certificate
/// reads that certificate and no other.
pub async fn observed_acm_certificates(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    now: SystemTime,
    only: Option<&BTreeSet<String>>,
    plan: &super::ObservationPlan,
) -> Option<ObservedResources> {
    let client = acm_client(callback, region);

    // "Retrieves a list of certificate ARNs and domain names" (`ListCertificates`), paged
    // by `NextToken`. A listing this pass could not read to its end says nothing about what
    // the account holds — every certificate past the last page it read would look gone — so
    // it is answered as an unread listing rather than as a complete one.
    let mut listed: Vec<::aws_sdk_acm::types::CertificateSummary> = Vec::new();
    let mut next_token: Option<String> = None;
    let mut read_in_full = false;
    for _ in 0..MAX_CERTIFICATE_PAGES {
        let page = match client
            .list_certificates()
            .includes(every_key_type())
            .set_certificate_key_pair_origins(Some(every_key_pair_origin()))
            .set_next_token(next_token.clone())
            .send()
            .await
        {
            Ok(page) => page,
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read this account's ACM \
                     certificates"
                );
                return None;
            }
        };
        listed.extend(page.certificate_summary_list.unwrap_or_default());
        next_token = page.next_token;
        if next_token.is_none() {
            read_in_full = true;
            break;
        }
    }
    if !read_in_full {
        ::tracing::warn!(
            pages = MAX_CERTIFICATE_PAGES,
            "the configuration recorder stopped short of this account's whole ACM \
             certificate listing"
        );
        return None;
    }

    let mut observed = Vec::new();
    let mut unread: BTreeSet<String> = BTreeSet::new();
    for summary in &listed {
        // A certificate ACM reported without the ARN that identifies it is not one a
        // configuration item could be recorded under.
        let Some(arn) = summary
            .certificate_arn
            .clone()
            .filter(|arn| !arn.is_empty())
        else {
            continue;
        };
        // An observation narrowed to named resources speaks about those alone.
        if only.is_some_and(|wanted| !wanted.contains(&arn)) {
            continue;
        }
        // And one about the whole type re-reads the certificates it already holds an item
        // for in TURNS (`super::ObservationPlan`): one whose turn this is not is spoken
        // about and not read, so its held item stands and it is not reported gone either.
        if !plan.reads(&arn) {
            unread.insert(arn);
            continue;
        }

        // "Returns detailed metadata about the specified ACM certificate"
        // (`DescribeCertificate`): the listing carries a summary of the certificate, and a
        // configuration item records how the certificate is configured.
        let detail = match client
            .describe_certificate()
            .certificate_arn(&arn)
            .send()
            .await
        {
            Ok(answered) => answered.certificate,
            Err(error) => {
                ::tracing::warn!(
                    error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                    "the configuration recorder could not read an ACM certificate"
                );
                unread.insert(arn);
                continue;
            }
        };
        let Some(detail) = detail else {
            unread.insert(arn);
            continue;
        };

        observed.push(DiscoveredResourceEntry {
            resource_type: ACM_CERTIFICATE_RESOURCE_TYPE.to_string(),
            resource_id: arn.clone(),
            // ACM reports no name member for a certificate — neither `CertificateSummary`
            // nor `CertificateDetail` carries one — so the item records no custom name
            // rather than one derived from a domain.
            resource_name: None,
            // The ARN ACM minted for the certificate: an ARN the service that mints it
            // stated is the one its resource has.
            arn: Some(arn),
            deleted_at: None,
            // The schema version of a configuration item Config itself recorded is not one
            // a caller supplied, and this emulator has no catalogue of them, so none is
            // reported rather than an invented one.
            schema_version_id: None,
            configuration: Some(recorded_certificate_configuration(&detail).to_string()),
            // ACM reports a certificate's whole configuration through the one describe
            // above, so there is no further block to supplement it with.
            supplementary_configuration: BTreeMap::new(),
            // ACM reports a certificate's tags through neither of the reads above —
            // `ListTagsForCertificate` is a read of its own — so the item records none
            // rather than ones read off another resource, and a tag-scoped rule narrows no
            // certificate. The reads this observation makes are kept to the ones that report
            // the certificate's CONFIGURATION, because every operation this crate calls is
            // generated code linked into the one test binary this workspace's suites share,
            // which has to stay inside its link budget.
            tags: BTreeMap::new(),
            first_recorded_at: Some(now),
            last_recorded_at: Some(now),
            // What this pass reads of a certificate is the certificate itself: the
            // resources ACM reports it is in use by are recorded on those resources' own
            // configuration items, so the item records no relationship rather than one
            // nothing observed.
            relationships: Vec::new(),
            // The states this certificate has already left are kept by the store's own
            // write path, which carries them over from the item this one replaces.
            history: Vec::new(),
        });
    }
    Some(ObservedResources {
        read: observed,
        unread,
    })
}

/// The `Filters` that withhold no certificate by its key: every `KeyAlgorithm` the SDK's
/// own model declares, so the listing's documented default (`RSA_1024` and `RSA_2048`
/// alone) narrows nothing a recorder records.
fn every_key_type() -> ::aws_sdk_acm::types::Filters {
    ::aws_sdk_acm::types::Filters::builder()
        .set_key_types(Some(
            ::aws_sdk_acm::types::KeyAlgorithm::values()
                .iter()
                .map(|value| ::aws_sdk_acm::types::KeyAlgorithm::from(*value))
                .collect(),
        ))
        .build()
}

/// Every `CertificateKeyPairOrigin` the SDK's own model declares, for the same reason
/// [`every_key_type`] names every key algorithm: the listing's default leaves out the
/// certificates of one origin, and a certificate the account holds is one Config records.
fn every_key_pair_origin() -> Vec<::aws_sdk_acm::types::CertificateKeyPairOrigin> {
    ::aws_sdk_acm::types::CertificateKeyPairOrigin::values()
        .iter()
        .map(|value| ::aws_sdk_acm::types::CertificateKeyPairOrigin::from(*value))
        .collect()
}

/// The configuration document Config records for one ACM certificate: the members
/// `DescribeCertificate` reports for it, each keyed as that member is named and named on
/// the member it comes from.
///
/// Rendered from the certificate alone, so two observations of an unchanged certificate
/// render the same document.
fn recorded_certificate_configuration(
    detail: &::aws_sdk_acm::types::CertificateDetail,
) -> ::serde_json::Value {
    ::serde_json::json!({
        // "The Amazon Resource Name (ARN) of the certificate"
        // (`CertificateDetail$CertificateArn`).
        "certificateArn": detail.certificate_arn,
        // "The fully qualified domain name for the certificate"
        // (`CertificateDetail$DomainName`).
        "domainName": detail.domain_name,
        // "One or more domain names (subject alternative names) included in the
        // certificate" (`CertificateDetail$SubjectAlternativeNames`), in the order ACM
        // reports them.
        "subjectAlternativeNames": detail.subject_alternative_names,
        // "Contains information about the initial validation of each domain name"
        // (`CertificateDetail$DomainValidationOptions`), as the members of
        // `DomainValidation` report it.
        "domainValidationOptions": detail
            .domain_validation_options
            .as_ref()
            .map(|options| options
                .iter()
                .map(|option| ::serde_json::json!({
                    "domainName": option.domain_name,
                    "validationDomain": option.validation_domain,
                    "validationStatus": option
                        .validation_status
                        .as_ref()
                        .map(|status| status.as_str()),
                    "validationMethod": option
                        .validation_method
                        .as_ref()
                        .map(|method| method.as_str()),
                }))
                .collect::<Vec<::serde_json::Value>>()),
        // "The serial number of the certificate", "the name of the entity that is
        // associated with the public key contained in the certificate" and "the name of the
        // certificate authority that issued and signed the certificate"
        // (`CertificateDetail$Serial`, `$Subject`, `$Issuer`).
        "serial": detail.serial,
        "subject": detail.subject,
        "issuer": detail.issuer,
        // The instants the certificate's own life is reported by
        // (`CertificateDetail$CreatedAt`, `$IssuedAt`, `$ImportedAt`, `$NotBefore`,
        // `$NotAfter`, `$RevokedAt`).
        "createdAt": instant(detail.created_at.as_ref()),
        "issuedAt": instant(detail.issued_at.as_ref()),
        "importedAt": instant(detail.imported_at.as_ref()),
        "notBefore": instant(detail.not_before.as_ref()),
        "notAfter": instant(detail.not_after.as_ref()),
        "revokedAt": instant(detail.revoked_at.as_ref()),
        // "The status of the certificate", "the reason the certificate was revoked" and
        // "the reason the certificate request failed" (`CertificateDetail$Status`,
        // `$RevocationReason`, `$FailureReason`).
        "status": detail.status.as_ref().map(|status| status.as_str()),
        "revocationReason": detail.revocation_reason.as_ref().map(|reason| reason.as_str()),
        "failureReason": detail.failure_reason.as_ref().map(|reason| reason.as_str()),
        // "The algorithm that was used to generate the public-private key pair" and "the
        // algorithm that was used to sign the certificate"
        // (`CertificateDetail$KeyAlgorithm`, `$SignatureAlgorithm`).
        CERTIFICATE_KEY_ALGORITHM: detail
            .key_algorithm
            .as_ref()
            .map(|algorithm| algorithm.as_str()),
        "signatureAlgorithm": detail.signature_algorithm,
        // "A list of ARNs for the Amazon Web Services resources that are using the
        // certificate" (`CertificateDetail$InUseBy`).
        "inUseBy": detail.in_use_by,
        // "The source of the certificate" and "specifies whether the certificate is
        // eligible for renewal" (`CertificateDetail$Type`, `$RenewalEligibility`).
        "type": detail.r#type.as_ref().map(|held| held.as_str()),
        "renewalEligibility": detail
            .renewal_eligibility
            .as_ref()
            .map(|held| held.as_str()),
        // "A list of Key Usage X.509 v3 extension objects" and the extended ones
        // (`CertificateDetail$KeyUsages`, `$ExtendedKeyUsages`), each as its own members
        // report it (`KeyUsage$Name`, `ExtendedKeyUsage$Name`, `$Oid`).
        "keyUsages": detail.key_usages.as_ref().map(|usages| usages
            .iter()
            .map(|usage| ::serde_json::json!({
                "name": usage.name.as_ref().map(|name| name.as_str()),
            }))
            .collect::<Vec<::serde_json::Value>>()),
        "extendedKeyUsages": detail.extended_key_usages.as_ref().map(|usages| usages
            .iter()
            .map(|usage| ::serde_json::json!({
                "name": usage.name.as_ref().map(|name| name.as_str()),
                "oid": usage.oid,
            }))
            .collect::<Vec<::serde_json::Value>>()),
        // "The Amazon Resource Name (ARN) of the private certificate authority (CA) that
        // issued the certificate" (`CertificateDetail$CertificateAuthorityArn`).
        "certificateAuthorityArn": detail.certificate_authority_arn,
        // "Contains the certificate options" (`CertificateDetail$Options`), as
        // `CertificateOptions` reports them. Its transparency-logging preference is not
        // among them: that member is deprecated — "certificate transparency logging opt-out
        // is no longer available" — so it says nothing about how the certificate is
        // configured.
        "options": detail.options.as_ref().map(|options| ::serde_json::json!({
            // "You can opt in to allow the export of your certificates" and "the domain
            // validation method for the certificate" (`CertificateOptions$Export`,
            // `$ValidationMethod`).
            "export": options.export.as_ref().map(|export| export.as_str()),
            "validationMethod": options
                .validation_method
                .as_ref()
                .map(|method| method.as_str()),
        })),
    })
}

/// An ACM client over the in-process callback, built the way this crate's other
/// observation clients are: the callback's own HTTP client, so the endpoint below is only
/// the address that transport routes on IN PROCESS — no socket is opened and nothing leaves
/// this process — and the callback's credentials, which sign this in-process hop.
fn acm_client(
    callback: &smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_acm::Client {
    let config = ::aws_sdk_acm::Config::builder()
        .behavior_version(::aws_sdk_acm::config::BehaviorVersion::latest())
        .region(::aws_sdk_acm::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://acm.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        // The transport is in-process: nothing to retry, time out or watch for a stalled
        // stream, and each would need a sleep implementation this client is not given.
        .retry_config(::aws_sdk_acm::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_acm::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_acm::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_acm::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_acm::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key algorithm's RSA key length is read off the algorithm itself, whichever of its
    /// two spellings the configuration item carries. The rows differ along the family, the
    /// separator, the length and whether the parameter is a length at all — the
    /// `com.amazonaws.acm#KeyAlgorithm` entries, plus the padded and malformed values a
    /// recorded document can carry.
    #[test]
    fn an_rsa_key_length_is_read_off_the_key_algorithm() {
        let cases: [(&str, &str, Option<u32>); 12] = [
            ("the underscored enum name", "RSA_1024", Some(1024)),
            ("the X.509 descriptor", "RSA-1024", Some(1024)),
            ("the smallest compliant length", "RSA_2048", Some(2048)),
            ("a longer key", "RSA_3072", Some(3072)),
            ("the longest key ACM declares", "RSA-4096", Some(4096)),
            ("an elliptic-curve key pair", "EC_prime256v1", None),
            ("another curve", "EC-secp521r1", None),
            ("a padded algorithm", "  RSA_2048 ", Some(2048)),
            ("a lower-case family", "rsa-2048", Some(2048)),
            ("a family with no parameter", "RSA", None),
            ("a parameter that is no length", "RSA_large", None),
            ("no algorithm at all", "", None),
        ];

        for (case, algorithm, expected) in cases {
            let bits = rsa_key_bits(algorithm);
            assert_eq!(
                bits, expected,
                "case {case:?}: expected {algorithm:?} to name {expected:?} bits, got {bits:?}"
            );
        }
    }
}
