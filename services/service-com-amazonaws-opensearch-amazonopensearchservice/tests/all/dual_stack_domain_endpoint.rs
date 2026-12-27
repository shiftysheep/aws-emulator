// SPDX-License-Identifier: CC0-1.0

//! The DUAL-STACK endpoint of a domain: what it resolves to, and that the address type a domain
//! was provisioned in dual-stack mode with cannot be moved.
//!
//! Two rules, each over a SET of inputs rather than one recorded call:
//!
//! * **every value a domain publishes for its VERSION 2 endpoint resolves to addresses of BOTH
//!   address families, while every value it publishes for an endpoint reached over IPv4 resolves
//!   to IPv4 addresses alone.** `DomainStatus$EndpointV2` is provisioned by one setting — "if
//!   `IPAddressType` [is] set to `dualstack`, a version 2 domain endpoint is provisioned. This
//!   endpoint functions like a normal endpoint, except that it works with both IPv4 and IPv6 IP
//!   addresses" — so a client configured with that endpoint resolves it to an IPv6 address as
//!   well as an IPv4 one, and a client configured with the IPv4 endpoint resolves it to no IPv6
//!   address at all. Both spellings of each endpoint are answered, because both are values a
//!   client is handed and then resolves: the address the control plane publishes, and the host
//!   AWS names that endpoint by. The rows span the access modes a domain publishes an endpoint
//!   in and the spellings a resolver may be handed a value in;
//! * **a domain provisioned in dual-stack mode cannot have its `IPAddressType` moved**:
//!   `UpdateDomainConfig` asking for any other value is refused with the modelled
//!   `ValidationException` (HTTP 400) and the domain keeps `dualstack`, while every change that
//!   does not take a domain out of dual-stack mode is admitted. The rows span both stored values
//!   against both requested ones, a change that names no address type at all, and a dry run of
//!   the refused change.
//!
//! Every case drives the real wire path — a `restJson1` request through the multi-service router
//! into the mounted service — so what is asserted is what a client sees. The harness comes from
//! [`super::domain_lifecycle`]; this suite adds no second copy of it. The names are read through
//! the register the resolvers of this emulator ask
//! (`service_common::published_resource_names`), which is where this service records what its
//! endpoints resolve to.

use std::collections::BTreeSet;
use std::net::IpAddr;

use serde_json::{json, Value};
use service_common::published_resource_names::{PublishedNameAnswer, PublishedResourceNameRegister};
use service_com_amazonaws_opensearch_amazonopensearchservice::state::{
    ENDPOINTS_KEY_VPC, ENDPOINTS_KEY_VPC_DUALSTACK,
};

use super::domain_lifecycle::{error_code, settled_domain, Emulator, DEFAULT_ACCESS_KEY_ID};
use super::published_domain_address::{at_address, served_authority};

/// `IPAddressType`'s two values (`smithy_query(query="shape",shape="IPAddressType")`): the
/// setting that decides whether a domain has a version 2 endpoint beside its IPv4 one.
const DUALSTACK: &str = "dualstack";
/// See [`DUALSTACK`].
const IPV4: &str = "ipv4";

/// The sentence the service refuses a change to a dual-stack domain's address type with — fixed
/// text, with no variable part.
const FIXED_IN_DUALSTACK: &str =
    "Domains in dualstack mode are not allowed to change IP Address Type";

/// A `CreateDomain` body for a domain of `ip_address_type`, reached inside a VPC where
/// `vpc_options` are given.
fn create_body(name: &str, ip_address_type: Option<&str>, vpc_options: Option<Value>) -> Value {
    let mut body = json!({
        "DomainName": name,
        "ClusterConfig": { "InstanceType": "t3.small.search", "InstanceCount": 1 },
        "EBSOptions": { "EBSEnabled": true, "VolumeType": "gp3", "VolumeSize": 10 },
    });
    if let Some(ip_address_type) = ip_address_type {
        body["IPAddressType"] = json!(ip_address_type);
    }
    if let Some(vpc_options) = vpc_options {
        body["VPCOptions"] = vpc_options;
    }
    body
}

/// One endpoint of a settled domain: which member published it, the value a client was handed,
/// and whether that endpoint works over both address families.
struct Endpoint {
    member: String,
    value: String,
    dual_stack: bool,
}

