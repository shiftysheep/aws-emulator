// SPDX-License-Identifier: CC0-1.0

//! The DNS NAME a connection group publishes as its `RoutingEndpoint`, end to end over HTTP.
//!
//! RULE: `ConnectionGroup$RoutingEndpoint` is "the routing endpoint (also known as the DNS
//! name) that is assigned to the connection group, such as d111111abcdef8.cloudfront.net"
//! (`smithy_query(query="shape",shape="ConnectionGroup")`) — so the member carries a DNS HOST
//! NAME and nothing else: dot-separated lowercase labels in the zone CloudFront assigns its own
//! resources names in, with no port, no scheme and no URI path in it
//! ([`assert_published_name`]). That is what the value is FOR — a client installs it as the
//! TARGET of the DNS record that points a distribution tenant's own domain at the group, reads
//! the resource's own label out of its first label, and hands it back as the `RoutingEndpoint` a
//! group is read by — and a socket authority, which carries a port and a numeric leading label,
//! serves none of those uses.
//!
//! The endpoint belongs to the group RECORD and not to the call that happened to mint it, so
//! every projection of one group reports the one name — the create, the read by id, by name and
//! by ARN, the read BY that endpoint, and the update — and two groups are two names.
//!
//! The rows span what the rule generalises over: which optional members the create named at
//! all (none, both booleans, a tag set), how the group was made (by a CALL, and the one
//! CloudFront mints BY ITSELF for a distribution tenant that named no group), and which
//! projection reports the name. Then WHERE this emulator answers that group's viewers is
//! dialled: the listener opened for the group ([`crate::distribution_lifecycle::connection_group_listener_authority`])
//! serves the tenant whose domain the viewer addressed, and serves no tenant of another group —
//! the data plane's own addressing, which the group publishes in no member of its own.
//!
//! The wire harness is [`crate::distribution_lifecycle`]'s, the connection group calls are
//! [`crate::connection_groups`]' and [`crate::connection_group_update`]'s, the read by
//! endpoint is [`crate::connection_group_by_routing_endpoint`]'s, the tenant create is
//! [`crate::distribution_tenant_lifecycle`]'s and the viewer dial is
//! [`crate::published_edge_address`]'s — each reused rather than copied.

use std::collections::BTreeSet;

use service_com_amazonaws_cloudfront_cloudfront2020_05_31::state::CLOUDFRONT_DOMAIN_SUFFIX;
use smithy_server_runtime::MultiServiceRouter;

use crate::connection_group_by_routing_endpoint::get_by_routing_endpoint;
use crate::connection_group_update::update_connection_group;
use crate::connection_groups::{create_connection_group, get_connection_group};
use crate::distribution_lifecycle::{
    connection_group_listener_authority, create_distribution, emulator_with_engine, Answer,
    API_VERSION, HOST,
};
use crate::distribution_tenant_lifecycle::{create_distribution_tenant, escape};
use crate::published_edge_address::dial_as;

/// The element the origin's answer carries, which is how a row tells an origin answer from
/// an answer the edge — or the address itself — produced.
///
/// `pub(crate)` so a sibling suite that dials a published routing endpoint recognises an
/// origin answer by the same element rather than naming a second one.
pub(crate) const ORIGIN_DOCUMENT: &str = "DistributionList";

/// The path a viewer fetches through a published address. The origin below is this service's
/// own control-plane endpoint, so this is an object the origin really serves and what comes
/// back is the origin's own answer.
///
/// `pub(crate)` for the same reason [`ORIGIN_DOCUMENT`] is.
pub(crate) fn viewer_path() -> String {
    format!("/{API_VERSION}/distribution")
}

// ---------------------------------------------------------------------------
// The groups under test
// ---------------------------------------------------------------------------

/// One `CreateConnectionGroup` request a row submits: the members it names, and nothing
/// else.
///
/// `pub(crate)` so a sibling suite that needs a group whose routing endpoint it DIALS
/// describes the create the same way rather than growing a copy of this.
pub(crate) struct Create {
    pub(crate) case: &'static str,
    pub(crate) name: &'static str,
    /// The optional members the request states, already in XML.
    pub(crate) members: &'static str,
}

