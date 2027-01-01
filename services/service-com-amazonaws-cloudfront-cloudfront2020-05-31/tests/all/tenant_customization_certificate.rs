// SPDX-License-Identifier: CC0-1.0

//! WHICH Certificate Manager certificate a distribution tenant may be created or updated
//! under, end to end over HTTP.
//!
//! Certificate Manager is MOUNTED beside CloudFront on the same engine, so every certificate a
//! row names is one this suite really brought into that service through its OWN API —
//! `ImportCertificate` for material built here (`rcgen`, through
//! [`crate::viewer_certificate_resolution`]'s minting helpers), `RequestCertificate` for one
//! left in the status that request lands in — and the facts the handler reads (the Region the
//! certificate is held in, the status that service reports for it and the names it covers)
//! are that service's own records rather than anything this suite told CloudFront.
//!
//! RULE: `Customizations$Certificate$Arn` is "the Amazon Resource Name (ARN) of the ACM
//! certificate" a distribution tenant's viewers terminate TLS under
//! (`smithy_query(query="shape",shape="Customizations,Certificate")`). A create or an update
//! naming a certificate CloudFront cannot present — one held outside the one Region CloudFront
//! presents an ACM certificate from, one that service reports in any status but issued, or one
//! that does not cover a domain the call binds — is refused `InvalidArgument` (HTTP 400) with
//! the one sentence CloudFront states for a certificate it will not present, and nothing is
//! written.
//!
//! WHEN that judgement is made is fixed, and does not depend on what else the call asks for: the
//! certificate the call NAMED is judged FIRST, on its own account, because the Region it is held
//! in, the status its holder reports and the names it covers are faults of the certificate itself
//! — so a call that asks CloudFront to obtain a certificate as well is judged on the one it
//! named exactly as a call that asks for none is. The DOMAIN is judged next: CloudFront binds a
//! domain only to one the account's control of which is proven, which an IMPORTED certificate is
//! not (an import validates no domain at all), so a create bringing a usable but imported
//! certificate is refused about the domain — under the sentence about a
//! domain "that was previously validated" where the certificate it names can be presented for
//! the name, under the sentence stating the request's domain name is not one where nothing
//! it brings can serve the name at all, and under the sentence stating the REQUIREMENT where it
//! brings no certificate at all.
//!
//! What the rows span: the Region the certificate is held in (the supported one and two
//! others), the status the holder reports (issued, still waiting for its domain, a request it
//! could not carry out), the coverage half (a certificate over the domain claimed, one over a
//! wildcard that covers it, and one over another name), an ARN that service holds nothing
//! under, and no certificate at all — each run with and without a `ManagedCertificateRequest`,
//! and then through `UpdateDistributionTenant`, including an update that states no domains at
//! all. One further walk takes ONE request — the same distribution, the same tenant name and the
//! same domain — through the certificate dimension alone, so the two stages are shown to answer
//! with sentences a client can tell apart, to leave no tenant in the account's own listing, and
//! to leave the name and the domain free for a create that asks CloudFront to validate the
//! domain instead.

use std::sync::Arc;
use std::time::Instant;

use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::distribution_lifecycle::{call, Answer, API_VERSION, POLL_INTERVAL, READY_DEADLINE};
use crate::distribution_tenant_lifecycle::{
    create_distribution_tenant, encode_label, escape, managed_certificate_request,
    multi_tenant_distribution,
};
use crate::distribution_tenant_update::{update_tenant, update_xml};
use crate::distribution_tenants_list::{list_body, list_tenants, summaries};
use crate::viewer_certificate_resolution::{authority, mint, Authority, Minted};

/// The code every refusal here travels under, and the status the model gives it
/// (`smithy_query(query="operation",operation="CreateDistributionTenant,UpdateDistributionTenant")`
/// -> `InvalidArgument`, httpError 400).
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The one Region CloudFront presents a Certificate Manager certificate from: "CloudFront only
/// supports ACM certificates in the US East (N. Virginia) Region (`us-east-1`)"
/// (`smithy_query(query="shape",shape="ViewerCertificate")`).
const SUPPORTED_REGION: &str = "us-east-1";