/// Every endpoint `status` publishes, as [`Endpoint`] rows: the public endpoint, its version 2
/// twin, and each entry of the VPC-access map — the `vpcv2` one of which is that domain's
/// dual-stack endpoint.
fn published_endpoints(status: &Value, case: &str) -> Vec<Endpoint> {
    let mut found: Vec<Endpoint> = Vec::new();
    for (member, dual_stack) in [("Endpoint", false), ("EndpointV2", true)] {
        match &status[member] {
            Value::Null => {}
            Value::String(value) => found.push(Endpoint {
                member: member.to_string(),
                value: value.clone(),
                dual_stack,
            }),
            other => panic!("case {case:?}: expected {member} to be a string, got {other:?}"),
        }
    }
    if let Value::Object(map) = &status["Endpoints"] {
        for (key, value) in map {
            let value = value.as_str().unwrap_or_else(|| {
                panic!("case {case:?}: expected an address under Endpoints[{key:?}], got {value:?}")
            });
            found.push(Endpoint {
                member: format!("Endpoints.{key}"),
                value: value.to_string(),
                dual_stack: key == ENDPOINTS_KEY_VPC_DUALSTACK,
            });
        }
    }
    found
}

/// The hosts AWS NAMES this domain's endpoints by, as [`Endpoint`] rows, read out of the store
/// the way the data plane reads them — none of them is published, so what a case asserts is that
/// the name the record really holds resolves, rather than a shape spelled out here.
fn announced_hosts(emulator: &Emulator, domain: &str) -> Vec<Endpoint> {
    let store = emulator.store();
    let held = store.lock();
    let record = held
        .domains
        .get(domain)
        .unwrap_or_else(|| panic!("expected the store to hold the domain {domain:?}"));
    match record.vpc_access_hosts() {
        Some(hosts) => hosts
            .into_iter()
            .map(|(key, host)| Endpoint {
                dual_stack: key == ENDPOINTS_KEY_VPC_DUALSTACK,
                member: format!("the host AWS names the {key} endpoint by"),
                value: host,
            })
            .collect(),
        None => [
            Some(Endpoint {
                member: "the host AWS names the endpoint by".to_string(),
                value: record.endpoint.clone(),
                dual_stack: false,
            }),
            Some(Endpoint {
                member: "the name this emulator announces the endpoint at".to_string(),
                value: record.announced_host(),
                dual_stack: false,
            }),
            record.endpoint_v2_host().map(|host| Endpoint {
                member: "the host AWS names the version 2 endpoint by".to_string(),
                value: host,
                dual_stack: true,
            }),
        ]
        .into_iter()
        .flatten()
        .collect(),
    }
}

/// The addresses `value` resolves to, as the register the resolvers of this emulator ask answers
/// it.
fn resolved(emulator: &Emulator, value: &str) -> Vec<IpAddr> {
    let register = PublishedResourceNameRegister::of(&**emulator.engine())
        .expect("the engine vends the register of published names");
    match register.answer(value) {
        Some(PublishedNameAnswer::Addresses(addresses)) => addresses,
        Some(PublishedNameAnswer::Nonexistent(..)) | None => Vec::new(),
    }
}

/// Assert that `endpoint` resolves to the families its own kind answers over: IPv4 always, and
/// IPv6 exactly when it is the version 2 endpoint.
///
/// Every spelling a resolver may be handed the value in is held to it — as published, fully
/// qualified with the root dot, and in upper case — because a name is resolved without regard to
/// either.
fn assert_resolves(emulator: &Emulator, case: &str, endpoint: &Endpoint) {
    for spelling in [
        endpoint.value.clone(),
        format!("{}.", endpoint.value),
        endpoint.value.to_ascii_uppercase(),
    ] {
        let addresses = resolved(emulator, &spelling);
        let families: BTreeSet<bool> = addresses.iter().map(IpAddr::is_ipv6).collect();
        assert!(
            families.contains(&false),
            "case {case:?}, {} as {spelling:?}: expected an IPv4 address, got {addresses:?}",
            endpoint.member
        );
        assert_eq!(
            families.contains(&true),
            endpoint.dual_stack,
            "case {case:?}, {} as {spelling:?}: expected an IPv6 address {}, got {addresses:?}",
            endpoint.member,
            endpoint.dual_stack
        );
        // An IPv6 address of a dual-stack endpoint is a real IPv6 address rather than an IPv4
        // address written in IPv6 form, which is what a client asking for AAAA records is
        // answered with.
        for address in &addresses {
            if let IpAddr::V6(six) = address {
                assert!(
                    six.to_ipv4_mapped().is_none(),
                    "case {case:?}, {} as {spelling:?}: expected a real IPv6 address, got \
                     {address:?}",
                    endpoint.member
                );
            }
        }
    }
}