/// The creates every assertion below runs over: a request naming no optional member at all,
/// one naming both booleans, and one carrying a tag set.
fn create_table() -> Vec<Create> {
    vec![
        Create {
            case: "every optional member left out",
            name: "routing-endpoint-minimal",
            members: "",
        },
        Create {
            case: "both booleans stated",
            name: "routing-endpoint-booleans",
            members: "<Ipv6Enabled>false</Ipv6Enabled><Enabled>true</Enabled>",
        },
        Create {
            case: "a tag set",
            name: "routing-endpoint-tagged",
            members: "<Tags><Items><Tag><Key>team</Key><Value>edge</Value></Tag></Items></Tags>",
        },
    ]
}

impl Create {
    fn xml(&self) -> String {
        format!(
            "<CreateConnectionGroupRequest \
             xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
             <Name>{}</Name>{}</CreateConnectionGroupRequest>",
            self.name, self.members
        )
    }
}

/// Whether `value` is what a connection group publishes as its `RoutingEndpoint`: a DNS host
/// name in the zone CloudFront assigns its own resources names in, whose first label is the
/// one this service minted for the group.
///
/// `pub(crate)` so a sibling suite that reads the same member reads the same predicate rather
/// than growing a copy of it.
pub(crate) fn is_a_published_routing_endpoint(value: &str) -> bool {
    let Some(label) = value.strip_suffix(CLOUDFRONT_DOMAIN_SUFFIX) else {
        return false;
    };
    is_a_dns_host(value) && !label.is_empty() && !label.contains('.')
}

/// Whether `value` is a DNS HOST NAME: two or more dot-separated labels, each a non-empty run
/// of the lowercase letters, digits and hyphens a DNS label is written in and neither opening
/// nor closing on a hyphen, with the leading label alphanumeric — so no port, no scheme, no URI
/// path and no address literal is one.
///
/// The form a client resolves and installs in a DNS record, which is what the member is
/// documented to carry.
pub(crate) fn is_a_dns_host(value: &str) -> bool {
    let labels: Vec<&str> = value.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|label| {
            !label.is_empty()
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|held| held.is_ascii_lowercase() || held.is_ascii_digit() || held == '-')
        })
        && labels[0]
            .chars()
            .all(|held| held.is_ascii_lowercase() || held.is_ascii_digit())
}

/// Assert `endpoint` is the DNS name a connection group publishes: a host name in CloudFront's
/// own zone, and nothing a client would have to take apart before it could put it in a record.
///
/// `pub(crate)` for the same reason [`is_a_published_routing_endpoint`] is.
pub(crate) fn assert_published_name(case: &str, endpoint: &str) {
    assert!(
        is_a_dns_host(endpoint),
        "case {case}: expected a DNS host name a tenant's own record is pointed at, got \
         {endpoint:?}"
    );
    // A routing endpoint is a HOST and nothing else: no scheme, no URI path and no port, which
    // a client installing it in a DNS record would have to take apart first.
    assert!(
        !endpoint.contains('/') && !endpoint.contains(':') && !endpoint.is_empty(),
        "case {case}: expected a host and nothing else, got {endpoint:?}"
    );
    assert!(
        endpoint
            .to_ascii_lowercase()
            .ends_with(CLOUDFRONT_DOMAIN_SUFFIX),
        "case {case}: expected a name in CloudFront's own zone ({CLOUDFRONT_DOMAIN_SUFFIX}), \
         the zone this service assigns its resources names in, got {endpoint:?}"
    );
    assert!(
        is_a_published_routing_endpoint(endpoint),
        "case {case}: expected the predicate the sibling suites read to agree, got {endpoint:?}"
    );
}

/// The text of `member` in `answer`'s `ConnectionGroup`, which every read below is compared
/// through.
fn group_member(answer: &Answer, member: &str, case: &str) -> String {
    answer
        .root()
        .find_text(member)
        .unwrap_or_else(|| panic!("case {case}: the answer carries no {member}: {}", answer.raw))
        .to_string()
}

/// Create the connection group `create` describes and answer `(Id, RoutingEndpoint, ETag)`.
///
/// `pub(crate)` for the same reason [`Create`] is.
pub(crate) async fn created_group(
    router: &MultiServiceRouter,
    create: &Create,
) -> (String, String, String) {
    let answer = create_connection_group(router, &create.xml()).await;
    assert_eq!(
        answer.status, 201,
        "case {}: expected the group to be created, got {} with {}",
        create.case, answer.status, answer.raw
    );
    (
        group_member(&answer, "Id", create.case),
        group_member(&answer, "RoutingEndpoint", create.case),
        answer.header("etag").to_string(),
    )
}

