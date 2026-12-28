// SPDX-License-Identifier: CC0-1.0

//! The REASON a distribution tenant's domain stands at the status it is reported under, end
//! to end over HTTP.
//!
//! `DomainResult$Status` is "whether the domain is active or inactive"; beside it every
//! domain a tenant reports carries `$StatusReasonCode` — "the reason for the domain's status"
//! — and `$StatusReason`, which "explains the reason for the domain's status"
//! (`smithy_query(query="shape",shape="DomainResult")`). The reason is a property of WHAT
//! SERVES the domain, so the rule under test is:
//!
//! * a domain that is not active is one CloudFront answers no viewer request for, reported as
//!   control over the domain not being established;
//! * an active domain a certificate of the TENANT covers — one its customizations name, or
//!   the CloudFront managed certificate it requested once that certificate has issued — is
//!   served over the tenant's certificate;
//! * an active domain no tenant certificate covers, while the multi-tenant distribution the
//!   tenant sits under names a custom certificate, is served over the DISTRIBUTION's;
//! * an active domain neither covers is served over no certificate at all, so it is served
//!   only over HTTP.
//!
//! The codes are the modelled `StatusReasonCode` value set and the sentences are the model's
//! own statement of what each code means
//! (`smithy_query(query="doc",shape="DomainResult",member="StatusReasonCode")`), spelled out
//! below so a wrong constant in the crate cannot make an assertion pass.
//!
//! The rows differ along what the rule generalises over: which certificate serves the domain
//! (none, the tenant's own, the distribution's, both) and whether the domain resolves to the
//! tenant's routing endpoint at all. Both payloads that serialize a tenant's domains — the
//! create's own answer and a later read — are asserted to report the one reason.
//!
//! The wire harness (the router, the request helpers and the element scanner) is the
//! distribution and tenant suites', reused rather than copied.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::{
    DOMAIN_CONTROL_NOT_ESTABLISHED, DOMAIN_STATUS_ACTIVE, DOMAIN_STATUS_INACTIVE,
    HTTPS_DISTRIBUTION_CERTIFICATE, HTTPS_TENANT_CERTIFICATE, HTTP_ONLY_NO_COVERING_CERTIFICATE,
};
use smithy_server_runtime::MultiServiceRouter;
use std::time::Instant;

use crate::connection_groups::create_connection_group;
use crate::distribution_lifecycle::{
    call, create_distribution, emulator, Answer, Node, API_VERSION, CUSTOM_VIEWER_CERTIFICATE,
    POLL_INTERVAL, READY_DEADLINE,
};
use crate::distribution_tenant_lifecycle::{
    create_distribution_tenant, escape, managed_certificate_request,
};

/// An ACM certificate ARN a tenant's `Customizations` name — "the Certificate Manager (ACM)
/// certificate" it overrides its distribution's with. Which names a certificate held in
/// another service covers is no record of this service's, so the ARN is taken at its word for
/// the tenant's domains; nothing here asks Certificate Manager for one.
const CUSTOMIZATION_CERTIFICATE_ARN: &str =
    "arn:aws:acm:us-east-1:000000000000:certificate/66666666-7777-8888-9999-000000000000";

/// A domain in a zone this service resolves nothing for, so no viewer reaches the tenant at
/// it however the tenant is configured.
const UNRESOLVED_DOMAIN: &str = "shop.example.com";

// ---------------------------------------------------------------------------
// The sentences the reported codes carry
// ---------------------------------------------------------------------------

