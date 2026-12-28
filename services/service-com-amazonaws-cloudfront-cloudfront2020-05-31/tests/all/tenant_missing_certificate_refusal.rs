// SPDX-License-Identifier: CC0-1.0

//! WHICH of CloudFront's three refusals a distribution tenant write that claims a domain
//! nothing proves the account's control of is answered with, end to end over HTTP.
//!
//! RULE: a tenant is bound to a domain only where the account's control of it is proven, and a
//! write that claims one it cannot see proven is refused `InvalidArgument` (HTTP 400,
//! `smithy_query(query="operation",operation="CreateDistributionTenant")`) in the wording that
//! states what the call BROUGHT for the name:
//!
//! * nothing at all — no certificate on the tenant, none on the distribution it is created
//!   under, and no `ManagedCertificateRequest` to mint one — is told the requirement it has
//!   not met, the sentence the domain-conflict listing states for the same want;
//! * a certificate CloudFront can present for the name leaves the certificate usable and the
//!   DOMAIN unproven, which is the sentence about a domain that was previously validated;
//! * anything else it named, which cannot serve the name, earns the sentence stating the
//!   request's domain name is not one.
//!
//! The sibling suite [`crate::tenant_customization_certificate`] asserts the certificate half
//! of that chain over every state a Certificate Manager certificate can be in; the rows here
//! differ along what the write brings for the name at all: nothing, a certificate on the
//! DISTRIBUTION rather than on the tenant, an ARN the holder resolves nothing for, and a
//! request that asks CloudFront to validate the domain itself (the control, which is served).
//!
//! Every call goes over the wire through the shared harness, so what is asserted is the HTTP
//! behaviour and not a direct call into a handler.

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{
    call, create_distribution, emulator, Answer, API_VERSION, CUSTOM_VIEWER_CERTIFICATE,
};
use crate::distribution_tenant_lifecycle::{
    create_distribution_tenant, encode_label, escape, managed_certificate_request,
};

/// The code every refusal here travels under, and the status the model gives it
/// (`smithy_query(query="operation",operation="CreateDistributionTenant")` -> `InvalidArgument`,
/// httpError 400).
const INVALID_ARGUMENT: &str = "InvalidArgument";

/// The sentence a write that brings NO certificate at all for the domain it claims is refused
/// with, written out as the LITERAL the service answers: fixed text with no variable parts, so
/// neither the domain claimed nor the distribution named reaches it.
const MISSING_CERTIFICATE_SENTENCE: &str =
    "There must be at least one certificate in the distribution tenant or distribution, or \
     there must be a managed certificate request";

/// The sentence a write that brings something unable to serve the domain it claims is refused
/// with. A literal here for the same reason.
const INVALID_DOMAIN_NAME_SENTENCE: &str = "The request contains an invalid domain name.";

/// A multi-tenant `DistributionConfig` for `reference`, carrying `extra` at the configuration
/// level — the viewer certificate a row needs on the DISTRIBUTION, or nothing.
fn multi_tenant_config(reference: &str, extra: &str) -> String {
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>a.example.com</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <CachePolicyId>658327ea-f89d-4fab-a63d-7e88639e58f6</CachePolicyId>\
         </DefaultCacheBehavior>\
         <Comment>{reference}</Comment><Enabled>true</Enabled>\
         <ConnectionMode>tenant-only</ConnectionMode>{extra}\
         </DistributionConfig>"
    )
}

/// Create a multi-tenant distribution for `reference` and answer its id.
async fn distribution(router: &MultiServiceRouter, reference: &str, extra: &str) -> String {
    let created = create_distribution(router, &multi_tenant_config(reference, extra)).await;
    assert_eq!(
        created.status, 201,
        "case {reference}: expected the multi-tenant distribution to be created, got {} with {}",
        created.status, created.raw
    );
    created
        .root()
        .text_at("Id")
        .unwrap_or_else(|| panic!("case {reference}: the create carries no Id"))
        .to_string()
}

