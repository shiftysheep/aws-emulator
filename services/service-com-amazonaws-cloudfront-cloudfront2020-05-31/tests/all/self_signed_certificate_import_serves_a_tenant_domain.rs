// SPDX-License-Identifier: CC0-1.0

//! What an IMPORTED, self-signed Certificate Manager certificate does for a distribution
//! tenant's domain, end to end over HTTP.
//!
//! Certificate Manager is mounted beside CloudFront on the same engine, so the certificate each
//! case names is one this suite really brought into that service through its own
//! `ImportCertificate` (material built here with `rcgen`, through
//! [`crate::viewer_certificate_resolution`]'s minting helpers), and the facts CloudFront reads
//! — the Region it is held in, the status that service reports and the names it covers — are
//! that service's own records.
//!
//! RULE: an import performs no domain validation and signs nothing above the leaf, so a
//! SELF-SIGNED imported certificate is held exactly as any other imported one is: `ISSUED`, in
//! the Region it was imported into, covering the names it carries — and it establishes NOTHING
//! about who controls those names, which is why a tenant create that brings only one is
//! refused. WHICH refusal it earns is what the import left usable: imported into the
//! Region CloudFront presents from, over the name claimed, the certificate can be presented, so
//! what is left unproven is the DOMAIN and the sentence is the one about a domain that was
//! previously validated; imported anywhere else it cannot be presented at all, which is a fault
//! of the CERTIFICATE and is refused with the certificate's own sentence.
//!
//! The rows differ along the Region the identical material is imported into; the name claimed
//! is the name the certificate carries in every one of them, so nothing but the Region decides
//! which refusal the call earns. The table in [`crate::tenant_customization_certificate`] spans
//! the rest of the rule (the status, the coverage and a certificate CloudFront holds nothing
//! for), and [`crate::tenant_domain_admission`] spans what DOES admit a domain.
//!
//! The wire harness is [`crate::distribution_lifecycle`]'s and the tenant helpers are
//! [`crate::distribution_tenant_lifecycle`]'s, reused rather than copied.

use std::sync::Arc;

use smithy_server_runtime::{EmbeddedEmulator, MultiServiceRouter};

use crate::distribution_lifecycle::{Answer, API_VERSION};
use crate::distribution_tenant_lifecycle::{
    create_distribution_tenant, encode_label, escape, multi_tenant_distribution,
};
use crate::viewer_certificate_resolution::mint;

/// The one Region CloudFront presents a Certificate Manager certificate from: "CloudFront only
/// supports ACM certificates in the US East (N. Virginia) Region (`us-east-1`)"
/// (`smithy_query(query="shape",shape="ViewerCertificate")`).
const SUPPORTED_REGION: &str = "us-east-1";

/// The sentence a create whose certificate CAN be presented for the name is refused with when
/// nothing proves the account controls that name, written out as the literal the service
/// answers: entirely fixed text, naming neither the domain submitted nor the certificate.
const UNVALIDATED_DOMAIN_SENTENCE: &str = "The specified domain isn't valid. Specify a domain \
     that was previously validated and try again.";

/// The sentence a create whose certificate CloudFront cannot present at all is refused with:
/// the fault is the certificate's own, whatever its domain proves. A literal here for the same
/// reason.
const UNUSABLE_CERTIFICATE_SENTENCE: &str = "The specified SSL certificate doesn't exist, isn't \
     in us-east-1 region, isn't valid, or doesn't include a valid certificate chain.";

/// CloudFront beside the service that holds the certificates, over ONE shared engine, with a
/// callback into the same router so the import goes through that service's own API.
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

    /// Import a SELF-SIGNED leaf covering `domain` into Certificate Manager in `region` — no
    /// chain at all, which is what a client generating its own certificate brings — and report
    /// the ARN that service stored it under.
    async fn import_self_signed(&self, case: &str, region: &str, domain: &str) -> String {
        let minted = mint(std::slice::from_ref(&domain.to_string()), None);
        let imported = self
            .acm(region)
            .import_certificate()
            .certificate(aws_smithy_types::Blob::new(
                minted.certificate_pem.clone().into_bytes(),
            ))
            .private_key(aws_smithy_types::Blob::new(
                minted.private_key_pem.clone().into_bytes(),
            ))
            .send()
            .await
            .unwrap_or_else(|error| panic!("case {case}: importing the certificate: {error:?}"));
        imported
            .certificate_arn()
            .unwrap_or_else(|| panic!("case {case}: the import reports the ARN it stored"))
            .to_string()
    }
}

