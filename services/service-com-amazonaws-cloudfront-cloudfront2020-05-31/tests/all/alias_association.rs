// SPDX-License-Identifier: CC0-1.0

//! `AssociateAlias`, end to end over HTTP.
//!
//! The rule under test: the call declares the alias on the STANDARD distribution it targets
//! and releases it from every other distribution of the account, so one alternate domain
//! name routes to one distribution — and a target whose configuration may not carry
//! `Aliases` at all, a multi-tenant (`tenant-only`) distribution, is refused with the one
//! sentence every path that stores a configuration refuses that member with.
//!
//! What the rows span: both ways a configuration declares the multi-tenant connection mode
//! (`ConnectionMode` alone, and `ConnectionMode` beside a `TenantConfig`) and the standard
//! mode (`direct`, and no tenancy member at all); an alias that is free, one already
//! declared by another distribution, one already declared by the target itself and one
//! spelled in another case; a wildcard alternate domain name; values that are no domain name
//! (one label, an empty label, whitespace); every certificate a target may name (CloudFront's
//! own, none at all, a custom one); a name a distribution tenant holds; a target the store
//! does not hold; and a target identifier of no form a CloudFront identifier takes.

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::MAX_DISTRIBUTION_CNAMES;

use crate::distribution_lifecycle::{
    call, create_distribution, emulator, get_distribution, Answer, API_VERSION,
    CUSTOM_VIEWER_CERTIFICATE,
};
use crate::distribution_tenant_lifecycle::{
    create_distribution_tenant, escape, managed_certificate_request, multi_tenant_distribution,
};
use smithy_server_runtime::MultiServiceRouter;

/// The sentence a request stating a member only a standard distribution has is refused with,
/// as `crate::state::multi_tenant_direct_only_message` words it for the member this request
/// carries the alternate domain name in (`AssociateAlias$Alias`).
const ALIAS_ON_A_MULTI_TENANT_DISTRIBUTION: &str =
    "You can't specify the Alias field for a multi-tenant distribution.";

/// The sentence a value that is no domain name is refused with
/// (`crate::state::INVALID_DOMAIN_NAME_MESSAGE`).
const INVALID_DOMAIN_NAME: &str = "The request contains an invalid domain name.";

/// The sentence an association a target's certificate cannot serve is refused with, written out
/// as the service emits it: the whole alternate-domain-name requirements, fixed text that
/// interpolates nothing from the request. Pinned in full by
/// [`crate::alias_parameter_refusal_names_the_member`].
const CERTIFICATE_REQUIREMENTS: &str = "To add an alternate domain name (CNAME) to a CloudFront \
     distribution, you must attach a trusted certificate that validates your authorization \
     to use the domain name. For more details, see: \
     https://docs.aws.amazon.com/AmazonCloudFront/latest/DeveloperGuide/CNAMEs.html#alternate-domain-names-requirements";

/// `PUT /2020-05-31/distribution/{TargetDistributionId}/associate-alias?Alias=…`, the route
/// and the query binding the model declares for this operation.
///
/// `pub(crate)`: [`crate::alias_parameter_refusal_names_the_member`] reads the same route, so
/// the request is built in ONE place rather than copied.
pub(crate) async fn associate_alias(
    router: &MultiServiceRouter,
    target: &str,
    alias: &str,
) -> Answer {
    let encoded: String = alias
        .chars()
        .map(|c| match c {
            ' ' => "%20".to_string(),
            '*' => "%2A".to_string(),
            other => other.to_string(),
        })
        .collect();
    call(
        router,
        "PUT",
        &format!("/{API_VERSION}/distribution/{target}/associate-alias?Alias={encoded}"),
        None,
        None,
    )
    .await
}

/// A `DistributionConfig` body: one origin, a default cache behaviour, whatever aliases the
/// caller wants declared, and whatever tenancy or certificate members the row adds.
///
/// `pub(crate)` for the same reason [`associate_alias`] is.
pub(crate) fn config_xml(reference: &str, aliases: &[&str], extra: &str) -> String {
    let mut out = format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>"
    );
    if !aliases.is_empty() {
        out.push_str(&format!(
            "<Aliases><Quantity>{}</Quantity><Items>",
            aliases.len()
        ));
        for alias in aliases {
            out.push_str(&format!("<CNAME>{alias}</CNAME>"));
        }
        out.push_str("</Items></Aliases>");
    }
    out.push_str(
        "<Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>origin.example.com</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy>\
         <CachePolicyId>658327ea-f89d-4fab-a63d-7e88639e58f6</CachePolicyId>\
         </DefaultCacheBehavior>",
    );
    out.push_str(&format!("<Comment>for {reference}</Comment>"));
    out.push_str("<Enabled>true</Enabled>");
    out.push_str(extra);
    out.push_str("</DistributionConfig>");
    out
}

