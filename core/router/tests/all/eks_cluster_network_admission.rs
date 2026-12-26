// SPDX-License-Identifier: CC0-1.0

//! What Amazon EKS admits a cluster's NETWORK to be, judged against the subnets and the
//! VPC Amazon EC2 reports for the request.
//!
//! Four rules, all of them about facts only the service that owns the network can
//! answer, which is why this suite lives here rather than in the EKS crate: a subnet's
//! existence, its IPv6 associations and the Outpost it was created on are EC2's to
//! report, and so is the VPC's address space.
//!
//! * RESOLUTION FIRST: every id in `resourcesVpcConfig.subnetIds` is resolved against
//!   EC2 before any rule about the subnets TOGETHER is judged, so an id the account
//!   holds no subnet for is reported as the missing subnet it is — never through the
//!   two-Availability-Zone rule, however many ids the list carries.
//! * An `ipv6` cluster is placed only in subnets that carry an IPv6 CIDR: "If you
//!   specify `ipv6`, the VPC and subnets that you specify for cluster creation must
//!   have both `IPv4` and `IPv6` CIDR blocks assigned to them"
//!   (`smithy_query(query="shape", shape="KubernetesNetworkConfigRequest")`), and the
//!   refusal names the subnets that carry none.
//! * A LOCAL cluster — one carrying `outpostConfig` — is placed only in subnets of the
//!   Outpost it names ("The ARN of the Outpost that you want to use for your local
//!   Amazon EKS cluster on Outposts", `OutpostConfigRequest$outpostArns`), so Region
//!   subnets are refused and the refusal names them.
//! * A hybrid-node remote network may not claim address space the cluster's VPC draws
//!   from: "Each block cannot overlap with the range of the VPC CIDR blocks for your EKS
//!   resources" (`RemoteNetworkConfigRequest$remoteNodeNetworks`, and the same sentence
//!   on `remotePodNetworks`) — including a block the VPC holds through a SECONDARY
//!   association, which is as much of its address space as the primary one.
//!
//! Each rule is asserted over a TABLE whose rows differ along what it generalises over —
//! which member carried the value, whether the whole subnet set or only one of them
//! breaks the rule, whether the VPC range collided with is the primary or a secondary
//! association — and each closes with the accepted side of the same rule. Every refused
//! row is then shown to leave no cluster behind.
//!
//! Assembling the whole router costs stack (see `boot_serve.rs`), so it is built — and
//! the requests driven — on a sized thread.
//!
//! The request harness is the test crate's own: `eks_wire` for the drivers and the
//! answer, `query_wire` for the XML readers.

use std::sync::Arc;

use aws_emulator_router::{build_router, InMemoryEngine};
use smithy_server_runtime::MultiServiceRouter;

use crate::eks_wire::{cluster_body, ec2, eks, Answer, EC2_NOT_FOUND_CODE, REGION};
use crate::query_wire::element;

/// Keep this at or above `boot_serve.rs`'s stack: the same assembly runs here.
const BOOT_STACK_SIZE: usize = 64 * 1024 * 1024;

/// The class Amazon EKS refuses a bad parameter of a create with.
const INVALID_PARAMETER: &str = "InvalidParameterException";

/// The sentence a placement that cannot reach two Availability Zones is refused with —
/// the one a missing subnet must NOT be reported through.
const TWO_AZS: &str = "Subnets specified must be in at least two different AZs";

/// The primary address space of the VPC the Region subnets of this suite sit in.
const PRIMARY_CIDR: &str = "10.71.0.0/16";

/// A SECONDARY block associated with that same VPC — as much of its address space as
/// the primary one, which is the point of the row that collides with it.
const SECONDARY_CIDR: &str = "10.82.0.0/16";

/// An Outpost ARN a local cluster could name. Which Outpost it is does not matter to
/// the rule: what matters is that the subnets the request names belong to none.
fn outpost_arn() -> String {
    format!(
        "arn:aws:outposts:{REGION}:{}:outpost/op-0123456789abcdef0",
        engine::emulator_account_id()
    )
}

