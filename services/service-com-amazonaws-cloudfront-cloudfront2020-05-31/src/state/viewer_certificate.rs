// SPDX-License-Identifier: CC0-1.0

//! Whether the certificate a distribution's configuration NAMES can serve the alternate
//! domain names that configuration claims.
//!
//! The sibling rule beside this one reads the PAIR of members and nothing else: a
//! configuration that claims an alternate domain name has to name exactly one custom
//! certificate rather than CloudFront's own ([`super::alias_certificate_mismatch`]). That
//! leaves the other half — WHICH certificate it named. An alternate domain name is served
//! only under a certificate "that validates your authorization to use the domain name", so
//! the certificate is a resource the write RESOLVES rather than a string it stores:
//!
//! * `ACMCertificateArn` is "the Amazon Resource Name (ARN) of the ACM certificate", and
//!   "CloudFront only supports ACM certificates in the US East (N. Virginia) Region
//!   (`us-east-1`)" — so an ARN of Certificate Manager naming any other Region names a
//!   certificate CloudFront cannot present at all, which the value itself says; a
//!   certificate that service HOLDS has to be one it has ISSUED, since a `CertificateStatus`
//!   other than that is a certificate with no key material in force — one still being
//!   validated, one whose request failed or timed out, one revoked, expired or inactive —
//!   and nothing can terminate a viewer's TLS under it; and it has to cover the names the
//!   configuration claims, which is Certificate Manager's own answer about its own record
//!   ([`acm_store::Certificate::covers`]).
//! * `IAMCertificateId` is the id of a certificate "stored in Identity and Access
//!   Management". That service holds the account's server certificates in full, so an id it
//!   holds nothing under names no certificate at all — the first of the conditions the refusal
//!   enumerates — and is resolved whether or not the configuration claims an alternate domain
//!   name. One the account uploaded that SIGNED ITSELF has no authority above it, so
//!   no viewer's trust store can verify it and it travels with no chain that could
//!   ([`iam_store::ServerCertificateRecord::is_self_signed`]) — and it too has to cover the
//!   names claimed ([`iam_store::ServerCertificateRecord::covers`], the same TLS name match
//!   Certificate Manager applies).
//!
//! A distribution TENANT names its certificate in `Customizations$Certificate$Arn` instead —
//! "the Certificate Manager (ACM) certificate" it overrides its distribution's with — and its
//! viewers terminate TLS under that certificate over the domains the tenant claims, so the
//! same three things are asked of it over those domains
//! ([`unusable_customization_certificate`]). The same three things answered the other way round
//! are what ADMITS a domain to a tenant at all ([`customization_certificate_serves`]): a
//! certificate CloudFront can present for a name is what serves it.
//!
//! WHICH certificates the account holds, how each was come by and which names each covers
//! are the facts of the SERVICES that hold them, so they are read in those services' own
//! stores — the one `UploadServerCertificate` writes and `GetServerCertificate` reports, and
//! the one `RequestCertificate`/`ImportCertificate` write and `DescribeCertificate` reports —
//! over the SAME shared engine this service's handlers reach their own store through. This
//! service therefore cannot decide any of it differently from the service that holds the
//! certificate, and a certificate that service no longer holds stops serving new
//! configurations at once.
//!
//! Nothing is refused on evidence that is not there: a value CERTIFICATE MANAGER resolves
//! nothing for says nothing about the certificate behind it — an ARN of no resource of that
//! service, and one it holds nothing under — and leaves the configuration to be stored. The
//! account's own server-certificate directory is different: it holds every certificate the
//! account has uploaded, so an id missing from it is the answer rather than the absence of one.
//!
//! LOCKING: this takes the other services' guards one at a time and holds none of them while
//! taking another. Every path that calls it does so BEFORE it locks this service's own store,
//! and no Certificate Manager and no Identity and Access Management operation reads this
//! service's store, so the guards can never be taken in opposite orders.

use ::std::time::SystemTime;

use ::service_com_amazonaws_acm_certificatemanager::state as acm_store;
use ::service_com_amazonaws_iam_awsidentitymanagementv20100508::state as iam_store;

use super::*;