/// Create one distribution and report its id, failing the case if the create was refused.
///
/// `pub(crate)` for the same reason [`associate_alias`] is.
pub(crate) async fn created_distribution(
    router: &MultiServiceRouter,
    case: &str,
    reference: &str,
    aliases: &[&str],
    extra: &str,
) -> String {
    let created = create_distribution(router, &config_xml(reference, aliases, extra)).await;
    assert_eq!(
        created.status, 201,
        "case {case}: expected the setup create to answer HTTP 201, got {} with {}",
        created.status, created.raw
    );
    created
        .root()
        .text_at("Id")
        .unwrap_or_default()
        .to_string()
}

/// Every alternate domain name the stored configuration of `id` declares, read back through
/// `GetDistribution`.
///
/// `pub(crate)` for the same reason [`associate_alias`] is.
pub(crate) async fn read_back_aliases(
    router: &MultiServiceRouter,
    case: &str,
    id: &str,
) -> Vec<String> {
    let read = get_distribution(router, id).await;
    assert_eq!(
        read.status, 200,
        "case {case}: expected GetDistribution to answer HTTP 200, got {} with {}",
        read.status, read.raw
    );
    read.root()
        .at("DistributionConfig/Aliases/Items")
        .map(|items| {
            items
                .children_named("CNAME")
                .into_iter()
                .map(|alias| alias.text.clone())
                .collect()
        })
        .unwrap_or_default()
}

/// The tenancy members a row's target is created with, and whether a configuration stating
/// them carries alternate domain names at all.
struct TargetKind {
    case: &'static str,
    /// What the row adds to the `DistributionConfig` beyond the common members.
    extra: &'static str,
    /// `true` when the configuration describes a multi-tenant distribution, which carries no
    /// `Aliases` — so an association onto it is refused.
    multi_tenant: bool,
}

/// Both ways a configuration declares each connection mode
/// (`crate::state::connection_mode_declared`): `ConnectionMode` by itself, `ConnectionMode`
/// beside the `TenantConfig` only a multi-tenant distribution carries, the standard mode
/// stated explicitly, and no tenancy member at all.
fn target_kinds() -> Vec<TargetKind> {
    vec![
        TargetKind {
            case: "no-tenancy-member-at-all",
            extra: CUSTOM_VIEWER_CERTIFICATE,
            multi_tenant: false,
        },
        TargetKind {
            case: "connection-mode-direct",
            extra: concat!(
                "<ConnectionMode>direct</ConnectionMode>",
                "<ViewerCertificate>\
                 <ACMCertificateArn>arn:aws:acm:us-east-1:000000000000:certificate/\
                 11111111-2222-3333-4444-555555555555</ACMCertificateArn>\
                 <SSLSupportMethod>sni-only</SSLSupportMethod>\
                 <MinimumProtocolVersion>TLSv1.2_2021</MinimumProtocolVersion>\
                 </ViewerCertificate>"
            ),
            multi_tenant: false,
        },
        TargetKind {
            case: "connection-mode-tenant-only",
            extra: "<ConnectionMode>tenant-only</ConnectionMode>",
            multi_tenant: true,
        },
        TargetKind {
            case: "tenant-config-and-connection-mode",
            extra: concat!(
                "<ConnectionMode>tenant-only</ConnectionMode>",
                "<TenantConfig><ParameterDefinitions>\
                 <member><Name>tenantName</Name><Definition><StringSchema>\
                 <Required>true</Required></StringSchema></Definition></member>\
                 </ParameterDefinitions></TenantConfig>"
            ),
            multi_tenant: true,
        },
    ]
}