/// RULE: the version 2 endpoint of a `dualstack` domain resolves to addresses of both families
/// and an endpoint reached over IPv4 resolves to IPv4 addresses alone — for the address the
/// control plane publishes and the host AWS names the endpoint by alike.
#[tokio::test]
async fn a_dual_stack_endpoint_resolves_over_both_families() {
    // (case, the domain, the IPAddressType the create names, the VPCOptions it carries)
    let rows: Vec<(&str, &str, Option<&str>, Option<Value>)> = vec![
        ("a public domain naming no address type", "ds-plain", None, None),
        ("a public ipv4 domain", "ds-ipv4", Some(IPV4), None),
        ("a public dualstack domain", "ds-dual", Some(DUALSTACK), None),
        (
            "an ipv4 domain reached inside a VPC",
            "ds-vpc-ipv4",
            Some(IPV4),
            Some(json!({
                "SubnetIds": ["subnet-0123456789abcdef0"],
                "SecurityGroupIds": ["sg-0123456789abcdef0"],
            })),
        ),
        (
            "a dualstack domain reached inside a VPC",
            "ds-vpc-dual",
            Some(DUALSTACK),
            Some(json!({ "SubnetIds": ["subnet-00000000000000001"] })),
        ),
    ];
    let emulator = Emulator::new();
    for (case, domain, ip_address_type, vpc_options) in rows {
        let created = emulator
            .create(create_body(domain, ip_address_type, vpc_options))
            .await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the create to be accepted, got {} with {:?}",
            created.status, created.body
        );
        let status = settled_domain(&emulator, domain).await;
        let published = published_endpoints(&status, case);
        assert!(
            !published.is_empty(),
            "case {case:?}: expected the settled domain to publish an endpoint, got {status:?}"
        );
        // A dual-stack domain has a version 2 endpoint and an IPv4-only one has none, which is
        // what the setting decides.
        let expected_dual = ip_address_type == Some(DUALSTACK);
        assert_eq!(
            published.iter().any(|endpoint| endpoint.dual_stack),
            expected_dual,
            "case {case:?}: expected a version 2 endpoint {expected_dual}, got {:?}",
            published
                .iter()
                .map(|endpoint| (endpoint.member.clone(), endpoint.value.clone()))
                .collect::<Vec<(String, String)>>()
        );
        for endpoint in published.iter().chain(announced_hosts(&emulator, domain).iter()) {
            assert_resolves(&emulator, case, endpoint);
        }
        // The IPv4 endpoint of the SAME domain resolves to no IPv6 address, so a client
        // configured with it is never handed one.
        let ipv4_endpoints: Vec<&Endpoint> = published
            .iter()
            .filter(|endpoint| {
                endpoint.member == "Endpoint" || endpoint.member == format!("Endpoints.{ENDPOINTS_KEY_VPC}")
            })
            .collect();
        assert!(
            !ipv4_endpoints.is_empty(),
            "case {case:?}: expected an endpoint reached over IPv4, got {status:?}"
        );
    }
}

/// RULE (the reachability half of the rule above): the IPv6 address a dual-stack domain's
/// version 2 endpoint resolves to is an address this emulator answers THAT domain at — a client
/// that resolved the endpoint and sent to the address it was answered reaches the domain's own
/// cluster, and not another domain's.
///
/// Two domains, so a served answer is read as THAT domain's rather than as any 200: each one's
/// own IPv6 authority must answer its own cluster. The port is the one the domain's own listener
/// answers on, read out of the engine's store rather than spelled out here.
#[tokio::test]
async fn the_address_a_dual_stack_endpoint_resolves_to_serves_that_domain() {
    let emulator = Emulator::new();
    let account = ::engine::emulator_account_id();
    let domains = ["dual-reach-one", "dual-reach-two"];
    for domain in domains {
        let created = emulator
            .create(create_body(domain, Some(DUALSTACK), None))
            .await;
        assert_eq!(
            created.status, 200,
            "case {domain:?}: expected the create to be accepted, got {} with {:?}",
            created.status, created.body
        );
    }
    for domain in domains {
        let status = settled_domain(&emulator, domain).await;
        let published = status["EndpointV2"].as_str().unwrap_or_else(|| {
            panic!("case {domain:?}: expected a published EndpointV2, got {status:?}")
        });
        let answered = resolved(&emulator, published);
        let over_six: Vec<IpAddr> = answered
            .iter()
            .copied()
            .filter(|address| address.is_ipv6())
            .collect();
        assert!(
            !over_six.is_empty(),
            "case {domain:?}: expected the version 2 endpoint to resolve over IPv6, got \
             {answered:?}"
        );
        // The port the domain's own listener answers on, which is what a client joins onto the
        // address it resolved.
        let authority = served_authority(&emulator, domain);
        let port = ::service_common::data_plane_addressing::addressed_port(Some(&authority))
            .unwrap_or_else(|| panic!("case {domain:?}: expected a port in {authority:?}"));
        for address in over_six {
            let dialled = format!("[{address}]:{port}");
            let banner = at_address(
                &emulator,
                &dialled,
                DEFAULT_ACCESS_KEY_ID,
                "GET",
                "/",
                None,
            )
            .await;
            assert_eq!(
                banner.status, 200,
                "case {domain:?}: expected 200 from GET / at {dialled:?}, got {} with {:?}",
                banner.status, banner.body
            );
            assert_eq!(
                banner.body["cluster_name"].as_str(),
                Some(format!("{account}:{domain}").as_str()),
                "case {domain:?}: expected {dialled:?} to serve this domain's own cluster, got \
                 {:?}",
                banner.body
            );
        }
    }
}