/// The sentence CloudFront refuses a configuration whose named certificate cannot serve its
/// alternate domain names with: the whole text is fixed — it enumerates the conditions that
/// put a certificate outside what CloudFront will present rather than naming the one the
/// request hit — so the certificate the configuration named and the names it claimed reach
/// no part of it. Recorded behaviour.
///
/// It is the OTHER sentence of this one code: the pair rule's
/// [`INVALID_VIEWER_CERTIFICATE_MESSAGE`] is what a configuration that names no single custom
/// certificate at all is told, and this one what a configuration that named one is told about
/// the certificate it named.
pub const UNUSABLE_VIEWER_CERTIFICATE_MESSAGE: &str =
    "The specified SSL certificate doesn't exist, isn't in us-east-1 region, isn't valid, or \
     doesn't include a valid certificate chain.";

/// The one Region CloudFront presents a Certificate Manager certificate from:
/// `ViewerCertificate$ACMCertificateArn` — "CloudFront only supports ACM certificates in the
/// US East (N. Virginia) Region (`us-east-1`)". The SAME Region this service mints a managed
/// certificate's own ARN in ([`CERTIFICATE_REGION`]), so the two cannot drift apart.
pub const VIEWER_CERTIFICATE_REGION: &str = CERTIFICATE_REGION;

/// The Certificate Manager service namespace an `ACMCertificateArn` belongs to.
const ACM_VENDOR: &str = "acm";

/// `Some(message)` when the certificate `config` names cannot serve the alternate domain
/// names `config` claims, and `None` when it can — or when the configuration claims no
/// alternate domain name, or names a certificate Certificate Manager resolves nothing for.
///
/// The rule is stated in this module's own documentation; `engine` is the shared engine the
/// calling handler holds, which is how the holding services' records are read, and `now` is
/// the instant the write is judged at — what a certificate's own status is depends on it.
pub fn unusable_viewer_certificate<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    config: &DistributionConfig,
    now: SystemTime,
) -> Option<&'static str> {
    // A configuration that names no single custom certificate is refused by the PAIR rule,
    // whose sentence is the one for that class ([`INVALID_VIEWER_CERTIFICATE_MESSAGE`]), so
    // nothing is asked here about the certificates such a configuration named: there is no one
    // certificate to resolve.
    if alias_certificate_mismatch(config).is_some() {
        return None;
    }
    let certificate = config.viewer_certificate.as_ref()?;
    let aliases: &[String] = config
        .aliases
        .as_ref()
        .and_then(|aliases| aliases.items.as_deref())
        .unwrap_or_default();
    // The id names a certificate of the ACCOUNT's own directory, which is a collection that
    // service holds in full: an id it holds nothing under names no certificate at all, whether
    // or not the configuration claims an alternate domain name. So this half is asked of every
    // configuration naming one — a multi-tenant distribution claims its domains through its
    // tenants and names none of its own, and the certificate it would present is resolved all
    // the same.
    if let Some(id) = named_member(certificate.iam_certificate_id.as_ref()) {
        if server_certificate_unusable(engine, aliases, id) {
            return Some(UNUSABLE_VIEWER_CERTIFICATE_MESSAGE);
        }
    }
    if aliases.is_empty() {
        return None;
    }
    if let Some(arn) = named_member(certificate.acm_certificate_arn.as_ref()) {
        if presented_managed_certificate(engine, aliases, arn, now)
            == PresentedCertificate::Unpresentable
        {
            return Some(UNUSABLE_VIEWER_CERTIFICATE_MESSAGE);
        }
    }
    None
}

/// What the services that hold certificates say about the one a configuration NAMES, for the
/// names it would be presented over.
///
/// The one reading of that question, so the answer that ADMITS a domain and the answer that
/// REFUSES a certificate cannot drift apart: both call sites interpret these outcomes rather
/// than each asking the holder for itself.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PresentedCertificate {
    /// The holding service resolves nothing for the value, so it says nothing about the
    /// certificate behind it: evidence of nothing, which refuses nothing and admits nothing.
    Unknown,
    /// CloudFront cannot present it: the Region the value names, the status the holder reports
    /// or the names it covers put it outside what CloudFront will serve.
    Unpresentable,
    /// CloudFront can present it for every name asked about.
    ///
    /// `domain_validated` says whether the HOLDER established the account's control of those
    /// names before issuing it: `CertificateDetail$Type` is "`AMAZON_ISSUED`" "for certificates
    /// provided by ACM", which that service issues only once the domain validation it ran
    /// succeeded, while `ImportCertificate` "imports a certificate into Certificate Manager" —
    /// material the account brought itself, over names nothing validated.
    Presentable { domain_validated: bool },
}

impl PresentedCertificate {
    /// Whether CloudFront can present this certificate for the names it was asked about.
    #[must_use]
    pub fn is_presentable(self) -> bool {
        matches!(self, Self::Presentable { .. })
    }