/// An association is served for a standard target and refused for a multi-tenant one, over
/// every way a configuration declares its connection mode.
#[tokio::test]
async fn an_alias_is_associated_only_with_a_standard_distribution() {
    let router = emulator();

    for (index, kind) in target_kinds().into_iter().enumerate() {
        let id = created_distribution(
            &router,
            kind.case,
            &format!("ref-kind-{index}"),
            &[],
            kind.extra,
        )
        .await;
        let alias = format!("kind-{index}.example.com");
        let answer = associate_alias(&router, &id, &alias).await;

        if kind.multi_tenant {
            assert_eq!(
                answer.status, 400,
                "case {}: expected HTTP 400 for a multi-tenant target, got {} with {}",
                kind.case, answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                "InvalidArgument",
                "case {}: expected InvalidArgument, got {:?} with {}",
                kind.case,
                answer.error_code(),
                answer.raw
            );
            assert_eq!(
                answer.root().find_text("Message"),
                Some(ALIAS_ON_A_MULTI_TENANT_DISTRIBUTION),
                "case {}: expected the multi-tenant member sentence, got {:?}",
                kind.case,
                answer.root().find_text("Message")
            );
            let declared = read_back_aliases(&router, kind.case, &id).await;
            assert!(
                declared.is_empty(),
                "case {}: a refused association declares nothing, got {declared:?}",
                kind.case
            );
            continue;
        }

        assert_eq!(
            answer.status, 200,
            "case {}: expected HTTP 200 for a standard target, got {} with {}",
            kind.case, answer.status, answer.raw
        );
        let declared = read_back_aliases(&router, kind.case, &id).await;
        assert_eq!(
            declared,
            vec![alias.clone()],
            "case {}: expected the target to declare {alias:?}, got {declared:?}",
            kind.case
        );
    }
}

/// The alias MOVES: the target declares it and the distribution that held it releases it, so
/// one name is declared by one distribution — and a name the target already declares is
/// declared once however it is spelled.
#[tokio::test]
async fn an_associated_alias_moves_off_the_distribution_that_held_it() {
    let router = emulator();

    let source = created_distribution(
        &router,
        "move",
        "ref-move-source",
        &["moved.example.com", "kept.example.com"],
        CUSTOM_VIEWER_CERTIFICATE,
    )
    .await;
    let target = created_distribution(
        &router,
        "move",
        "ref-move-target",
        &["target.example.com"],
        CUSTOM_VIEWER_CERTIFICATE,
    )
    .await;

    let moved = associate_alias(&router, &target, "moved.example.com").await;
    assert_eq!(
        moved.status, 200,
        "case move: expected HTTP 200, got {} with {}",
        moved.status, moved.raw
    );
    assert_eq!(
        read_back_aliases(&router, "move", &target).await,
        vec![
            "target.example.com".to_string(),
            "moved.example.com".to_string()
        ],
        "case move: the target declares the alias it was given beside the one it had"
    );
    assert_eq!(
        read_back_aliases(&router, "move", &source).await,
        vec!["kept.example.com".to_string()],
        "case move: the distribution that held the alias releases exactly that one"
    );

    // The same alias again, and again in another case: DNS names are case-insensitive, so
    // the association already stands and the name is declared once.
    for (case, alias) in [
        ("move-repeat", "moved.example.com"),
        ("move-repeat-other-case", "Moved.Example.COM"),
    ] {
        let repeated = associate_alias(&router, &target, alias).await;
        assert_eq!(
            repeated.status, 200,
            "case {case}: expected HTTP 200, got {} with {}",
            repeated.status, repeated.raw
        );
        assert_eq!(
            read_back_aliases(&router, case, &target).await,
            vec![
                "target.example.com".to_string(),
                "moved.example.com".to_string()
            ],
            "case {case}: an alias the target already declares is declared once"
        );
    }

    // A WILDCARD alternate domain name is an alias of the same shape ("if you provide
    // *.example.com as input"), so it is associated the same way.
    let wildcard = associate_alias(&router, &target, "*.wild.example.com").await;
    assert_eq!(
        wildcard.status, 200,
        "case wildcard: expected HTTP 200, got {} with {}",
        wildcard.status, wildcard.raw
    );
    assert!(
        read_back_aliases(&router, "wildcard", &target)
            .await
            .contains(&"*.wild.example.com".to_string()),
        "case wildcard: expected the target to declare the wildcard alias, got {:?}",
        read_back_aliases(&router, "wildcard", &target).await
    );
}

/// One row of the refusal table: the target to address, the alias to submit, and the status,
/// code and sentence CloudFront answers.
struct Refusal {
    case: &'static str,
    /// `None` addresses the standard distribution created by the test; `Some` addresses the
    /// identifier as written.
    target: Option<&'static str>,
    alias: &'static str,
    status: u16,
    code: &'static str,
    message: String,
}