/// What `$StatusReason` states for each code, from the model's own statement of what that
/// code means (`smithy_query(query="doc",shape="DomainResult",member="StatusReasonCode")`),
/// written out here rather than read from the crate.
fn reason_sentence(code: &str) -> &'static str {
    match code {
        HTTPS_TENANT_CERTIFICATE => {
            "The domain is active, and a valid certificate on the distribution tenant covers \
             it. CloudFront uses that certificate for HTTPS requests for the domain."
        }
        HTTPS_DISTRIBUTION_CERTIFICATE => {
            "The domain is active, and a valid certificate on the multi-tenant distribution \
             covers it. The distribution tenant doesn't have a valid certificate that covers \
             the domain. CloudFront uses the multi-tenant distribution's certificate for \
             HTTPS requests for the domain."
        }
        HTTP_ONLY_NO_COVERING_CERTIFICATE => {
            "The domain is active, but no certificate on the distribution tenant or the \
             multi-tenant distribution covers it. CloudFront serves the domain only over \
             HTTP, and only if the cache behaviors of the multi-tenant distribution allow \
             HTTP."
        }
        DOMAIN_CONTROL_NOT_ESTABLISHED => {
            "The domain is inactive because CloudFront couldn't validate that you control it. \
             CloudFront doesn't respond to viewer requests for the domain."
        }
        other => panic!("the suite states no sentence for the status reason code {other:?}"),
    }
}

// ---------------------------------------------------------------------------
// The table
// ---------------------------------------------------------------------------

/// The certificate attached to the TENANT of one row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TenantCertificate {
    /// The tenant asks for none and names none.
    None,
    /// The tenant's `Customizations` name an ACM certificate.
    Customization,
}

/// One row: how a tenant and its distribution are configured, and the status and reason its
/// one domain is then reported under.
#[derive(Clone, Copy, Debug)]
struct Case {
    case: &'static str,
    /// Whether the multi-tenant distribution the tenant sits under names a custom
    /// certificate of its own.
    distribution_certificate: bool,
    /// The certificate attached to the tenant itself.
    tenant_certificate: TenantCertificate,
    /// Whether the tenant's domain resolves to its connection group's routing endpoint.
    resolves: bool,
    /// Whether the create asks CloudFront for a managed certificate over the domain. A
    /// domain this service's DNS view holds nothing for is bound ONLY through such a
    /// request, which is the one proof of control a create accepts for such a name.
    managed_certificate: bool,
    expected_status: &'static str,
    expected_code: &'static str,
}

/// Every row the rule is asserted over.
fn table() -> Vec<Case> {
    vec![
        Case {
            case: "a domain outside this service's DNS view",
            distribution_certificate: false,
            tenant_certificate: TenantCertificate::None,
            resolves: false,
            managed_certificate: true,
            expected_status: DOMAIN_STATUS_INACTIVE,
            expected_code: DOMAIN_CONTROL_NOT_ESTABLISHED,
        },
        Case {
            case: "a domain outside the DNS view under a distribution certificate",
            distribution_certificate: true,
            tenant_certificate: TenantCertificate::None,
            resolves: false,
            managed_certificate: true,
            expected_status: DOMAIN_STATUS_INACTIVE,
            expected_code: DOMAIN_CONTROL_NOT_ESTABLISHED,
        },
        Case {
            case: "a resolving domain a customization certificate covers",
            distribution_certificate: false,
            tenant_certificate: TenantCertificate::Customization,
            resolves: true,
            managed_certificate: false,
            expected_status: DOMAIN_STATUS_ACTIVE,
            expected_code: HTTPS_TENANT_CERTIFICATE,
        },
        Case {
            case: "a resolving domain both certificates could serve",
            distribution_certificate: true,
            tenant_certificate: TenantCertificate::Customization,
            resolves: true,
            managed_certificate: false,
            expected_status: DOMAIN_STATUS_ACTIVE,
            expected_code: HTTPS_TENANT_CERTIFICATE,
        },
        Case {
            case: "a resolving domain only the distribution's certificate serves",
            distribution_certificate: true,
            tenant_certificate: TenantCertificate::None,
            resolves: true,
            managed_certificate: false,
            expected_status: DOMAIN_STATUS_ACTIVE,
            expected_code: HTTPS_DISTRIBUTION_CERTIFICATE,
        },
        Case {
            case: "a resolving domain no certificate covers",
            distribution_certificate: false,
            tenant_certificate: TenantCertificate::None,
            resolves: true,
            managed_certificate: false,
            expected_status: DOMAIN_STATUS_ACTIVE,
            expected_code: HTTP_ONLY_NO_COVERING_CERTIFICATE,
        },
    ]
}

