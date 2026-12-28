// SPDX-License-Identifier: CC0-1.0

//! The certificate a `ViewerCertificate` names by `IAMCertificateId` is RESOLVED in the
//! account's server-certificate directory, end to end over HTTP.
//!
//! RULE: `ViewerCertificate$IAMCertificateId` is "the ID of the certificate that you want to
//! use" "stored in IAM" (`smithy_query(query="shape",shape="ViewerCertificate")`), so the member
//! names a resource of ANOTHER service — the one `UploadServerCertificate` writes and
//! `ListServerCertificates` reports. That service holds the account's server certificates in
//! full, so an id it holds nothing under names no certificate at all and the configuration is
//! refused with `InvalidViewerCertificate` (HTTP 400) under the one sentence CloudFront states
//! for a certificate it will not present. An id it DOES hold is the certificate the distribution
//! is served under, and the configuration is stored.
//!
//! The question is asked of the certificate itself, so it does not depend on what the
//! configuration claims: a distribution that declares no alternate domain name at all, and a
//! multi-tenant one — whose domains are its tenants' — are judged the same way, on every path
//! that stores a configuration.
//!
//! What the rows span: an id the directory holds and one it does not, against a configuration
//! that claims an alternate domain name, one that claims none and one that is multi-tenant; both
//! create paths; and the update path, where the refused write leaves the stored certificate in
//! place.
//!
//! Identity and Access Management is mounted beside CloudFront on the SAME engine (the
//! [`crate::distribution_lifecycle`] harness), and the certificate these cases name is one this
//! suite really uploaded through that service's own API, built from real X.509 material — so
//! what the handler reads comes from that service's own record rather than from anything this
//! suite told CloudFront.

use smithy_server_runtime::MultiServiceRouter;

use crate::distribution_lifecycle::{
    create_distribution, emulator, get_distribution, update_distribution,
    uploaded_server_certificate, Answer, API_VERSION,
};

/// The sentence CloudFront refuses a certificate it will not present with, written out as the
/// service emits it: fixed text enumerating the conditions that put a certificate outside what
/// CloudFront serves, with no part of the request in it.
const UNUSABLE_CERTIFICATE: &str = "The specified SSL certificate doesn't exist, isn't in \
                                    us-east-1 region, isn't valid, or doesn't include a valid \
                                    certificate chain.";

/// A server certificate id in the form Identity and Access Management mints one in, which that
/// service holds nothing under.
const UNHELD_CERTIFICATE_ID: &str = "ASCAEXAMPLE0EXAMPLE00";

/// The alternate domain name the aliased rows claim, which the uploaded certificate covers.
const ALIAS: &str = "viewer-certificate-resolution.example.com";

/// What a row's configuration claims beside the certificate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Claim {
    /// A standard distribution serving one alternate domain name of the caller's.
    Aliased,
    /// A standard distribution claiming no alternate domain name at all.
    Bare,
    /// A multi-tenant distribution, whose domains are its tenants' rather than its own.
    MultiTenant,
}

/// The `DistributionConfig` for `reference`: the certificate `certificate_id` under the claim
/// `claim`.
fn config_xml(reference: &str, certificate_id: &str, claim: Claim) -> String {
    let aliases = if claim == Claim::Aliased {
        format!("<Aliases><Quantity>1</Quantity><Items><CNAME>{ALIAS}</CNAME></Items></Aliases>")
    } else {
        String::new()
    };
    // `PriceClass` "only supports standard distributions", so only a standard configuration
    // states it.
    let price_class = if claim == Claim::MultiTenant {
        ""
    } else {
        "<PriceClass>PriceClass_All</PriceClass>"
    };
    let tenancy = if claim == Claim::MultiTenant {
        "<ConnectionMode>tenant-only</ConnectionMode>"
    } else {
        "<ConnectionMode>direct</ConnectionMode>"
    };
    format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>{aliases}\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>origin.example.com</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <CachePolicyId>658327ea-f89d-4fab-a63d-7e88639e58f6</CachePolicyId>\
         </DefaultCacheBehavior>\
         <Comment>{reference}</Comment>{price_class}\
         <Enabled>true</Enabled>\
         <ViewerCertificate><IAMCertificateId>{certificate_id}</IAMCertificateId>\
         <SSLSupportMethod>sni-only</SSLSupportMethod>\
         <MinimumProtocolVersion>TLSv1.2_2021</MinimumProtocolVersion></ViewerCertificate>\
         {tenancy}</DistributionConfig>"
    )
}

/// `POST /2020-05-31/distribution?WithTags`, the second create path.
async fn create_distribution_with_tags(router: &MultiServiceRouter, config: &str) -> Answer {
    crate::distribution_lifecycle::call(
        router,
        "POST",
        &format!("/{API_VERSION}/distribution?WithTags"),
        Some(&format!(
            "<DistributionConfigWithTags \
             xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">{config}<Tags/>\
             </DistributionConfigWithTags>"
        )),
        None,
    )
    .await
}