// ---------------------------------------------------------------------------
// The rule over every projection
// ---------------------------------------------------------------------------

/// Every connection group publishes the DNS name assigned to it, that name is the group's own,
/// and every projection of the group reports the one value: the read by id, by name and by ARN,
/// the read by the endpoint itself, and the update — which changes the group's settings without
/// moving the endpoint it was assigned. The name is NOT the address this emulator answers the
/// group's tenants on: that address is the data plane's own addressing, which no member of the
/// group publishes.
#[tokio::test]
async fn every_connection_group_publishes_one_dns_name() {
    let (router, engine) = emulator_with_engine();
    let mut published: BTreeSet<String> = BTreeSet::new();
    for create in create_table() {
        let (id, endpoint, etag) = created_group(&router, &create).await;
        let case = create.case;
        assert_published_name(case, &endpoint);
        assert_ne!(
            endpoint,
            connection_group_listener_authority(&engine, case, &id),
            "case {case}: expected the published endpoint to be the DNS name assigned to the \
             group rather than the address this service answers it on"
        );
        assert!(
            published.insert(endpoint.clone()),
            "case {case}: the endpoint {endpoint:?} was published for a second group"
        );

        // Every read of the group reports that one name, whichever identifier addresses
        // it: "The ID, name, or Amazon Resource Name (ARN) of the connection group".
        let arn = group_member(&get_connection_group(&router, &id).await, "Arn", case);
        for identifier in [id.clone(), create.name.to_string(), arn] {
            let read = get_connection_group(&router, &identifier).await;
            assert_eq!(
                read.status, 200,
                "case {case}: expected the group to be readable by {identifier:?}, got {} with {}",
                read.status, read.raw
            );
            let reported = group_member(&read, "RoutingEndpoint", case);
            assert_eq!(
                reported, endpoint,
                "case {case}: expected the read by {identifier:?} to report the published \
                 name {endpoint:?}, got {reported:?}"
            );
        }

        // The group is also read BY that endpoint, which is what makes the published value
        // the group's own rather than a label beside it.
        let by_endpoint = get_by_routing_endpoint(&router, &endpoint).await;
        assert_eq!(
            by_endpoint.status, 200,
            "case {case}: expected the published endpoint {endpoint:?} to resolve the group, got \
             {} with {}",
            by_endpoint.status, by_endpoint.raw
        );
        assert_eq!(
            group_member(&by_endpoint, "Id", case),
            id,
            "case {case}: expected the published endpoint to resolve the group that published it"
        );

        // An UPDATE of the group's settings reports the same endpoint: it is
        // assigned at creation, so a mutation that versions the group does not move it.
        let updated =
            update_connection_group(&router, &id, &etag, None, Some(false), Some(true)).await;
        assert_eq!(
            updated.status, 200,
            "case {case}: expected the update to land, got {} with {}",
            updated.status, updated.raw
        );
        let after_update = group_member(&updated, "RoutingEndpoint", case);
        assert_eq!(
            after_update, endpoint,
            "case {case}: expected the update to report the published name {endpoint:?}, got \
             {after_update:?}"
        );
    }
}

/// RULE over the MINT: however many groups the account already holds, the endpoint each new
/// group is assigned is a name of its own — so the form is a property of every draw and not
/// of the first one. The series is walked rather than one create repeated, because what the rule
/// generalises over here is which draw of the mint the endpoint came from.
#[tokio::test]
async fn every_draw_of_the_mint_is_a_dns_name_of_its_own() {
    let (router, _engine) = emulator_with_engine();
    // Bounded, and small: what is under test is that a draw does not DEPEND on the draws before
    // it, which a short series shows as well as a long one.
    const DRAWS: usize = 8;
    let mut published: BTreeSet<String> = BTreeSet::new();
    for draw in 0..DRAWS {
        let case = format!("draw {draw} of the mint");
        let answer = create_connection_group(
            &router,
            &format!(
                "<CreateConnectionGroupRequest \
                 xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
                 <Name>routing-endpoint-draw-{draw:02}</Name>\
                 </CreateConnectionGroupRequest>"
            ),
        )
        .await;
        assert_eq!(
            answer.status, 201,
            "case {case}: expected the group to be created, got {} with {}",
            answer.status, answer.raw
        );
        let endpoint = group_member(&answer, "RoutingEndpoint", &case);
        assert_published_name(&case, &endpoint);
        assert!(
            published.insert(endpoint.clone()),
            "case {case}: the endpoint {endpoint:?} was published for a second group"
        );
    }
}