/// The sentence CloudFront refuses a certificate it will not present with, written out here as
/// the LITERAL the service answers — fixed text with no variable parts, so neither the domain
/// claimed nor the certificate named reaches it.
const UNUSABLE_CERTIFICATE_SENTENCE: &str = "The specified SSL certificate doesn't exist, isn't \
     in us-east-1 region, isn't valid, or doesn't include a valid certificate chain.";

/// The sentence a write that brings a certificate CloudFront CAN present for the name is
/// refused with when the account's control of that name is not proven: the certificate is
/// usable, so what is left unproven is the DOMAIN. A literal here for the same reason.
const UNVALIDATED_DOMAIN_SENTENCE: &str = "The specified domain isn't valid. Specify a domain \
     that was previously validated and try again.";

/// The sentence a write that brings nothing able to serve the domain it claims is refused
/// with: what is left unserved is the DOMAIN. A literal here for the same reason.
const INVALID_DOMAIN_NAME_SENTENCE: &str = "The request contains an invalid domain name.";

/// The sentence a write that brings NO certificate at all for the domain it claims is refused
/// with: nothing has been brought for the name, so the refusal states the requirement the
/// caller has to satisfy. A literal here for the same reason.
const MISSING_CERTIFICATE_SENTENCE: &str =
    "There must be at least one certificate in the distribution tenant or distribution, or \
     there must be a managed certificate request";

/// The `CertificateStatus` Certificate Manager reports for a certificate it has issued, and the
/// two a request can land in here — values of the enum the model declares
/// (`smithy_query(query="shape",shape="CertificateStatus")`).
const STATUS_PENDING_VALIDATION: &str = "PENDING_VALIDATION";
const STATUS_FAILED: &str = "FAILED";

// ---------------------------------------------------------------------------
// The emulator: CloudFront beside the service that holds the certificates
// ---------------------------------------------------------------------------

/// CloudFront and Certificate Manager over ONE shared engine, with a callback into the same
/// router so this suite brings its certificates in through that service's own API — the very
/// records the handler reads them from.
///
/// A harness of its own rather than the sibling certificate suite's, because the rule under
/// test is about the REGION a certificate is held in: a row imports through a client signing
/// for its own Region, which is what decides the ARN that service stores the certificate
/// under.
struct Emulator {
    router: MultiServiceRouter,
    callback: EmbeddedEmulator,
}

impl Emulator {
    fn new() -> Self {
        let engine: Arc<engine::InMemoryEngine> = Arc::new(engine::InMemoryEngine::new());
        let mut router = MultiServiceRouter::new();
        router.set_request_authentication(false);
        router.register_service(
            service_com_amazonaws_cloudfront_cloudfront2020_05_31::EmulatedService::new(
                Arc::clone(&engine),
            ),
        );
        router.register_service(
            service_com_amazonaws_acm_certificatemanager::EmulatedService::new(Arc::clone(
                &engine,
            )),
        );
        let callback = EmbeddedEmulator::from_router(router.clone());
        Self { router, callback }
    }

    /// The Certificate Manager client for `region`, over the in-process callback.
    fn acm(&self, region: &str) -> aws_sdk_acm::Client {
        let config = aws_sdk_acm::Config::builder()
            .behavior_version(aws_sdk_acm::config::BehaviorVersion::latest())
            .region(aws_sdk_acm::config::Region::new(region.to_string()))
            .endpoint_url(format!("https://acm.{region}.amazonaws.com"))
            .credentials_provider(self.callback.aws_credentials_provider())
            .http_client(self.callback.http_client())
            .retry_config(aws_sdk_acm::config::retry::RetryConfig::disabled())
            .timeout_config(aws_sdk_acm::config::timeout::TimeoutConfig::disabled())
            .identity_cache(aws_sdk_acm::config::IdentityCache::no_cache())
            .stalled_stream_protection(
                aws_sdk_acm::config::StalledStreamProtectionConfig::disabled(),
            )
            .build();
        aws_sdk_acm::Client::from_conf(config)
    }