// ---------------------------------------------------------------------------
// Driving the wire
// ---------------------------------------------------------------------------

/// A `DistributionConfig` for a MULTI-TENANT distribution, carrying `extra` — the custom
/// viewer certificate, for the rows whose distribution holds one.
fn multi_tenant_config(caller_reference: &str, extra: &str) -> String {
    format!(
        "<DistributionConfig \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{caller_reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>a.example.com</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <CachePolicyId>658327ea-f89d-4fab-a63d-7e88639e58f6</CachePolicyId>\
         </DefaultCacheBehavior>\
         <Comment>{caller_reference}</Comment><Enabled>true</Enabled>\
         <ConnectionMode>tenant-only</ConnectionMode>\
         <TenantConfig><ParameterDefinitions>\
         <member><Name>tenantName</Name><Definition><StringSchema>\
         <Required>true</Required></StringSchema></Definition></member>\
         </ParameterDefinitions></TenantConfig>{extra}\
         </DistributionConfig>"
    )
}

/// Create the multi-tenant distribution the rows' tenants sit under and answer its id.
async fn multi_tenant_distribution(
    router: &MultiServiceRouter,
    reference: &str,
    certificate: bool,
) -> String {
    let extra = if certificate {
        CUSTOM_VIEWER_CERTIFICATE
    } else {
        ""
    };
    let created = create_distribution(router, &multi_tenant_config(reference, extra)).await;
    assert_eq!(
        created.status, 201,
        "case {reference}: expected HTTP 201 from the distribution create, got {} with {}",
        created.status, created.raw
    );
    created
        .root()
        .text_at("Distribution/Id")
        .or_else(|| created.root().text_at("Id"))
        .unwrap_or_else(|| panic!("case {reference}: the create carries no distribution Id"))
        .to_string()
}

/// Create a connection group and answer `(Id, RoutingEndpoint)` — the endpoint this service
/// MINTED for it, which is the one name of the group a viewer can already resolve.
async fn connection_group(router: &MultiServiceRouter, name: &str) -> (String, String) {
    let body = format!(
        "<CreateConnectionGroupRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\"><Name>{name}</Name>\
         </CreateConnectionGroupRequest>"
    );
    let created = create_connection_group(router, &body).await;
    assert_eq!(
        created.status, 201,
        "case {name}: expected HTTP 201 from the connection group create, got {} with {}",
        created.status, created.raw
    );
    let group = created.root();
    let id = group
        .text_at("ConnectionGroup/Id")
        .or_else(|| group.text_at("Id"))
        .unwrap_or_else(|| panic!("case {name}: the created group carries no Id"))
        .to_string();
    let endpoint = group
        .find_text("RoutingEndpoint")
        .unwrap_or_else(|| panic!("case {name}: the created group carries no RoutingEndpoint"))
        .to_string();
    (id, endpoint)
}

/// Create one row's tenant, holding exactly `domain`, and answer the create's own answer.
async fn create_tenant(
    router: &MultiServiceRouter,
    case: &Case,
    distribution_id: &str,
    name: &str,
    connection_group_id: &str,
    domain: &str,
) -> Answer {
    let customizations = match case.tenant_certificate {
        TenantCertificate::None => String::new(),
        TenantCertificate::Customization => format!(
            "<Customizations><Certificate><Arn>{}</Arn></Certificate></Customizations>",
            escape(CUSTOMIZATION_CERTIFICATE_ARN)
        ),
    };
    // A domain this service's DNS view holds nothing for is bound only through a managed
    // certificate request, which is what asks CloudFront to validate the caller's control of
    // the name; a domain that already resolves to a CloudFront resource of this account is
    // proof enough by itself.
    let certificate_request = if case.managed_certificate {
        managed_certificate_request()
    } else {
        String::new()
    };
    let body = format!(
        "<CreateDistributionTenantRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <DistributionId>{distribution_id}</DistributionId><Name>{name}</Name>\
         <Domains><member><Domain>{}</Domain></member></Domains>\
         <Parameters><member><Name>tenantName</Name><Value>{name}</Value></member></Parameters>\
         <ConnectionGroupId>{connection_group_id}</ConnectionGroupId>\
         {customizations}{certificate_request}\
         </CreateDistributionTenantRequest>",
        escape(domain)
    );
    let created = create_distribution_tenant(router, &body).await;
    assert_eq!(
        created.status, 201,
        "case {}: expected HTTP 201 from the tenant create, got {} with {}",
        case.case, created.status, created.raw
    );
    created
}