/// The group CloudFront mints BY ITSELF — "when you first create a distribution tenant and
/// you don't specify a connection group, CloudFront will automatically create a default
/// connection group for you" — publishes such a name too: the tenant that needed it is
/// routed through a group whose endpoint is a name its domain can be pointed at, exactly as
/// a group a call created is.
#[tokio::test]
async fn the_default_connection_group_publishes_a_dns_name() {
    let (router, _engine) = emulator_with_engine();
    let case = "the account's default connection group";
    let distribution = multi_tenant_distribution(&router, "ref-routing-default").await;
    // The tenant names NO connection group, which is what mints the default one. Its domain
    // is the distribution's own published address, a name this service resolves to a
    // CloudFront resource, so the claim on it is proven without a certificate request.
    let domain = tenant_domain(&router, "ref-routing-default-domain").await;
    let tenant = create_tenant(&router, &distribution, "routing-default-tenant", &domain, None).await;
    let group_id = tenant
        .root()
        .find_text("ConnectionGroupId")
        .unwrap_or_else(|| panic!("case {case}: the tenant carries no ConnectionGroupId"))
        .to_string();

    let read = get_connection_group(&router, &group_id).await;
    assert_eq!(
        read.status, 200,
        "case {case}: expected the default group to be readable, got {} with {}",
        read.status, read.raw
    );
    assert_eq!(
        group_member(&read, "IsDefault", case),
        "true",
        "case {case}: expected the group the tenant was routed through to be the default one"
    );
    let endpoint = group_member(&read, "RoutingEndpoint", case);
    assert_published_name(case, &endpoint);
}

// ---------------------------------------------------------------------------
// What the published address SERVES
// ---------------------------------------------------------------------------

/// A multi-tenant distribution whose one origin is this service's own control-plane
/// endpoint, so a viewer served through it is served the origin's real answer.
///
/// `ConnectionMode` `tenant-only` selects "a multi-tenant distribution with distribution
/// tenants"; such a distribution has no traffic domain of its own, which is exactly why its
/// viewers arrive through a connection group's routing endpoint.
///
/// `pub(crate)` so a sibling suite that dials a published routing endpoint stages the same
/// topology rather than growing a copy of it.
pub(crate) async fn multi_tenant_distribution(
    router: &MultiServiceRouter,
    reference: &str,
) -> String {
    let body = format!(
        "<DistributionConfig xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <CallerReference>{reference}</CallerReference>\
         <Origins><Quantity>1</Quantity><Items>\
         <Origin><Id>primary</Id><DomainName>{HOST}</DomainName></Origin>\
         </Items></Origins>\
         <DefaultCacheBehavior><TargetOriginId>primary</TargetOriginId>\
         <ViewerProtocolPolicy>allow-all</ViewerProtocolPolicy></DefaultCacheBehavior>\
         <Comment>{reference}</Comment><Enabled>true</Enabled>\
         <ConnectionMode>tenant-only</ConnectionMode>\
         </DistributionConfig>"
    );
    let created = create_distribution(router, &body).await;
    assert_eq!(
        created.status, 201,
        "case {reference}: expected the multi-tenant distribution to be created, got {} with {}",
        created.status, created.raw
    );
    created
        .root()
        .find_text("Id")
        .unwrap_or_else(|| panic!("case {reference}: the create carries no Id"))
        .to_string()
}

/// A domain a tenant may claim without a certificate request: a name this service already
/// resolves to a CloudFront resource of this account, which is the one proof of control its
/// DNS view holds. A standard distribution's own published address is such a name.
async fn tenant_domain(router: &MultiServiceRouter, reference: &str) -> String {
    let created = create_distribution(
        router,
        &crate::distribution_lifecycle::config("the domain a tenant claims", reference).xml(),
    )
    .await;
    assert_eq!(
        created.status, 201,
        "case {reference}: expected the distribution whose address the tenant claims to be \
         created, got {} with {}",
        created.status, created.raw
    );
    created
        .root()
        .find_text("DomainName")
        .unwrap_or_else(|| panic!("case {reference}: the create carries no DomainName"))
        .to_string()
}