/// Every refusal that is a property of the ARGUMENTS rather than of the target's tenancy: a
/// target the store does not hold, a target identifier of no form an identifier takes, and
/// values that are no domain name at all.
#[tokio::test]
async fn an_association_refuses_an_unresolved_target_and_a_value_that_is_no_domain_name() {
    let router = emulator();
    let standard = created_distribution(
        &router,
        "refusals",
        "ref-refusals",
        &["held.example.com"],
        CUSTOM_VIEWER_CERTIFICATE,
    )
    .await;

    let rows = vec![
        Refusal {
            case: "absent-target",
            // A value written in the alphabet CloudFront writes an entity identifier in,
            // which no distribution of this store answers to: the distribution is ABSENT.
            target: Some("E1ABSENTDIST00"),
            alias: "absent.example.com",
            status: 404,
            code: "NoSuchDistribution",
            message: "The specified distribution does not exist.".to_string(),
        },
        Refusal {
            case: "unreadable-target-identifier",
            // A value outside that alphabet was never an identifier at all, so the route
            // reports the member it cannot read rather than an absent distribution.
            target: Some("not-an-identifier"),
            alias: "unreadable.example.com",
            status: 404,
            code: "NoSuchDistribution",
            message: "TargetDistributionId format is invalid".to_string(),
        },
        Refusal {
            case: "alias-of-one-label",
            target: None,
            alias: "localhost",
            status: 400,
            code: "InvalidArgument",
            message: INVALID_DOMAIN_NAME.to_string(),
        },
        Refusal {
            case: "alias-with-an-empty-label",
            target: None,
            alias: "cdn..example.com",
            status: 400,
            code: "InvalidArgument",
            message: INVALID_DOMAIN_NAME.to_string(),
        },
        Refusal {
            case: "alias-carrying-whitespace",
            target: None,
            alias: "cdn .example.com",
            status: 400,
            code: "InvalidArgument",
            message: INVALID_DOMAIN_NAME.to_string(),
        },
    ];

    for row in rows {
        let target = row.target.unwrap_or(standard.as_str());
        let answer = associate_alias(&router, target, row.alias).await;
        assert_eq!(
            answer.status, row.status,
            "case {}: expected HTTP {}, got {} with {}",
            row.case, row.status, answer.status, answer.raw
        );
        assert_eq!(
            answer.error_code(),
            row.code,
            "case {}: expected {}, got {:?} with {}",
            row.case,
            row.code,
            answer.error_code(),
            answer.raw
        );
        assert_eq!(
            answer.root().find_text("Message"),
            Some(row.message.as_str()),
            "case {}: expected {:?}, got {:?}",
            row.case,
            row.message,
            answer.root().find_text("Message")
        );
    }

    // Nothing a refused call named reaches the store: the standard distribution still
    // declares exactly the alias it was created with.
    assert_eq!(
        read_back_aliases(&router, "refusals", &standard).await,
        vec!["held.example.com".to_string()],
        "case refusals: a refused association changes no stored configuration"
    );
}