/// Assert `answer` is the refusal a certificate CloudFront will not present earns, and that it
/// created nothing.
fn assert_refused(case: &str, path: &str, answer: &Answer) {
    assert_eq!(
        answer.status, 400,
        "case {case:?} ({path}): expected HTTP 400, got {} with {}",
        answer.status, answer.raw
    );
    assert_eq!(
        answer.error_code(),
        "InvalidViewerCertificate",
        "case {case:?} ({path}): expected InvalidViewerCertificate, got {:?} with {}",
        answer.error_code(),
        answer.raw
    );
    let message = answer.root().find_text("Message").unwrap_or_default();
    assert_eq!(
        message, UNUSABLE_CERTIFICATE,
        "case {case:?} ({path}): expected {UNUSABLE_CERTIFICATE:?}, got {message:?}"
    );
    assert!(
        !message.contains(UNHELD_CERTIFICATE_ID),
        "case {case:?} ({path}): the sentence carries no part of the request, but it names the \
         certificate: {message:?}"
    );
    assert!(
        answer.root().find_text("Id").is_none(),
        "case {case:?} ({path}): a refused create mints no distribution, got {}",
        answer.raw
    );
}

/// RULE: an `IAMCertificateId` the account's directory holds nothing under is refused, whatever
/// the configuration claims and on either create path; one it holds is stored.
#[tokio::test]
async fn a_distribution_is_served_only_under_a_server_certificate_the_account_holds() {
    let router = emulator();
    let held = uploaded_server_certificate(
        &router,
        "a certificate the account holds",
        "viewer-certificate-resolution",
        &[ALIAS.to_string()],
    )
    .await;

    for (position, path) in ["CreateDistribution", "CreateDistributionWithTags"]
        .into_iter()
        .enumerate()
    {
        for claim in [Claim::Aliased, Claim::Bare, Claim::MultiTenant] {
            for (case, certificate_id, refused) in [
                (
                    "an id the directory holds nothing under",
                    UNHELD_CERTIFICATE_ID.to_string(),
                    true,
                ),
                (
                    "the id of a certificate the account uploaded",
                    held.clone(),
                    false,
                ),
            ] {
                // An alternate domain name is claimed by ONE distribution, so only the aliased
                // rows that are ACCEPTED may claim it: an aliased row is run on one create path
                // only, and the second path's aliased row is the refused one.
                if claim == Claim::Aliased && !refused && position > 0 {
                    continue;
                }
                let case = format!("{case} on a {claim:?} configuration");
                let reference = format!("viewer-certificate-{position}-{claim:?}-{refused}")
                    .to_lowercase();
                let document = config_xml(&reference, &certificate_id, claim);
                let answer = match position {
                    0 => create_distribution(&router, &document).await,
                    _ => create_distribution_with_tags(&router, &document).await,
                };
                if refused {
                    assert_refused(&case, path, &answer);
                    continue;
                }
                assert_eq!(
                    answer.status, 201,
                    "case {case:?} ({path}): expected HTTP 201, got {} with {}",
                    answer.status, answer.raw
                );
                // ROUND TRIP: the stored distribution is served under the certificate named.
                let id = answer.root().find_text("Id").unwrap_or_default().to_string();
                let read = get_distribution(&router, &id).await;
                assert_eq!(
                    read.root()
                        .text_at("DistributionConfig/ViewerCertificate/IAMCertificateId"),
                    Some(held.as_str()),
                    "case {case:?} ({path}): expected the stored certificate to be the one \
                     named, got {}",
                    read.raw
                );
            }
        }
    }
}

/// RULE: the same reading on the UPDATE path — a distribution cannot be moved onto a
/// certificate the account does not hold, and the refused update changes nothing.
#[tokio::test]
async fn an_update_cannot_move_a_distribution_onto_a_certificate_nothing_holds() {
    let router = emulator();
    let held = uploaded_server_certificate(
        &router,
        "the certificate the distribution is created under",
        "viewer-certificate-update",
        &[ALIAS.to_string()],
    )
    .await;

    let reference = "viewer-certificate-update";
    let created = create_distribution(&router, &config_xml(reference, &held, Claim::Aliased)).await;
    assert_eq!(
        created.status, 201,
        "setup: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let id = created.root().find_text("Id").unwrap_or_default().to_string();
    let etag = created.header("etag").to_string();

    let refused = update_distribution(
        &router,
        &id,
        &config_xml(reference, UNHELD_CERTIFICATE_ID, Claim::Aliased),
        Some(&etag),
    )
    .await;
    assert_eq!(
        refused.status, 400,
        "case \"an update onto an id the directory holds nothing under\": expected HTTP 400, got \
         {} with {}",
        refused.status, refused.raw
    );
    assert_eq!(
        refused.error_code(),
        "InvalidViewerCertificate",
        "case \"an update onto an id the directory holds nothing under\": expected \
         InvalidViewerCertificate, got {:?}",
        refused.error_code()
    );

    let read = get_distribution(&router, &id).await;
    assert_eq!(
        read.root()
            .text_at("DistributionConfig/ViewerCertificate/IAMCertificateId"),
        Some(held.as_str()),
        "case \"an update onto an id the directory holds nothing under\": the refused update \
         leaves the stored certificate in place, got {}",
        read.raw
    );
    assert_eq!(
        read.header("etag"),
        etag,
        "case \"an update onto an id the directory holds nothing under\": a refused update mints \
         no new version, got {:?}",
        read.header("etag")
    );
}