/// `GET /2020-05-31/distribution-tenant/{Identifier}`.
async fn get_tenant(router: &MultiServiceRouter, identifier: &str) -> Answer {
    crate::distribution_lifecycle::call(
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

/// The `CreateDistributionTenantRequest` a case submits: one domain, the value the
/// distribution's one required parameter needs, the certificate it names, and the `Enabled`
/// the caller states.
fn create_xml(distribution_id: &str, name: &str, domain: &str, certificate_arn: &str) -> String {
    format!(
        "<CreateDistributionTenantRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <DistributionId>{}</DistributionId><Name>{}</Name>\
         <Domains><member><Domain>{}</Domain></member></Domains>\
         <Parameters><member><Name>tenantName</Name><Value>{}</Value></member></Parameters>\
         <Enabled>false</Enabled>\
         <Customizations><Certificate><Arn>{}</Arn></Certificate></Customizations>\
         </CreateDistributionTenantRequest>",
        escape(distribution_id),
        escape(name),
        escape(domain),
        escape(name),
        escape(certificate_arn),
    )
}

/// One row: the Region the identical self-signed material is imported into, and the sentence
/// the create naming it earns.
struct Row {
    case: &'static str,
    name: &'static str,
    region: &'static str,
    /// Whether CloudFront can present the import for the name claimed, which is what decides
    /// WHICH sentence the call earns: the certificate's own where it cannot, and the domain's
    /// where it can.
    presentable: bool,
}

/// The table: the Region CloudFront presents from, and two it does not.
const ROWS: &[Row] = &[
    Row {
        case: "imported into the Region CloudFront presents from",
        name: "self-signed-east",
        region: SUPPORTED_REGION,
        presentable: true,
    },
    Row {
        case: "imported into another Region of the same partition",
        name: "self-signed-west",
        region: "us-west-2",
        presentable: false,
    },
    Row {
        case: "imported into a Region of another continent",
        name: "self-signed-eu",
        region: "eu-west-1",
        presentable: false,
    },
];

/// A self-signed certificate an import holds proves nothing about the names it carries, so a
/// tenant create that brings only one is refused and stores nothing — about its DOMAIN, under
/// the sentence about a domain that was previously validated, where CloudFront can present the
/// import, and about the CERTIFICATE where it cannot present it at all.
#[tokio::test]
async fn a_self_signed_import_proves_no_tenant_domain() {
    let emulator = Emulator::new();
    let distribution_id = multi_tenant_distribution(&emulator.router, "ref-self-signed").await;

    for row in ROWS {
        let case = row.case;
        let domain = format!("{}.example.com", row.name);
        let arn = emulator
            .import_self_signed(case, row.region, &domain)
            .await;
        let answer = create_distribution_tenant(
            &emulator.router,
            &create_xml(&distribution_id, row.name, &domain, &arn),
        )
        .await;

        let expected = if row.presentable {
            UNVALIDATED_DOMAIN_SENTENCE
        } else {
            UNUSABLE_CERTIFICATE_SENTENCE
        };
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            "InvalidArgument",
            "case {case}: expected InvalidArgument, got {:?} in {}",
            answer.error_code(),
            answer.raw
        );
        let message = answer.root().find_text("Message").unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {case}: expected the sentence {expected:?}, got {message:?}"
        );
        let read = get_tenant(&emulator.router, row.name).await;
        assert_eq!(
            read.status, 404,
            "case {case}: expected the refused create to have stored nothing, got {} with {}",
            read.status, read.raw
        );
    }
}