/// `GET /2020-05-31/distribution-tenant/{id}`.
async fn get_tenant(router: &MultiServiceRouter, id: &str) -> Answer {
    call(
        router,
        "GET",
        &format!("/{API_VERSION}/distribution-tenant/{id}"),
        None,
        None,
    )
    .await
}

/// The one `DomainResult` the tenant document in `answer` reports.
fn domain_result<'a>(answer: &'a Answer, case: &str, context: &str) -> &'a Node {
    let tenant = answer
        .root()
        .descendant("DistributionTenant")
        .unwrap_or_else(|| {
            panic!(
                "case {case} ({context}): the answer carries no DistributionTenant: {}",
                answer.raw
            )
        });
    let domains = tenant
        .child("Domains")
        .unwrap_or_else(|| panic!("case {case} ({context}): the tenant carries no Domains"));
    let results = domains.children_named("member");
    assert_eq!(
        results.len(),
        1,
        "case {case} ({context}): expected one DomainResult, got {}",
        answer.raw
    );
    results[0]
}

/// Assert that the `DomainResult` in `answer` reports `case`'s status, reason code and
/// sentence.
fn assert_reason(answer: &Answer, case: &Case, context: &str) {
    let result = domain_result(answer, case.case, context);
    let status = result.text_at("Status").unwrap_or_default();
    assert_eq!(
        status, case.expected_status,
        "case {} ({context}): expected Status {:?}, got {status:?}",
        case.case, case.expected_status
    );
    let code = result.text_at("StatusReasonCode").unwrap_or_default();
    assert_eq!(
        code, case.expected_code,
        "case {} ({context}): expected StatusReasonCode {:?}, got {code:?}",
        case.case, case.expected_code
    );
    let reason = result.text_at("StatusReason").unwrap_or_default();
    assert_eq!(
        reason,
        reason_sentence(case.expected_code),
        "case {} ({context}): expected StatusReason {:?}, got {reason:?}",
        case.case,
        reason_sentence(case.expected_code)
    );
}

// ---------------------------------------------------------------------------
// The rule
// ---------------------------------------------------------------------------

/// Every domain a tenant reports carries the reason it stands at its status, decided from the
/// certificates that serve it — and the create's own answer and a later read report the one
/// reason.
#[tokio::test]
async fn a_domain_reports_the_certificate_that_serves_it_as_its_status_reason() {
    let router = emulator();
    let plain = multi_tenant_distribution(&router, "reason-plain", false).await;
    let certified = multi_tenant_distribution(&router, "reason-certified", true).await;

    for (row, case) in table().into_iter().enumerate() {
        let name = format!("reason-tenant-{row}");
        let (group, endpoint) = connection_group(&router, &format!("reason-group-{row}")).await;
        let domain = if case.resolves {
            endpoint.clone()
        } else {
            UNRESOLVED_DOMAIN.to_string()
        };
        let distribution = if case.distribution_certificate {
            &certified
        } else {
            &plain
        };
        let created = create_tenant(&router, &case, distribution, &name, &group, &domain).await;
        assert_reason(&created, &case, "the create");

        let id = created
            .root()
            .descendant("DistributionTenant")
            .and_then(|tenant| tenant.text_at("Id"))
            .unwrap_or_else(|| panic!("case {}: the create carries no tenant Id", case.case))
            .to_string();
        let read = get_tenant(&router, &id).await;
        assert_eq!(
            read.status, 200,
            "case {}: expected HTTP 200 from the tenant read, got {} with {}",
            case.case, read.status, read.raw
        );
        assert_reason(&read, &case, "the read");
    }
}