/// A `CreateCluster` body naming `subnets`, with `members` merged in.
fn request(name: &str, subnets: &[String], members: serde_json::Value) -> serde_json::Value {
    let mut body = cluster_body(name, subnets);
    let (Some(body_members), Some(extra)) = (body.as_object_mut(), members.as_object()) else {
        panic!("both the request and the members merged into it must be objects");
    };
    for (key, value) in extra {
        body_members.insert(key.clone(), value.clone());
    }
    body
}

/// The subnet ids a sentence of this API names, rendered as that sentence renders them:
/// comma-separated inside brackets, in the id order EC2 reports subnets in.
fn named(subnet_ids: &[&String]) -> String {
    let mut ids: Vec<&str> = subnet_ids.iter().map(|id| id.as_str()).collect();
    ids.sort_unstable();
    format!("[{}]", ids.join(", "))
}

/// One `/64` of `vpc_ipv6`, the Amazon-provided `/56` a dual-stack VPC holds: a `/56`
/// fixes everything but the low eight bits of the fourth group, so `index` picks one of
/// the `/64`s it contains.
fn subnet_ipv6_block(vpc_ipv6: &str, index: u16) -> String {
    let (address, _) = vpc_ipv6
        .split_once('/')
        .unwrap_or_else(|| panic!("the VPC's IPv6 block must be a CIDR block, got {vpc_ipv6:?}"));
    let address: std::net::Ipv6Addr = address
        .parse()
        .unwrap_or_else(|_| panic!("the VPC's IPv6 block must be an address, got {vpc_ipv6:?}"));
    let mut segments = address.segments();
    segments[3] |= index;
    format!("{}/64", std::net::Ipv6Addr::from(segments))
}

/// Create a VPC through EC2 itself and answer its id and its IPv6 block, if it was asked
/// for one.
fn given_vpc(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    cidr_block: &str,
    dual_stack: bool,
) -> (String, Option<String>) {
    let mut params: Vec<(&str, &str)> = vec![("CidrBlock", cidr_block)];
    if dual_stack {
        params.push(("AmazonProvidedIpv6CidrBlock", "true"));
    }
    let created = ec2(router, runtime, "CreateVpc", &params);
    assert_eq!(
        created.status, 200,
        "setup: CreateVpc {cidr_block} must succeed, got {created:?}"
    );
    let vpc_id = element(&created.text, "vpcId");
    let ipv6 = dual_stack.then(|| {
        let block = element(&created.text, "ipv6CidrBlock");
        assert!(
            !block.is_empty(),
            "setup: a dual-stack VPC must report an IPv6 block, got {created:?}"
        );
        block
    });
    (vpc_id, ipv6)
}

/// Create one subnet through EC2 itself and answer its id.
fn given_subnet(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    vpc_id: &str,
    cidr_block: &str,
    zone: &str,
    ipv6_cidr_block: Option<&str>,
) -> String {
    let mut params: Vec<(&str, &str)> = vec![
        ("VpcId", vpc_id),
        ("CidrBlock", cidr_block),
        ("AvailabilityZone", zone),
    ];
    if let Some(block) = ipv6_cidr_block {
        params.push(("Ipv6CidrBlock", block));
    }
    let created = ec2(router, runtime, "CreateSubnet", &params);
    assert_eq!(
        created.status, 200,
        "setup: CreateSubnet {cidr_block} in {zone} must succeed, got {created:?}"
    );
    element(&created.text, "subnetId")
}

/// Assert one refusal: the status, the class and the whole sentence.
fn refused_with(answer: &Answer, case: &str, message: &str) {
    assert_eq!(
        (answer.status, answer.error_type.as_deref()),
        (400, Some(INVALID_PARAMETER)),
        "case {case:?}: expected 400 {INVALID_PARAMETER}, got {answer:?}"
    );
    assert_eq!(
        answer.message(),
        message,
        "case {case:?}: expected the sentence {message:?}, got {:?}",
        answer.message()
    );
}

/// Assert the cluster `name` was never created.
fn left_no_cluster(
    router: &MultiServiceRouter,
    runtime: &tokio::runtime::Runtime,
    case: &str,
    name: &str,
) {
    let read = eks(router, runtime, "GET", &format!("/clusters/{name}"), None);
    assert_eq!(
        (read.status, read.error_type.as_deref()),
        (404, Some("ResourceNotFoundException")),
        "case {case:?}: a refused create must leave no cluster, got {read:?}"
    );
}