    /// Bring `minted` into Certificate Manager IN `region`, through that service's own
    /// `ImportCertificate`, and report the ARN it stored the certificate under — the value
    /// `Customizations$Certificate$Arn` names it by.
    async fn import(&self, case: &str, region: &str, minted: &Minted) -> String {
        let mut request = self
            .acm(region)
            .import_certificate()
            .certificate(aws_smithy_types::Blob::new(
                minted.certificate_pem.clone().into_bytes(),
            ))
            .private_key(aws_smithy_types::Blob::new(
                minted.private_key_pem.clone().into_bytes(),
            ));
        if let Some(chain) = &minted.chain_pem {
            request = request.certificate_chain(aws_smithy_types::Blob::new(
                chain.clone().into_bytes(),
            ));
        }
        let imported = request
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case}: importing the certificate: {error:?}"));
        imported
            .certificate_arn()
            .unwrap_or_else(|| panic!("case {case}: the import reports the ARN it stored"))
            .to_string()
    }

    /// Ask Certificate Manager for a PUBLIC certificate over `domain_name`, validated by DNS,
    /// and report the ARN it stored the request under.
    async fn request(&self, case: &str, domain_name: &str) -> String {
        let requested = self
            .acm(SUPPORTED_REGION)
            .request_certificate()
            .domain_name(domain_name)
            .validation_method(aws_sdk_acm::types::ValidationMethod::Dns)
            .send()
            .await
            .unwrap_or_else(|error| {
                panic!("case {case}: requesting a certificate for {domain_name}: {error:?}")
            });
        requested
            .certificate_arn()
            .unwrap_or_else(|| panic!("case {case}: the request reports the ARN it stored"))
            .to_string()
    }

    /// Look again until Certificate Manager's own `DescribeCertificate` reports the certificate
    /// `arn` in `expected` — or [`READY_DEADLINE`] passes, which fails the case.
    ///
    /// The CONDITION is what is waited for, never a span of the host's clock.
    async fn awaited_status(&self, case: &str, arn: &str, expected: &str) {
        let deadline = Instant::now() + READY_DEADLINE;
        loop {
            let described = self
                .acm(SUPPORTED_REGION)
                .describe_certificate()
                .certificate_arn(arn)
                .send()
                .await
                .unwrap_or_else(|error| {
                    panic!("case {case}: describing the certificate {arn}: {error:?}")
                });
            let status = described
                .certificate()
                .and_then(|certificate| certificate.status())
                .map(|status| status.as_str().to_string())
                .unwrap_or_default();
            if status == expected {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case}: the certificate never reached {expected}, last status {status:?}"
            );
            ::tokio::time::sleep(POLL_INTERVAL).await;
        }
    }
}

// ---------------------------------------------------------------------------
// The certificates the rows name
// ---------------------------------------------------------------------------