/// A domain served over the CloudFront MANAGED certificate the tenant requested reports the
/// tenant's certificate as its reason — once that certificate has issued, which is the
/// transition the clock owes the record. Before it, the domain is not served at all, which is
/// the reason the first rows above pin.
///
/// The CONDITION is what is waited for, never a span of the host's clock: the read is what
/// materialises the issuance, and the loop looks again until the domain is active or a
/// generous deadline passes.
#[tokio::test]
async fn a_managed_certificate_serves_the_domain_once_the_clock_issues_it() {
    let router = emulator();
    let distribution = multi_tenant_distribution(&router, "reason-managed", false).await;
    let (group, endpoint) = connection_group(&router, "reason-managed-group").await;
    let case = Case {
        case: "a resolving domain the managed certificate covers",
        distribution_certificate: false,
        tenant_certificate: TenantCertificate::None,
        resolves: true,
        managed_certificate: true,
        expected_status: DOMAIN_STATUS_ACTIVE,
        expected_code: HTTPS_TENANT_CERTIFICATE,
    };
    // The domain resolves to the tenant's own routing endpoint AND the tenant asks for a
    // managed certificate over it, so the certificate's issuance is the only thing between
    // the domain and being served.
    let created = create_tenant(
        &router,
        &case,
        &distribution,
        "reason-managed-tenant",
        &group,
        &endpoint,
    )
    .await;
    let id = created
        .root()
        .descendant("DistributionTenant")
        .and_then(|tenant| tenant.text_at("Id"))
        .expect("the create carries a tenant Id")
        .to_string();

    let deadline = Instant::now() + READY_DEADLINE;
    loop {
        let read = get_tenant(&router, &id).await;
        let result = domain_result(&read, case.case, "the read");
        if result.text_at("Status") == Some(DOMAIN_STATUS_ACTIVE) {
            assert_reason(&read, &case, "the read after the certificate issued");
            return;
        }
        // Until it issues, the certificate validates nothing, so the domain is reported
        // inactive with control over it not established.
        assert_eq!(
            result.text_at("StatusReasonCode"),
            Some(DOMAIN_CONTROL_NOT_ESTABLISHED),
            "case {}: expected a domain that is not served yet to report \
             {DOMAIN_CONTROL_NOT_ESTABLISHED:?}, got {}",
            case.case,
            read.raw
        );
        assert!(
            Instant::now() < deadline,
            "case {}: the domain never became {DOMAIN_STATUS_ACTIVE}, last answer {}",
            case.case,
            read.raw
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// RULE: a domain is `active` only while this account's CONTROL of the name is established,
/// which is a property of the NAME and of nothing else — not of the certificate that would
/// serve it, not of the connection group the record points at, and not of the tenant. The one
/// proof anything here can read is this service's own DNS view, so a name it resolves to a
/// CloudFront resource of the account is active and a name in a customer's zone is `inactive`
/// with control over it not established, however the tenant is configured.
///
/// The rows span what the rule generalises over: WHICH CloudFront resource the name resolves to
/// (the tenant's own connection group, another group the tenant is not routed through, a
/// standard distribution's own published address) against a name nothing here resolves, and
/// WHAT would serve it (a certificate of the tenant's own, or none at all) — one tenant holding
/// every one of them at once, so the status is read per domain and not per tenant. The
/// certificate a create asks CloudFront for is what ADMITS a claim on an unresolved name; it is
/// asserted here not to make that name active.
#[tokio::test]
async fn control_of_the_name_decides_the_status_whatever_would_serve_it() {
    let router = emulator();
    let distribution = multi_tenant_distribution(&router, "control-of-the-name", false).await;
    let (group, own_endpoint) = connection_group(&router, "control-own-group").await;
    let (_, other_endpoint) = connection_group(&router, "control-other-group").await;
    let standard_endpoint = {
        let created = create_distribution(
            &router,
            &crate::distribution_lifecycle::config("the address a tenant claims", "control-std")
                .xml(),
        )
        .await;
        assert_eq!(
            created.status, 201,
            "case the standard distribution: expected HTTP 201, got {} with {}",
            created.status, created.raw
        );
        created
            .root()
            .find_text("DomainName")
            .expect("the create carries a DomainName")
            .to_string()
    };
    let unresolved = UNRESOLVED_DOMAIN.to_string();

    // (case, the domain, whether this service resolves it to a CloudFront resource)
    let rows: Vec<(&str, String, bool)> = vec![
        (
            "the routing endpoint of the group the tenant is routed through",
            own_endpoint,
            true,
        ),
        (
            "the routing endpoint of another group of the account",
            other_endpoint,
            true,
        ),
        (
            "the published address of a standard distribution of the account",
            standard_endpoint,
            true,
        ),
        ("a name in a customer's zone", unresolved, false),
    ];

    // One tenant holding every row's domain, its claim on the unresolved one admitted by the
    // certificate request the create carries.
    let domains: String = rows
        .iter()
        .map(|(_, domain, _)| format!("<member><Domain>{}</Domain></member>", escape(domain)))
        .collect();
    let body = format!(
        "<CreateDistributionTenantRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <DistributionId>{distribution}</DistributionId><Name>control-of-the-name</Name>\
         <Domains>{domains}</Domains>\
         <Parameters><member><Name>tenantName</Name><Value>control</Value></member></Parameters>\
         <ConnectionGroupId>{group}</ConnectionGroupId>\
         <Customizations><Certificate><Arn>{}</Arn></Certificate></Customizations>{}\
         </CreateDistributionTenantRequest>",
        escape(CUSTOMIZATION_CERTIFICATE_ARN),
        managed_certificate_request()
    );
    let created = create_distribution_tenant(&router, &body).await;
    assert_eq!(
        created.status, 201,
        "case the tenant holding every row: expected HTTP 201, got {} with {}",
        created.status, created.raw
    );
    let id = created
        .root()
        .descendant("DistributionTenant")
        .and_then(|tenant| tenant.text_at("Id"))
        .expect("the create carries a tenant Id")
        .to_string();

    // The CONDITION the clock owes is the certificate's issuance, which is what the first row
    // waits for; the statuses are then read off the one record, per domain.
    let deadline = Instant::now() + READY_DEADLINE;
    let read = loop {
        let read = get_tenant(&router, &id).await;
        let statuses = reported_statuses(&read);
        if statuses.first().map(|(_, status)| status.as_str()) == Some(DOMAIN_STATUS_ACTIVE) {
            break read;
        }
        assert!(
            Instant::now() < deadline,
            "case the tenant holding every row: the resolved domain never became \
             {DOMAIN_STATUS_ACTIVE}, last answer {}",
            read.raw
        );
        ::tokio::time::sleep(POLL_INTERVAL).await;
    };

    let reported = reported_statuses(&read);
    for (index, (case, domain, resolves)) in rows.iter().enumerate() {
        let expected = if *resolves {
            DOMAIN_STATUS_ACTIVE
        } else {
            DOMAIN_STATUS_INACTIVE
        };
        let (reported_domain, status) = reported
            .get(index)
            .unwrap_or_else(|| panic!("case {case}: the read reports no domain at {index}"));
        assert_eq!(
            (reported_domain.as_str(), status.as_str()),
            (domain.as_str(), expected),
            "case {case}: expected {domain} to be {expected}, got {reported:?} in {}",
            read.raw
        );
    }
}

/// Every `(Domain, Status)` a tenant document reports, in document order.
fn reported_statuses(answer: &Answer) -> Vec<(String, String)> {
    answer
        .root()
        .descendant("DistributionTenant")
        .and_then(|tenant| tenant.child("Domains"))
        .map(|domains| {
            domains
                .children_named("member")
                .into_iter()
                .map(|member| {
                    (
                        member.text_at("Domain").unwrap_or_default().to_string(),
                        member.text_at("Status").unwrap_or_default().to_string(),
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}