/// Create a distribution tenant of `distribution` holding `domain`, routed through
/// `connection_group` when the caller names one.
async fn create_tenant(
    router: &MultiServiceRouter,
    distribution: &str,
    name: &str,
    domain: &str,
    connection_group: Option<&str>,
) -> Answer {
    let group = connection_group
        .map(|group| format!("<ConnectionGroupId>{group}</ConnectionGroupId>"))
        .unwrap_or_default();
    let body = format!(
        "<CreateDistributionTenantRequest \
         xmlns=\"http://cloudfront.amazonaws.com/doc/{API_VERSION}/\">\
         <DistributionId>{distribution}</DistributionId><Name>{name}</Name>\
         <Domains><member><Domain>{}</Domain></member></Domains>{group}\
         <Enabled>true</Enabled></CreateDistributionTenantRequest>",
        escape(domain)
    );
    let created = create_distribution_tenant(router, &body).await;
    assert_eq!(
        created.status, 201,
        "case {name}: expected the tenant to be created, got {} with {}",
        created.status, created.raw
    );
    created
}

/// WHERE the group's tenants are answered: a viewer that dials the listener this emulator
/// opened for the group, under the DOMAIN of a tenant the group routes — which is what a DNS
/// record pointing that domain at the group's published name makes a client do, once the name
/// resolves — is served that tenant's distribution, the origin's own answer reported as a cache
/// miss, while the same address serves no tenant of another group and none at all for a host it
/// routes nowhere.
#[tokio::test]
async fn the_address_of_a_connection_group_serves_the_tenants_it_routes() {
    let (router, engine) = emulator_with_engine();
    let distribution = multi_tenant_distribution(&router, "ref-routing-serves").await;
    let (routing_group, routed_name, _) = created_group(
        &router,
        &Create {
            case: "the group a tenant is routed through",
            name: "routing-endpoint-serving",
            members: "",
        },
    )
    .await;
    let (other_group, other_name, _) = created_group(
        &router,
        &Create {
            case: "a group that routes nothing",
            name: "routing-endpoint-empty",
            members: "",
        },
    )
    .await;
    // Each group PUBLISHES the DNS name assigned to it, and this emulator answers that group's
    // tenants at a listener of its own — the data plane's own addressing, read off the store.
    let routed_endpoint =
        connection_group_listener_authority(&engine, "the group a tenant is routed through", &routing_group);
    let other_endpoint =
        connection_group_listener_authority(&engine, "a group that routes nothing", &other_group);
    for (case, published, address) in [
        (
            "the group a tenant is routed through",
            &routed_name,
            &routed_endpoint,
        ),
        ("a group that routes nothing", &other_name, &other_endpoint),
    ] {
        assert_published_name(case, published);
        assert_ne!(
            published, address,
            "case {case}: expected the published name and the address this service answers the \
             group on to be different values"
        );
    }

    // The tenant's domain is the address a standard distribution of this account publishes:
    // a name this service resolves, so the claim is proven without a certificate request.
    let domain = tenant_domain(&router, "ref-routing-serves-domain").await;
    create_tenant(
        &router,
        &distribution,
        "routing-serving-tenant",
        &domain,
        Some(&routing_group),
    )
    .await;

    // The viewer dials the address the group is answered on, under the tenant's own domain —
    // which is what a DNS record pointing that domain at the group makes a client do.
    let served = dial_as(&routed_endpoint, "GET", &viewer_path(), &domain).await;
    assert!(
        served.starts_with("HTTP/1.1 200"),
        "expected the group's address to serve the tenant's distribution, got {served:?}"
    );
    assert!(
        served.contains(ORIGIN_DOCUMENT),
        "expected the origin's own document through the tenant's distribution, got {served:?}"
    );
    assert!(
        served
            .to_ascii_lowercase()
            .contains("x-cache: miss from cloudfront"),
        "expected the edge to report a cache miss, got {served:?}"
    );

    // The SAME address serves nothing for a host it routes to no tenant: the address is the
    // group's, and a group routes exactly the tenants whose domains it holds.
    let unrouted = dial_as(&routed_endpoint, "GET", &viewer_path(), &routed_name).await;
    assert!(
        !unrouted.contains(ORIGIN_DOCUMENT),
        "expected no distribution to be served for a host this address routes nowhere, got \
         {unrouted:?}"
    );

    // And another group's address does not serve this group's tenant: two groups are two
    // addresses, each serving its own tenants.
    let elsewhere = dial_as(&other_endpoint, "GET", &viewer_path(), &domain).await;
    assert!(
        !elsewhere.contains(ORIGIN_DOCUMENT),
        "expected a group that routes no tenant to serve none, got {elsewhere:?}"
    );
}