/// The `CreateDistributionTenantRequest` one row submits.
fn create_xml(
    distribution_id: &str,
    name: &str,
    domain: &str,
    certificate_arn: Option<&str>,
    validate_domain: bool,
) -> String {
    let customizations = certificate_arn
        .map(|arn| {
            format!(
                "<Customizations><Certificate><Arn>{}</Arn></Certificate></Customizations>",
                escape(arn)
            )
        })
        .unwrap_or_default();
    format!(
        "<CreateDistributionTenantRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <DistributionId>{}</DistributionId><Name>{}</Name>\
         <Domains><member><Domain>{}</Domain></member></Domains>\
         {}{}</CreateDistributionTenantRequest>",
        escape(distribution_id),
        escape(name),
        escape(domain),
        customizations,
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

/// An ARN in the layout Certificate Manager writes one in, which that service holds nothing
/// under: evidence of nothing, so it says nothing about the certificate behind it.
const UNHELD_CERTIFICATE_ARN: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/00000000-0000-0000-0000-000000000000";

/// RULE: the refusal of a tenant write over a domain nothing proves states what the call
/// brought for the name — and a call that asks CloudFront to validate the domain is served.
#[tokio::test]
async fn a_tenant_write_over_an_unproven_domain_states_what_it_brought() {
    let router = emulator();
    // Two distributions: one carrying no certificate of its own, and one that does.
    let bare = distribution(&router, "ref-missing-certificate-bare", "").await;
    let certified = distribution(
        &router,
        "ref-missing-certificate-certified",
        CUSTOM_VIEWER_CERTIFICATE,
    )
    .await;

    // (case, the distribution, the tenant's own certificate, the expected sentence)
    let rows: Vec<(&str, &str, Option<&str>, &str)> = vec![
        (
            "tmc-nothing",
            bare.as_str(),
            None,
            MISSING_CERTIFICATE_SENTENCE,
        ),
        (
            "tmc-distribution-certificate",
            certified.as_str(),
            None,
            INVALID_DOMAIN_NAME_SENTENCE,
        ),
        (
            "tmc-unheld-arn",
            bare.as_str(),
            Some(UNHELD_CERTIFICATE_ARN),
            INVALID_DOMAIN_NAME_SENTENCE,
        ),
    ];

    for (case, distribution_id, certificate_arn, expected) in rows {
        let domain = format!("{case}.example.com");
        let answer = create_distribution_tenant(
            &router,
            &create_xml(distribution_id, case, &domain, certificate_arn, false),
        )
        .await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected HTTP 400, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            INVALID_ARGUMENT,
            "case {case}: expected {INVALID_ARGUMENT}, got {:?} in {}",
            answer.error_code(),
            answer.raw
        );
        let message = answer.root().find_text("Message").unwrap_or_default();
        assert_eq!(
            message, expected,
            "case {case}: expected the sentence {expected:?}, got {message:?}"
        );
        // Nothing was written: no tenant under the name the refused create named.
        let read = get_tenant(&router, case).await;
        assert_eq!(
            read.status, 404,
            "case {case}: expected the refused create to have stored nothing, got {} with {}",
            read.status, read.raw
        );
    }

    // The control: the SAME create, asking CloudFront to validate the domain itself, is
    // served — so every refusal above is about what the call brought for the name and not
    // about the name or the distribution.
    let case = "tmc-validated";
    let domain = format!("{case}.example.com");
    let served = create_distribution_tenant(
        &router,
        &create_xml(&bare, case, &domain, None, true),
    )
    .await;
    assert_eq!(
        served.status, 201,
        "case {case}: expected HTTP 201 from CreateDistributionTenant, got {} with {}",
        served.status, served.raw
    );
    let read = get_tenant(&router, case).await;
    assert_eq!(
        read.status, 200,
        "case {case}: expected the created tenant to be readable, got {} with {}",
        read.status, read.raw
    );
    assert_eq!(
        read.root().find_text("Domain"),
        Some(domain.as_str()),
        "case {case}: expected the tenant to report the domain it was created with, got {}",
        read.raw
    );
}