    /// Whether it is a certificate whose own issuance established the account's control of
    /// those names.
    #[must_use]
    pub fn validates_the_domain(self) -> bool {
        matches!(
            self,
            Self::Presentable {
                domain_validated: true
            }
        )
    }
}

/// Whether the Certificate Manager certificate `customizations` names is one CloudFront can
/// PRESENT for every one of `domains`, as the three outcomes above.
///
/// `engine` is the shared engine the calling handler holds, and `now` the instant the write is
/// judged at; the holding service's own reads materialise what the clock owes its records
/// first, so this read sees the record `DescribeCertificate` would report at `now`.
pub fn presented_customization_certificate<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    customizations: Option<&Customizations>,
    domains: &[String],
    now: SystemTime,
) -> PresentedCertificate {
    let Some(certificate) = customizations.and_then(|customizations| {
        customizations.certificate.as_ref()
    }) else {
        return PresentedCertificate::Unknown;
    };
    let Some(arn) = named_member(Some(&certificate.arn)) else {
        return PresentedCertificate::Unknown;
    };
    presented_managed_certificate(engine, domains, arn, now)
}

/// `Some(message)` when the Certificate Manager certificate `customizations` names cannot
/// serve the domains `domains` — the names the call BINDS to the distribution tenant — and
/// `None` when it can, when the customizations name no certificate, or when Certificate
/// Manager resolves nothing for the ARN they name.
///
/// `Customizations$Certificate$Arn` is "the Amazon Resource Name (ARN) of the ACM
/// certificate" a distribution tenant overrides its distribution's viewer certificate with,
/// so it is the certificate the tenant's viewers terminate TLS under and the SAME three
/// things are asked of it as of a distribution's own `ACMCertificateArn`
/// ([`presented_managed_certificate`]): the Region the ARN names, the status the holding
/// service reports and the names it covers. A certificate that fails any of them is one
/// CloudFront cannot present, which is what [`UNUSABLE_VIEWER_CERTIFICATE_MESSAGE`] states.
pub fn unusable_customization_certificate<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    customizations: Option<&Customizations>,
    domains: &[String],
    now: SystemTime,
) -> Option<&'static str> {
    (presented_customization_certificate(engine, customizations, domains, now)
        == PresentedCertificate::Unpresentable)
        .then_some(UNUSABLE_VIEWER_CERTIFICATE_MESSAGE)
}

/// Whether `customizations` NAME a certificate at all — the member carrying a value, whatever
/// the service that would hold it knows about the certificate behind it.
///
/// The question is about the REQUEST rather than about the certificate: a write that names one
/// has brought a certificate for CloudFront to judge, and a write that names none has brought
/// nothing for the names it claims ([`unproven_domain_refusal`]). Read the same way the
/// resolution above reads the member, so a value that names no certificate there names none
/// here either.
pub fn customizations_name_a_certificate(customizations: Option<&Customizations>) -> bool {
    customizations
        .and_then(|customizations| customizations.certificate.as_ref())
        .and_then(|certificate| named_member(Some(&certificate.arn)))
        .is_some()
}

/// WHICH refusal a distribution tenant write that claims a domain nothing it brings proves the
/// account's control of is answered with — one `InvalidArgument` (HTTP 400) in three wordings,
/// each stating what the call did bring for the name.
///
/// * nothing at all — neither a certificate on the tenant nor one on its distribution, and no
///   `ManagedCertificateRequest` to mint one: what the refusal states is the REQUIREMENT the
///   caller has to satisfy, which is the sentence the domain-conflict listing states for the
///   same want ([`MISSING_CERTIFICATE_FOR_DOMAIN_MESSAGE`]);
/// * a certificate CloudFront CAN present for the name, which leaves the certificate usable and
///   the DOMAIN unproven: the sentence about a domain "that was previously validated"
///   ([`UNVALIDATED_DOMAIN_MESSAGE`]);
/// * otherwise — something was named, and nothing it named can serve the name: the refusal
///   states that the request's domain name is not one ([`INVALID_DOMAIN_NAME_MESSAGE`]).
///
/// `brings_a_certificate` is whether the write brings a certificate for the names it claims at
/// all ([`customizations_name_a_certificate`], [`names_custom_certificate`] for the
/// distribution's own), and `presented` what the holding service said about the one it named.
///
/// One copy, shared by the create and the update of a tenant, so the two cannot word the one
/// condition differently.
pub fn unproven_domain_refusal(
    presented: PresentedCertificate,
    brings_a_certificate: bool,
) -> crate::ops::types::InvalidArgument {
    if !brings_a_certificate {
        return missing_certificate_for_domain();
    }
    if presented.is_presentable() {
        return unvalidated_domain();
    }
    invalid_domain_name()
}