/// How a row's certificate comes to be, which is what decides the three facts the rule reads.
#[derive(Clone, Copy)]
enum Staged {
    /// The row names no certificate at all: its create carries no `Customizations`.
    None,
    /// An ARN of a Certificate Manager certificate that service holds nothing under, in the
    /// supported Region: evidence of nothing, so it says nothing about the certificate behind
    /// it.
    Unheld,
    /// Material imported into Certificate Manager IN this Region, covering the row's own
    /// domain: an import leaves that service nothing to validate, so it holds the certificate
    /// as issued.
    Imported(&'static str),
    /// Material imported in the supported Region covering the WILDCARD one label above the
    /// row's own domain, which covers that domain as a TLS client matches a name.
    ImportedOverTheWildcard,
    /// Material imported in the supported Region covering ANOTHER name, so only the coverage
    /// half of the rule fails.
    ImportedOverAnotherName,
    /// A public certificate requested in the supported Region over the row's own domain, left
    /// in the status that request lands in: a name under a zone the registries reserve for
    /// documentation is one no account can publish evidence of control over, which that
    /// service refuses rather than waits on.
    Requested(&'static str),
}

/// One row: the certificate it names, whether CloudFront can present it, and whether it SERVES
/// the domain the row claims.
struct Row {
    /// What this row is, named in every assertion it makes.
    case: &'static str,
    /// Names the tenant and its domain, unique across the table.
    slug: &'static str,
    /// The registrable domain the row's own domain sits under.
    zone: &'static str,
    staged: Staged,
    /// Whether the certificate this row names is one CloudFront can present — true as well for
    /// the rows that name no certificate for it to judge.
    presentable: bool,
    /// Whether the only thing wrong with the certificate is the names it COVERS — so a call
    /// that binds no name has nothing to judge it against, while the Region it is held in and
    /// the status the holder reports are faults of the certificate itself whatever the call
    /// binds.
    coverage_only: bool,
    /// Whether that certificate can be presented FOR THE ROW'S DOMAIN: false for every row
    /// whose certificate CloudFront cannot present, and false too where there is no certificate
    /// for it to be presented. Every row's certificate is one Certificate Manager IMPORTED, so
    /// none of them proves the account's control of the name — which is what decides WHICH
    /// domain refusal the row earns.
    serves: bool,
}

/// The table the rule is asserted over.
const ROWS: &[Row] = &[
    Row {
        case: "a certificate imported in the one Region CloudFront presents from",
        slug: "tcc-east",
        zone: "example.com",
        staged: Staged::Imported(SUPPORTED_REGION),
        presentable: true,
        coverage_only: false,
        serves: true,
    },
    Row {
        case: "a wildcard certificate imported in that Region",
        slug: "tcc-wildcard",
        zone: "example.com",
        staged: Staged::ImportedOverTheWildcard,
        presentable: true,
        coverage_only: false,
        serves: true,
    },
    Row {
        case: "a certificate imported in another Region",
        slug: "tcc-west",
        zone: "example.com",
        staged: Staged::Imported("us-west-2"),
        presentable: false,
        coverage_only: false,
        serves: false,
    },
    Row {
        case: "a certificate imported in a Region of another continent",
        slug: "tcc-eu",
        zone: "example.com",
        staged: Staged::Imported("eu-west-1"),
        presentable: false,
        coverage_only: false,
        serves: false,
    },
    Row {
        case: "a certificate still waiting for its domain to be validated",
        slug: "tcc-pending",
        zone: "cf-alias-fixture.com",
        staged: Staged::Requested(STATUS_PENDING_VALIDATION),
        presentable: false,
        coverage_only: false,
        serves: false,
    },
    Row {
        case: "a request the holder could not carry out",
        slug: "tcc-failed",
        zone: "example.com",
        staged: Staged::Requested(STATUS_FAILED),
        presentable: false,
        coverage_only: false,
        serves: false,
    },
    Row {
        case: "a certificate that covers another name",
        slug: "tcc-uncovered",
        zone: "example.com",
        staged: Staged::ImportedOverAnotherName,
        presentable: false,
        coverage_only: true,
        serves: false,
    },
    Row {
        case: "an ARN Certificate Manager holds nothing under",
        slug: "tcc-unheld",
        zone: "example.com",
        staged: Staged::Unheld,
        presentable: true,
        coverage_only: false,
        serves: false,
    },
    Row {
        case: "no certificate at all",
        slug: "tcc-none",
        zone: "example.com",
        staged: Staged::None,
        presentable: true,
        coverage_only: false,
        serves: false,
    },
];

impl Row {
    /// The sentence a create of this row that asks CloudFront to obtain no certificate is
    /// refused with, in the order the two stages are judged: the CERTIFICATE's own where
    /// CloudFront cannot present what the row named, and otherwise the DOMAIN's — the
    /// requirement where the row brings no certificate at all, the sentence about a domain
    /// that was previously validated where what it brings can serve the name, and the one
    /// stating the request's domain name is not one where it cannot.
    fn refusal_sentence(&self) -> &'static str {
        if !self.presentable {
            return UNUSABLE_CERTIFICATE_SENTENCE;
        }
        if matches!(self.staged, Staged::None) {
            return MISSING_CERTIFICATE_SENTENCE;
        }
        if self.serves {
            UNVALIDATED_DOMAIN_SENTENCE
        } else {
            INVALID_DOMAIN_NAME_SENTENCE
        }
    }

    /// The one domain this row's tenant claims.
    fn domain(&self) -> String {
        format!("{}.{}", self.slug, self.zone)
    }

    /// Bring this row's certificate into Certificate Manager and report the ARN a write names
    /// it by, or `None` for the row that names no certificate.
    async fn certificate(&self, emulator: &Emulator, signer: &Authority) -> Option<String> {
        let domain = self.domain();
        match self.staged {
            Staged::None => None,
            // An ARN in the layout that service writes one in, so nothing but the account's
            // own records can tell it from one it really holds.
            Staged::Unheld => Some(format!(
                "arn:aws:acm:{SUPPORTED_REGION}:000000000000:certificate/\
                 00000000-0000-0000-0000-000000000000"
            )),
            Staged::Imported(region) => Some(
                emulator
                    .import(self.case, region, &mint(&[domain], Some(signer)))
                    .await,
            ),
            Staged::ImportedOverTheWildcard => Some(
                emulator
                    .import(
                        self.case,
                        SUPPORTED_REGION,
                        &mint(&[format!("*.{}", self.zone)], Some(signer)),
                    )
                    .await,
            ),
            Staged::ImportedOverAnotherName => Some(
                emulator
                    .import(
                        self.case,
                        SUPPORTED_REGION,
                        &mint(
                            &[format!("other-{}.{}", self.slug, self.zone)],
                            Some(signer),
                        ),
                    )
                    .await,
            ),
            Staged::Requested(status) => {
                let arn = emulator.request(self.case, &domain).await;
                // The status the holder itself reaches, waited for as a condition: what
                // CloudFront reads is that service's own record, so the case only begins once
                // that record says what the row is about.
                emulator.awaited_status(self.case, &arn, status).await;
                Some(arn)
            }
        }
    }

}

// ---------------------------------------------------------------------------
// The request documents
// ---------------------------------------------------------------------------

/// The `Customizations` element naming the ACM certificate `arn`.
fn customizations(arn: &str) -> String {
    format!(
        "<Customizations><Certificate><Arn>{}</Arn></Certificate></Customizations>",
        escape(arn)
    )
}

/// The `Domains` element naming `domain`. `DomainList`'s member carries no `xmlName`
/// (`smithy_query(query="shape",shape="DomainList")`), so the entry travels in the restXml
/// default `<member>` element.
fn domains(domain: &str) -> String {
    format!(
        "<Domains><member><Domain>{}</Domain></member></Domains>",
        escape(domain)
    )
}

/// The `CreateDistributionTenantRequest` one row submits: its own name and domain, the value
/// the distribution's one required parameter needs, the certificate it names, and — when
/// `validate_domain` — the request that asks CloudFront to validate that domain.
fn create_xml(
    distribution_id: &str,
    name: &str,
    domain: &str,
    certificate_arn: Option<&str>,
    validate_domain: bool,
) -> String {
    format!(
        "<CreateDistributionTenantRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <DistributionId>{}</DistributionId><Name>{}</Name>{}\
         <Parameters><member><Name>tenantName</Name><Value>{}</Value></member></Parameters>\
         {}{}</CreateDistributionTenantRequest>",
        escape(distribution_id),
        escape(name),
        domains(domain),
        escape(name),
        certificate_arn.map(customizations).unwrap_or_default(),
        if validate_domain {
            managed_certificate_request()
        } else {
            String::new()
        }
    )
}

/// `GET /2020-05-31/distribution-tenant/{Identifier}`.
async fn get_tenant(router: &MultiServiceRouter, identifier: &str) -> Answer {
    call(
        router,
        "GET",
        &format!(
            "/{API_VERSION}/distribution-tenant/{}",
            encode_label(identifier)
        ),
        None,
        None,
    )
    .await
}

/// Assert `answer` is the modelled refusal carrying `expected`.
fn assert_refused(answer: &Answer, case: &str, context: &str, expected: &str) {
    assert_eq!(
        answer.status, 400,
        "case {case} ({context}): expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        INVALID_ARGUMENT,
        "case {case} ({context}): expected {INVALID_ARGUMENT}, got {:?} in {}",
        answer.error_code(),
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, expected,
        "case {case} ({context}): expected the sentence {expected:?}, got {message:?}"
    );
}

/// The ARN a read of the tenant reports in `Customizations$Certificate$Arn`, or `None` where
/// the record names no certificate.
fn reported_certificate(answer: &Answer) -> Option<String> {
    answer
        .root()
        .text_at("Customizations/Certificate/Arn")
        .map(str::to_string)
}

/// The domains a read of the tenant reports, in the order the record holds them.
/// `DomainList`'s member carries no `xmlName`, so each association travels in the restXml
/// default `<member>` element ([`domains`] writes the same shape).
fn reported_domains(answer: &Answer) -> Vec<String> {
    match answer.root().at("Domains") {
        Some(wrapper) => wrapper
            .children_named("member")
            .iter()
            .filter_map(|association| association.text_at("Domain"))
            .map(str::to_string)
            .collect(),
        None => Vec::new(),
    }
}

/// The tenant NAMES one listing reported — the member a create names a tenant by.
fn listed_names(answer: &Answer) -> Vec<String> {
    summaries(answer)
        .iter()
        .filter_map(|summary| summary.text_at("Name"))
        .map(str::to_string)
        .collect()
}

// ---------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------

/// A create that asks CloudFront to obtain no certificate is judged on the CERTIFICATE it
/// named first — a certificate CloudFront cannot present is refused with the certificate
/// sentence whether or not the call also asks CloudFront to obtain one — and then on its
/// DOMAIN, because nothing below proves the account controls the name: every certificate here
/// is one Certificate Manager imported, and an import validates no domain. WHICH domain
/// refusal says what the call did bring for the name — the requirement where it brings no
/// certificate at all, the sentence about a domain that was previously validated where
/// CloudFront can present what it brought, and the one stating the request's domain name is
/// not one where it cannot. Nothing is persisted either way.
#[tokio::test]
async fn a_create_judges_the_certificate_it_named_and_then_the_domain() {
    let emulator = Emulator::new();
    let signer = authority();
    let distribution_id = multi_tenant_distribution(&emulator.router, "ref-tcc-order").await;

    for row in ROWS {
        let case = row.case;
        let arn = row.certificate(&emulator, &signer).await;
        let answer = create_distribution_tenant(
            &emulator.router,
            &create_xml(
                &distribution_id,
                row.slug,
                &row.domain(),
                arn.as_deref(),
                false,
            ),
        )
        .await;

        let expected = row.refusal_sentence();
        assert_refused(&answer, case, "CreateDistributionTenant", expected);

        // Nothing was written: no tenant under the name the refused create named.
        let read = get_tenant(&emulator.router, row.slug).await;
        assert_eq!(
            read.status, 404,
            "case {case}: expected the refused create to have stored nothing, got {} with {}",
            read.status, read.raw
        );
    }
}

/// The same table with the create asking CloudFront to validate its domain: the certificate is
/// judged all the same, so a certificate CloudFront cannot present is still refused with the
/// certificate sentence — and a create naming one it can present is accepted and reports that
/// very ARN back through the member it was named in.
#[tokio::test]
async fn a_create_admits_only_a_certificate_cloudfront_can_present() {
    let emulator = Emulator::new();
    let signer = authority();
    let distribution_id = multi_tenant_distribution(&emulator.router, "ref-tcc-create").await;

    for row in ROWS {
        let case = row.case;
        let arn = row.certificate(&emulator, &signer).await;
        let answer = create_distribution_tenant(
            &emulator.router,
            &create_xml(
                &distribution_id,
                row.slug,
                &row.domain(),
                arn.as_deref(),
                true,
            ),
        )
        .await;

        if !row.presentable {
            assert_refused(
                &answer,
                case,
                "CreateDistributionTenant",
                UNUSABLE_CERTIFICATE_SENTENCE,
            );
            let read = get_tenant(&emulator.router, row.slug).await;
            assert_eq!(
                read.status, 404,
                "case {case}: expected the refused create to have stored nothing, got {} with {}",
                read.status, read.raw
            );
            continue;
        }

        assert_eq!(
            answer.status, 201,
            "case {case}: expected HTTP 201 from CreateDistributionTenant, got {} with {}",
            answer.status, answer.raw
        );
        let read = get_tenant(&emulator.router, row.slug).await;
        assert_eq!(
            read.status, 200,
            "case {case}: expected the created tenant to be readable, got {} with {}",
            read.status, read.raw
        );
        assert_eq!(
            reported_certificate(&read),
            arn,
            "case {case}: expected the tenant to report the certificate {arn:?}, got {:?} in {}",
            reported_certificate(&read),
            read.raw
        );
    }
}

/// The same judgement on the way IN to a stored tenant: an update naming a certificate
/// CloudFront cannot present is refused with the certificate sentence and leaves the tenant at
/// the version and the customization it had, and one naming a certificate CloudFront can
/// present over the domains the update states is admitted and reported back.
#[tokio::test]
async fn an_update_admits_only_a_certificate_cloudfront_can_present() {
    let emulator = Emulator::new();
    let signer = authority();
    let distribution_id = multi_tenant_distribution(&emulator.router, "ref-tcc-update").await;

    for row in ROWS {
        let case = row.case;
        let domain = row.domain();
        // Each row updates a tenant of its own, created with its domain validated by CloudFront
        // and no certificate customization at all, so what a refused update did not write is
        // visible as the member it left empty.
        let created = create_distribution_tenant(
            &emulator.router,
            &create_xml(&distribution_id, row.slug, &domain, None, true),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case {case}: expected the subject tenant to be created, got {} with {}",
            created.status, created.raw
        );
        let id = created.root().text_at("Id").unwrap_or_default().to_string();
        let etag = created.header("etag").to_string();

        let arn = row.certificate(&emulator, &signer).await;
        let Some(arn) = arn else {
            // The row that names no certificate has no update to judge.
            continue;
        };
        // The update RESTATES the one domain the tenant already holds, so the certificate is
        // judged over a domain this call binds while the domains themselves need no new proof.
        let body = update_xml(&format!("{}{}", domains(&domain), customizations(&arn)));
        let answer = update_tenant(&emulator.router, &id, &body, Some(&etag)).await;

        if !row.presentable {
            assert_refused(
                &answer,
                case,
                "UpdateDistributionTenant",
                UNUSABLE_CERTIFICATE_SENTENCE,
            );
            // The same certificate on an update that states NO domains at all: it binds no
            // name, so the names the certificate COVERS have nothing to be judged against — but
            // the Region it is held in and the status its holder reports are faults of the
            // certificate itself, which that update is refused for all the same.
            let no_domains = update_xml(&customizations(&arn));
            let without_domains =
                update_tenant(&emulator.router, &id, &no_domains, Some(&etag)).await;
            if row.coverage_only {
                assert_eq!(
                    without_domains.status, 200,
                    "case {case} (UpdateDistributionTenant stating no domains): expected HTTP \
                     200, got {} with {}",
                    without_domains.status, without_domains.raw
                );
            } else {
                assert_refused(
                    &without_domains,
                    case,
                    "UpdateDistributionTenant stating no domains",
                    UNUSABLE_CERTIFICATE_SENTENCE,
                );
                let read = get_tenant(&emulator.router, &id).await;
                assert_eq!(
                    reported_certificate(&read),
                    None,
                    "case {case}: expected the refused update to leave the tenant without a \
                     certificate, got {:?}",
                    reported_certificate(&read)
                );
                assert_eq!(
                    read.header("etag"),
                    etag,
                    "case {case}: expected the refused update to leave the version at {etag:?}, \
                     got {:?}",
                    read.header("etag")
                );
            }
            continue;
        }

        assert_eq!(
            answer.status, 200,
            "case {case}: expected HTTP 200 from UpdateDistributionTenant, got {} with {}",
            answer.status, answer.raw
        );
        let read = get_tenant(&emulator.router, &id).await;
        assert_eq!(
            reported_certificate(&read),
            Some(arn.clone()),
            "case {case}: expected the tenant to report the certificate {arn:?}, got {:?} in {}",
            reported_certificate(&read),
            read.raw
        );
    }
}

/// The zone the walk below claims its one domain under: a name ACM can be asked to validate,
/// so a request over it is left waiting for its domain rather than refused — the registries
/// reserve `example.com` and its siblings for documentation, and no account can publish
/// evidence of control under them
/// (`service_com_amazonaws_acm_certificatemanager::state::RESERVED_SECOND_LEVEL_NAMES`).
const FLOW_ZONE: &str = "cf-alias-fixture.com";

/// The one tenant name and domain label the walk below submits, in every leg.
const FLOW_SLUG: &str = "tcc-flow";

/// ONE request, varied along the CERTIFICATE alone: the same distribution, the same tenant
/// name and the same domain, so what differs between the answers is only the certificate the
/// call named. The Region the certificate is held in and the status its holder reports are
/// faults of the certificate itself, answered with the certificate sentence; a certificate
/// CloudFront CAN present leaves the certificate usable and the DOMAIN unproven, answered with
/// the sentence about a domain that was previously validated.
const FLOW: &[Row] = &[
    Row {
        case: "the same request naming a certificate held outside the supported Region",
        slug: FLOW_SLUG,
        zone: FLOW_ZONE,
        staged: Staged::Imported("us-west-2"),
        presentable: false,
        coverage_only: false,
        serves: false,
    },
    Row {
        case: "the same request naming a certificate still waiting for its domain",
        slug: FLOW_SLUG,
        zone: FLOW_ZONE,
        staged: Staged::Requested(STATUS_PENDING_VALIDATION),
        presentable: false,
        coverage_only: false,
        serves: false,
    },
    Row {
        case: "the same request naming an issued certificate of the supported Region",
        slug: FLOW_SLUG,
        zone: FLOW_ZONE,
        staged: Staged::Imported(SUPPORTED_REGION),
        presentable: true,
        coverage_only: false,
        serves: true,
    },
];

/// The two stages stay DISTINGUISHABLE across one request's certificate: a tenant create whose
/// certificate CloudFront cannot present is refused about the CERTIFICATE, the same create
/// naming one it can present is refused about the DOMAIN, and neither refusal leaves a tenant
/// in the account's own listing of the distribution's tenants. The name and the domain both
/// legs were refused for are then taken by a create that asks CloudFront to validate the domain
/// instead of naming a certificate, which reads back carrying exactly that domain — so the
/// refusals withheld the name and the domain from nothing.
#[tokio::test]
async fn one_requests_certificate_and_domain_refusals_stay_distinguishable() {
    let emulator = Emulator::new();
    let signer = authority();
    let distribution_id = multi_tenant_distribution(&emulator.router, "ref-tcc-flow").await;
    let domain = format!("{FLOW_SLUG}.{FLOW_ZONE}");

    for row in FLOW {
        let case = row.case;
        let arn = row.certificate(&emulator, &signer).await;
        let answer = create_distribution_tenant(
            &emulator.router,
            &create_xml(&distribution_id, FLOW_SLUG, &domain, arn.as_deref(), false),
        )
        .await;
        assert_refused(
            &answer,
            case,
            "CreateDistributionTenant",
            row.refusal_sentence(),
        );

        // The account's own listing of the tenants associated with this distribution holds
        // nothing the refused create named.
        let listed = list_tenants(
            &emulator.router,
            &list_body(Some((Some(&distribution_id), None)), None, None),
        )
        .await;
        assert_eq!(
            listed.status, 200,
            "case {case}: expected HTTP 200 from ListDistributionTenants, got {} with {}",
            listed.status, listed.raw
        );
        let names = listed_names(&listed);
        assert!(
            !names.iter().any(|listed| listed == FLOW_SLUG),
            "case {case}: expected the refused create to leave no tenant named {FLOW_SLUG:?}, \
             got {names:?}"
        );
    }

    // The same name and the same domain, with CloudFront asked to validate the domain and no
    // certificate named at all: admitted, and the record reports the domain it bound.
    let created = create_distribution_tenant(
        &emulator.router,
        &create_xml(&distribution_id, FLOW_SLUG, &domain, None, true),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case the same request asking CloudFront to validate the domain: expected HTTP 201, got \
         {} with {}",
        created.status, created.raw
    );
    let read = get_tenant(&emulator.router, FLOW_SLUG).await;
    assert_eq!(
        read.status, 200,
        "case the same request asking CloudFront to validate the domain: expected the tenant to \
         be readable, got {} with {}",
        read.status, read.raw
    );
    assert_eq!(
        reported_domains(&read),
        vec![domain.clone()],
        "case the same request asking CloudFront to validate the domain: expected the tenant to \
         report the domain {domain:?}, got {:?} in {}",
        reported_domains(&read),
        read.raw
    );
}