#[test]
fn a_cluster_network_is_admitted_on_what_ec2_reports_for_it() {
    std::thread::Builder::new()
        .name("eks-cluster-network-admission".to_string())
        .stack_size(BOOT_STACK_SIZE)
        .spawn(|| {
            let engine: Arc<InMemoryEngine> = Arc::new(InMemoryEngine::new());
            let mut router = build_router(engine);
            router.set_request_authentication(false);
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .expect("a current-thread runtime");

            let zone_a = format!("{REGION}a");
            let zone_b = format!("{REGION}b");
            let zone_c = format!("{REGION}c");

            // The Region network: one IPv4-only VPC with a secondary association, two
            // subnets in two zones, and a third subnet that is deleted below.
            let (region_vpc, _) = given_vpc(&router, &runtime, PRIMARY_CIDR, false);
            let associated = ec2(
                &router,
                &runtime,
                "AssociateVpcCidrBlock",
                &[("VpcId", region_vpc.as_str()), ("CidrBlock", SECONDARY_CIDR)],
            );
            assert_eq!(
                associated.status, 200,
                "setup: the secondary association must succeed, got {associated:?}"
            );
            let region_a = given_subnet(
                &router,
                &runtime,
                &region_vpc,
                "10.71.1.0/24",
                &zone_a,
                None,
            );
            let region_b = given_subnet(
                &router,
                &runtime,
                &region_vpc,
                "10.71.2.0/24",
                &zone_b,
                None,
            );
            let doomed = given_subnet(
                &router,
                &runtime,
                &region_vpc,
                "10.71.3.0/24",
                &zone_c,
                None,
            );
            let region_subnets = vec![region_a.clone(), region_b.clone()];

            // The dual-stack network: a VPC with an Amazon-provided IPv6 block, two
            // subnets that carry a /64 of it, and one that carries none.
            let (dual_vpc, dual_ipv6) = given_vpc(&router, &runtime, "10.91.0.0/16", true);
            let dual_ipv6 = dual_ipv6.expect("the dual-stack VPC reports an IPv6 block");
            let dual_a = given_subnet(
                &router,
                &runtime,
                &dual_vpc,
                "10.91.1.0/24",
                &zone_a,
                Some(&subnet_ipv6_block(&dual_ipv6, 0)),
            );
            let dual_b = given_subnet(
                &router,
                &runtime,
                &dual_vpc,
                "10.91.2.0/24",
                &zone_b,
                Some(&subnet_ipv6_block(&dual_ipv6, 1)),
            );
            let ipv4_only = given_subnet(
                &router,
                &runtime,
                &dual_vpc,
                "10.91.3.0/24",
                &zone_c,
                None,
            );

            // ---------------------------------------------------------------
            // RESOLUTION FIRST: a deleted subnet is reported as the missing
            // subnet it is, whatever the list it arrives in says about zones.
            // ---------------------------------------------------------------
            let deleted = ec2(
                &router,
                &runtime,
                "DeleteSubnet",
                &[("SubnetId", doomed.as_str())],
            );
            assert_eq!(
                deleted.status, 200,
                "setup: DeleteSubnet must succeed, got {deleted:?}"
            );

            // Rows differ along what the rest of the list would have said: a live
            // subnet of another zone beside the deleted one (two zones, so the zone
            // rule would have passed), a live subnet of the SAME zone (one zone), and
            // the deleted subnet alone (one id, which cannot reach two zones at all).
            let missing_rows: Vec<(&str, Vec<String>)> = vec![
                (
                    "a deleted subnet beside a live one of another zone",
                    vec![doomed.clone(), region_b.clone()],
                ),
                (
                    "a deleted subnet beside a live one of its own zone",
                    vec![doomed.clone(), region_a.clone()],
                ),
                ("a deleted subnet alone", vec![doomed.clone()]),
            ];
            for (index, (case, subnets)) in missing_rows.iter().enumerate() {
                let name = format!("network-missing-subnet-{index}");
                let answer = eks(
                    &router,
                    &runtime,
                    "POST",
                    "/clusters",
                    Some(cluster_body(&name, subnets)),
                );
                assert_eq!(
                    (answer.status, answer.error_type.as_deref()),
                    (400, Some(INVALID_PARAMETER)),
                    "case {case:?}: expected 400 {INVALID_PARAMETER}, got {answer:?}"
                );
                let message = answer.message();
                assert!(
                    message.starts_with(&format!("The subnet ID '{doomed}' does not exist")),
                    "case {case:?}: the refusal must name the subnet that does not exist, \
                     got {message:?}"
                );
                assert!(
                    message.contains(EC2_NOT_FOUND_CODE),
                    "case {case:?}: the refusal must carry the answer EC2 gave, got {message:?}"
                );
                assert_ne!(
                    message, TWO_AZS,
                    "case {case:?}: a missing subnet must not be reported through the zone rule"
                );
                left_no_cluster(&router, &runtime, case, &name);
            }

            // The zone rule still holds for ids that DO resolve: two subnets of one
            // zone, and a single live subnet, are refused through it.
            for (case, subnets) in [
                (
                    "two live subnets of one zone",
                    vec![region_a.clone(), region_a.clone()],
                ),
                ("a single live subnet", vec![region_a.clone()]),
            ] {
                let name = format!("network-zones-{}", subnets.len());
                let answer = eks(
                    &router,
                    &runtime,
                    "POST",
                    "/clusters",
                    Some(cluster_body(&name, &subnets)),
                );
                refused_with(&answer, case, TWO_AZS);
                left_no_cluster(&router, &runtime, case, &name);
            }

            // ---------------------------------------------------------------
            // An `ipv6` cluster needs subnets that carry an IPv6 CIDR.
            // ---------------------------------------------------------------
            let ipv6_rows: Vec<(&str, Vec<String>, Vec<&String>)> = vec![
                (
                    "subnets that carry no IPv6 CIDR at all",
                    region_subnets.clone(),
                    vec![&region_a, &region_b],
                ),
                (
                    "one subnet of the set without an IPv6 CIDR",
                    vec![dual_a.clone(), ipv4_only.clone()],
                    vec![&ipv4_only],
                ),
            ];
            for (index, (case, subnets, without)) in ipv6_rows.iter().enumerate() {
                let name = format!("network-ipv6-{index}");
                let answer = eks(
                    &router,
                    &runtime,
                    "POST",
                    "/clusters",
                    Some(request(
                        &name,
                        subnets,
                        serde_json::json!({
                            "kubernetesNetworkConfig": { "ipFamily": "ipv6" },
                        }),
                    )),
                );
                refused_with(
                    &answer,
                    case,
                    &format!(
                        "Subnets {} must have both IPv4 and IPv6 CIDR blocks assigned to them",
                        named(without)
                    ),
                );
                left_no_cluster(&router, &runtime, case, &name);
            }

            // The accepted side: the same family over subnets that DO carry an IPv6
            // CIDR, and the other family over the IPv4-only ones.
            for (case, name, subnets, family) in [
                (
                    "ipv6 over dual-stack subnets",
                    "network-ipv6-served",
                    vec![dual_a.clone(), dual_b.clone()],
                    "ipv6",
                ),
                (
                    "ipv4 over IPv4-only subnets",
                    "network-ipv4-served",
                    region_subnets.clone(),
                    "ipv4",
                ),
            ] {
                let answer = eks(
                    &router,
                    &runtime,
                    "POST",
                    "/clusters",
                    Some(request(
                        name,
                        &subnets,
                        serde_json::json!({
                            "kubernetesNetworkConfig": { "ipFamily": family },
                        }),
                    )),
                );
                assert_eq!(
                    answer.status, 200,
                    "case {case:?}: expected the create to be served, got {answer:?} ({})",
                    answer.message()
                );
                assert_eq!(
                    answer.body["cluster"]["kubernetesNetworkConfig"]["ipFamily"],
                    serde_json::json!(family),
                    "case {case:?}: the cluster must report the family it was created \
                     with, got {}",
                    answer.text
                );
            }

            // ---------------------------------------------------------------
            // A LOCAL cluster is placed in subnets of the Outpost it names.
            // ---------------------------------------------------------------
            let outpost = outpost_arn();
            let outpost_rows: Vec<(&str, Vec<String>, Vec<&String>)> = vec![
                (
                    "a local cluster over two Region subnets",
                    region_subnets.clone(),
                    vec![&region_a, &region_b],
                ),
                (
                    "a local cluster over one Region subnet",
                    vec![region_a.clone()],
                    vec![&region_a],
                ),
            ];
            for (index, (case, subnets, outside)) in outpost_rows.iter().enumerate() {
                let name = format!("network-outpost-{index}");
                let answer = eks(
                    &router,
                    &runtime,
                    "POST",
                    "/clusters",
                    Some(request(
                        &name,
                        subnets,
                        serde_json::json!({
                            "outpostConfig": {
                                "outpostArns": [outpost],
                                "controlPlaneInstanceType": "m5.large",
                            },
                        }),
                    )),
                );
                refused_with(
                    &answer,
                    case,
                    &format!(
                        "Subnets {} are not in the Outpost {outpost} specified for your local \
                         Amazon EKS cluster on Outposts",
                        named(outside)
                    ),
                );
                left_no_cluster(&router, &runtime, case, &name);
            }

            // The accepted side: the SAME subnets, asked for as the Region cluster they
            // can carry.
            let answer = eks(
                &router,
                &runtime,
                "POST",
                "/clusters",
                Some(cluster_body("network-region-served", &region_subnets)),
            );
            assert_eq!(
                answer.status, 200,
                "case \"the same subnets without outpostConfig\": expected the create to be \
                 served, got {answer:?} ({})",
                answer.message()
            );

            // ---------------------------------------------------------------
            // A remote node or pod network may not claim the VPC's address space,
            // its secondary associations included.
            // ---------------------------------------------------------------
            let remote_rows: Vec<(&str, &str, &str, &str, &str)> = vec![
                (
                    "a remote node network over the VPC's secondary association",
                    "remoteNodeNetworks",
                    "node",
                    SECONDARY_CIDR,
                    SECONDARY_CIDR,
                ),
                (
                    "a remote node network over the VPC's primary range",
                    "remoteNodeNetworks",
                    "node",
                    "10.71.4.0/24",
                    PRIMARY_CIDR,
                ),
                (
                    "a remote pod network over the VPC's secondary association",
                    "remotePodNetworks",
                    "pod",
                    "10.82.7.0/24",
                    SECONDARY_CIDR,
                ),
            ];
            for (index, (case, member, kind, cidr, collides_with)) in
                remote_rows.iter().enumerate()
            {
                let name = format!("network-remote-{index}");
                let answer = eks(
                    &router,
                    &runtime,
                    "POST",
                    "/clusters",
                    Some(request(
                        &name,
                        &region_subnets,
                        serde_json::json!({
                            "remoteNetworkConfig": { *member: [{ "cidrs": [cidr] }] },
                        }),
                    )),
                );
                refused_with(
                    &answer,
                    case,
                    &format!(
                        "Invalid remote {kind} network: CIDR {cidr} overlaps with VPC CIDR \
                         {collides_with}"
                    ),
                );
                left_no_cluster(&router, &runtime, case, &name);
            }

            // The accepted side: a remote network outside every block the VPC holds is
            // served, and the cluster reports it.
            let name = "network-remote-served";
            let answer = eks(
                &router,
                &runtime,
                "POST",
                "/clusters",
                Some(request(
                    name,
                    &region_subnets,
                    serde_json::json!({
                        "remoteNetworkConfig": {
                            "remoteNodeNetworks": [{ "cidrs": ["192.168.40.0/24"] }],
                            "remotePodNetworks": [{ "cidrs": ["172.16.9.0/24"] }],
                        },
                    }),
                )),
            );
            assert_eq!(
                answer.status, 200,
                "case \"a remote network outside the VPC's address space\": expected the \
                 create to be served, got {answer:?} ({})",
                answer.message()
            );
            assert_eq!(
                answer.body["cluster"]["remoteNetworkConfig"]["remoteNodeNetworks"][0]["cidrs"][0],
                serde_json::json!("192.168.40.0/24"),
                "case \"a remote network outside the VPC's address space\": the cluster must \
                 report the network it was created with, got {}",
                answer.text
            );
        })
        .expect("spawn the eks cluster-network-admission thread")
        .join()
        .expect("the eks cluster-network-admission thread");
}