/// An alternate domain name is served over a certificate that validates the authorization to
/// use the name, which CloudFront's own certificate cannot do for a name that is not under
/// `*.cloudfront.net` — so a target that names no custom certificate takes no alias, and one
/// that names a custom certificate takes it — and the published per-distribution CNAME quota
/// bounds how many names one target can take.
#[tokio::test]
async fn an_association_demands_a_certificate_and_respects_the_cname_quota() {
    let router = emulator();

    // Every certificate a configuration may name: CloudFront's own stated explicitly, the
    // element left out entirely (which names the same default certificate), and a custom one.
    for (case, certificate, served) in [
        (
            "default-certificate",
            "<ViewerCertificate><CloudFrontDefaultCertificate>true\
             </CloudFrontDefaultCertificate></ViewerCertificate>",
            false,
        ),
        ("no-certificate-element", "", false),
        ("custom-certificate", CUSTOM_VIEWER_CERTIFICATE, true),
    ] {
        let id =
            created_distribution(&router, case, &format!("ref-{case}"), &[], certificate).await;
        let alias = format!("{case}.example.com");
        let answer = associate_alias(&router, &id, &alias).await;

        if !served {
            assert_eq!(
                answer.status, 400,
                "case {case}: expected HTTP 400, got {} with {}",
                answer.status, answer.raw
            );
            assert_eq!(
                answer.error_code(),
                "InvalidArgument",
                "case {case}: expected InvalidArgument, got {:?} with {}",
                answer.error_code(),
                answer.raw
            );
            assert_eq!(
                answer.root().find_text("Message"),
                Some(CERTIFICATE_REQUIREMENTS),
                "case {case}: expected {CERTIFICATE_REQUIREMENTS:?}, got {:?}",
                answer.root().find_text("Message")
            );
            assert!(
                read_back_aliases(&router, case, &id).await.is_empty(),
                "case {case}: a refused association declares nothing"
            );
            continue;
        }

        assert_eq!(
            answer.status, 200,
            "case {case}: expected HTTP 200, got {} with {}",
            answer.status, answer.raw
        );
        assert_eq!(
            read_back_aliases(&router, case, &id).await,
            vec![alias.clone()],
            "case {case}: expected the target to declare {alias:?}"
        );
    }

    // A target already declaring as many alternate domain names as a distribution may carry
    // has no room for another; one declaring one fewer has room for exactly one.
    let full: Vec<String> = (0..MAX_DISTRIBUTION_CNAMES)
        .map(|index| format!("full-{index}.example.com"))
        .collect();
    let at_quota = created_distribution(
        &router,
        "at-quota",
        "ref-at-quota",
        &full.iter().map(String::as_str).collect::<Vec<&str>>(),
        CUSTOM_VIEWER_CERTIFICATE,
    )
    .await;
    let over = associate_alias(&router, &at_quota, "one-too-many.example.com").await;
    assert_eq!(
        over.status, 400,
        "case at-quota: expected HTTP 400, got {} with {}",
        over.status, over.raw
    );
    assert_eq!(
        over.error_code(),
        "TooManyDistributionCNAMEs",
        "case at-quota: expected TooManyDistributionCNAMEs, got {:?} with {}",
        over.error_code(),
        over.raw
    );
    assert_eq!(
        read_back_aliases(&router, "at-quota", &at_quota).await.len(),
        MAX_DISTRIBUTION_CNAMES,
        "case at-quota: a refused association declares nothing"
    );

    let one_short: Vec<String> = (0..MAX_DISTRIBUTION_CNAMES - 1)
        .map(|index| format!("room-{index}.example.com"))
        .collect();
    let under_quota = created_distribution(
        &router,
        "under-quota",
        "ref-under-quota",
        &one_short
            .iter()
            .map(String::as_str)
            .collect::<Vec<&str>>(),
        CUSTOM_VIEWER_CERTIFICATE,
    )
    .await;
    let last = associate_alias(&router, &under_quota, "last-room.example.com").await;
    assert_eq!(
        last.status, 200,
        "case under-quota: expected HTTP 200, got {} with {}",
        last.status, last.raw
    );
    assert_eq!(
        read_back_aliases(&router, "under-quota", &under_quota)
            .await
            .len(),
        MAX_DISTRIBUTION_CNAMES,
        "case under-quota: expected the association to fill the last place"
    );
}

/// A domain a distribution TENANT of the account holds routes to that tenant, and only the
/// domain-association surface moves a name off a tenant — "to move domains between
/// distribution tenants and/or standard distributions, we recommend that you use the
/// UpdateDomainAssociation API operation instead" — so declaring it on a standard
/// distribution is refused and neither resource changes.
#[tokio::test]
async fn an_association_does_not_take_a_domain_off_a_distribution_tenant() {
    let router = emulator();

    let multi_tenant = multi_tenant_distribution(&router, "ref-alias-tenant").await;
    let tenant_body = format!(
        "<CreateDistributionTenantRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <DistributionId>{}</DistributionId><Name>alias-tenant</Name>\
         <Domains><member><Domain>held-by-tenant.example.com</Domain></member></Domains>\
         <Parameters><member><Name>tenantName</Name><Value>alias-tenant</Value></member>\
         </Parameters>{}</CreateDistributionTenantRequest>",
        escape(&multi_tenant),
        managed_certificate_request()
    );
    let tenant = create_distribution_tenant(&router, &tenant_body).await;
    assert_eq!(
        tenant.status, 201,
        "case tenant-setup: expected HTTP 201 from CreateDistributionTenant, got {} with {}",
        tenant.status, tenant.raw
    );

    let standard = created_distribution(
        &router,
        "tenant-domain",
        "ref-alias-tenant-standard",
        &["standard.example.com"],
        CUSTOM_VIEWER_CERTIFICATE,
    )
    .await;
    let refused = associate_alias(&router, &standard, "held-by-tenant.example.com").await;
    assert_eq!(
        refused.status, 400,
        "case tenant-domain: expected HTTP 400, got {} with {}",
        refused.status, refused.raw
    );
    assert_eq!(
        refused.error_code(),
        "IllegalUpdate",
        "case tenant-domain: expected IllegalUpdate, got {:?} with {}",
        refused.error_code(),
        refused.raw
    );
    assert_eq!(
        read_back_aliases(&router, "tenant-domain", &standard).await,
        vec!["standard.example.com".to_string()],
        "case tenant-domain: a refused association declares nothing"
    );
}