/// The value a certificate member NAMES, or `None` for one left empty — the same reading
/// [`super::custom_certificate_members`] makes of the pair, so a member that counts as naming
/// no certificate there is not resolved here either.
fn named_member(value: Option<&String>) -> Option<&str> {
    value.map(|value| value.trim()).filter(|value| !value.is_empty())
}

/// What the holder says about the Certificate Manager certificate `certificate_arn` names, for
/// the names `aliases`.
///
/// Three things about it are read, in the order of what the value alone says and then what the
/// holding service says: the Region the ARN names has to be the one CloudFront presents a
/// certificate from ([`VIEWER_CERTIFICATE_REGION`]), a certificate that service holds has to
/// be one it reports as ISSUED, and it has to cover every name claimed. An ARN of no
/// Certificate Manager resource at all, and one that service holds nothing under, are evidence
/// of nothing ([`PresentedCertificate::Unknown`]) — they neither refuse a write nor admit a
/// domain. A call that asks about NO name learns nothing about coverage either, so it is
/// `Unknown` too.
///
/// WHETHER a certificate is in force is that service's `CertificateDetail$Status` and nothing
/// derived here: it is the one member that says whether key material exists for the
/// certificate, so a validation still running, a request that failed or timed out and a
/// revoked, expired or inactive certificate are all read off it rather than re-decided from
/// the material. The holder's own reads materialise what the clock owes its records before
/// reporting a status ([`acm_store::ComAmazonawsAcmCertificatemanagerState::materialize_due`]),
/// so that pass is made here too and this read sees the record `DescribeCertificate` would
/// report at `now` — a validation that has already fallen due has issued the certificate.
fn presented_managed_certificate<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    aliases: &[String],
    certificate_arn: &str,
    now: SystemTime,
) -> PresentedCertificate {
    if let Some(region) = ::service_common::arn::region_of(certificate_arn, ACM_VENDOR) {
        if region != VIEWER_CERTIFICATE_REGION {
            return PresentedCertificate::Unpresentable;
        }
    }
    let Some(store) = acm_store::service_state(engine) else {
        return PresentedCertificate::Unknown;
    };
    let mut certificates = store.lock();
    certificates.materialize_due(now);
    let Some(certificate) = certificates.certificates.get(certificate_arn) else {
        return PresentedCertificate::Unknown;
    };
    if certificate.status != acm_store::STATUS_ISSUED
        || !aliases.iter().all(|alias| certificate.covers(alias))
    {
        return PresentedCertificate::Unpresentable;
    }
    if aliases.is_empty() {
        return PresentedCertificate::Unknown;
    }
    PresentedCertificate::Presentable {
        domain_validated: certificate.cert_type == acm_store::TYPE_AMAZON_ISSUED,
    }
}

/// Whether the certificate the account holds in Identity and Access Management under the id
/// `certificate_id` cannot serve every one of `aliases`: the account holds NO certificate under
/// that id, or the one it holds signed itself, so nothing stands above it to verify it, or it
/// does not cover a name claimed.
///
/// The record is found by the id that service minted for it
/// (`ServerCertificateMetadata$ServerCertificateId`), which is the value
/// `ViewerCertificate$IAMCertificateId` names a certificate by. That service holds the
/// account's server certificates in FULL — `UploadServerCertificate` is the only way one
/// enters it and `ListServerCertificates` reports every one — so an id it holds nothing under
/// is not evidence missing but the answer itself: the certificate does not exist, which is the
/// first of the conditions [`UNUSABLE_VIEWER_CERTIFICATE_MESSAGE`] enumerates. An engine this
/// store cannot be reached through says nothing either way, and reports `false`.
///
/// `aliases` may be empty, for a configuration that claims no alternate domain name of its own:
/// the EXISTENCE of the certificate is asked of it all the same, and a certificate covers every
/// one of no names.
fn server_certificate_unusable<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    aliases: &[String],
    certificate_id: &str,
) -> bool {
    let Some(store) = iam_store::service_state(engine) else {
        return false;
    };
    let entities = store.lock();
    let Some(held) = entities
        .server_certificates
        .values()
        .find(|certificate| certificate.metadata.server_certificate_id == certificate_id)
    else {
        return true;
    };
    held.is_self_signed() || !aliases.iter().all(|alias| held.covers(alias))
}