/// RULE: a domain provisioned in dual-stack mode keeps that address type — a change asking for
/// any other value is refused with the modelled `ValidationException`, and the stored value is
/// untouched — while every change that does not take a domain out of dual-stack mode is
/// admitted.
#[tokio::test]
async fn a_dualstack_domain_cannot_leave_dual_stack_mode() {
    /// One change to ask for: the value the domain holds, the value the request names, whether
    /// the request is a dry run, and whether the service admits it.
    struct Row {
        case: &'static str,
        domain: &'static str,
        stored: Option<&'static str>,
        requested: Option<&'static str>,
        dry_run: bool,
        admitted: bool,
    }

    let rows: &[Row] = &[
        Row {
            case: "a dualstack domain asked for ipv4",
            domain: "revert-dual-ipv4",
            stored: Some(DUALSTACK),
            requested: Some(IPV4),
            dry_run: false,
            admitted: false,
        },
        Row {
            case: "a dry run of that same change",
            domain: "revert-dual-dry",
            stored: Some(DUALSTACK),
            requested: Some(IPV4),
            dry_run: true,
            admitted: false,
        },
        Row {
            case: "a dualstack domain asked for dualstack again",
            domain: "revert-dual-dual",
            stored: Some(DUALSTACK),
            requested: Some(DUALSTACK),
            dry_run: false,
            admitted: true,
        },
        Row {
            case: "a dualstack domain asked for nothing of its address type",
            domain: "revert-dual-none",
            stored: Some(DUALSTACK),
            requested: None,
            dry_run: false,
            admitted: true,
        },
        Row {
            case: "an ipv4 domain asked for dualstack",
            domain: "revert-ipv4-dual",
            stored: Some(IPV4),
            requested: Some(DUALSTACK),
            dry_run: false,
            admitted: true,
        },
        Row {
            case: "an ipv4 domain asked for ipv4",
            domain: "revert-ipv4-ipv4",
            stored: Some(IPV4),
            requested: Some(IPV4),
            dry_run: false,
            admitted: true,
        },
        Row {
            case: "a domain naming no address type asked for ipv4",
            domain: "revert-plain-ipv4",
            stored: None,
            requested: Some(IPV4),
            dry_run: false,
            admitted: true,
        },
    ];
    let emulator = Emulator::new();
    for row in rows {
        let case = row.case;
        let created = emulator.create(create_body(row.domain, row.stored, None)).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: expected the create to be accepted, got {} with {:?}",
            created.status, created.body
        );
        settled_domain(&emulator, row.domain).await;
        // What the domain holds before the change, which a refused change must leave alone. A
        // create naming no address type is defaulted to `ipv4` by the service itself.
        let before = emulator.describe(row.domain).await.body["DomainStatus"]["IPAddressType"]
            .as_str()
            .unwrap_or_default()
            .to_string();
        let mut change = json!({});
        if let Some(requested) = row.requested {
            change["IPAddressType"] = json!(requested);
        }
        if row.dry_run {
            change["DryRun"] = json!(true);
        }
        let answer = emulator.update_config(row.domain, change).await;
        if row.admitted {
            assert_eq!(
                answer.status, 200,
                "case {case:?}: expected the change to be admitted, got {} with {:?}",
                answer.status, answer.body
            );
        } else {
            assert_eq!(
                (answer.status, error_code(&answer).as_str()),
                (400, "ValidationException"),
                "case {case:?}: expected a 400 ValidationException, got {} with {:?}",
                answer.status,
                answer.body
            );
            assert_eq!(
                answer.body["message"].as_str(),
                Some(FIXED_IN_DUALSTACK),
                "case {case:?}: expected the sentence {FIXED_IN_DUALSTACK:?}, got {:?}",
                answer.body
            );
        }
        // The stored value: untouched by a refused change and by a dry run, and the requested
        // one once a change was applied.
        let expected = match (row.admitted, row.dry_run, row.requested) {
            (true, false, Some(requested)) => requested.to_string(),
            _unchanged => before.clone(),
        };
        let after = emulator.describe(row.domain).await;
        assert_eq!(
            after.body["DomainStatus"]["IPAddressType"].as_str(),
            Some(expected.as_str()),
            "case {case:?}: expected the domain to report {expected:?}, got {:?}",
            after.body
        );
    }
}
