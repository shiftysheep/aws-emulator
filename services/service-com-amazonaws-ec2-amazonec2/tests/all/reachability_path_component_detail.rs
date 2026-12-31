// SPDX-License-Identifier: CC0-1.0

//! WHAT a Reachability Analyzer forward-path component says about the resource it names,
//! driven over `ec2Query` — an `application/x-www-form-urlencoded` POST whose body carries
//! `Action=<Operation>`, answered with XML (README.md / OPERATIONS.md "Wire protocol").
//!
//! The rule under test: **every resource an analysis names is named by its id, its ARN and its
//! name; every hop of the path reports the network it sits in and the packet it carries; and a
//! path that was found reports the return path as well.** `AnalysisComponent` carries `Id`,
//! `Arn` ("the Amazon Resource Name (ARN) of the component") and `Name` ("the name of the
//! analysis component"), and `PathComponent` carries `Subnet`, `Vpc`, `InboundHeader` and
//! `OutboundHeader` beside the component itself
//! (`smithy_query(query="shape",shape="PathComponent")` /
//! `smithy_query(query="shape",shape="AnalysisComponent")`), so a client reading a hop can
//! place the component in the account and in the VPC without a second call;
//! `NetworkInsightsAnalysis$ReturnPathComponents` is "the components in the path from
//! destination to source", which only a packet that arrived has.
//!
//! The rows span what the rule generalises over: the KIND of resource a hop names — a network
//! interface, a security group, a route table and a network ACL all appear on one path — and,
//! for the name, both ways a resource of EC2 is called (a security group's own `GroupName`, and
//! the `Name` tag every other kind carries).

use ec2::state::{ANALYSIS_STATUS_RUNNING, ANALYSIS_STATUS_SUCCEEDED, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{element, indexed};
use super::wire::{child, child_text, document, param, set_items, Param};

/// The Region every call here is signed for; the ARNs the assertions build name it.
const REGION: &str = "us-east-1";

/// The block the VPC the path runs in is created with.
const VPC_CIDR: &str = "10.90.0.0/16";

/// The subnet the packet leaves from.
const SOURCE_SUBNET_CIDR: &str = "10.90.1.0/24";

/// The subnet the packet arrives in.
const DESTINATION_SUBNET_CIDR: &str = "10.90.2.0/24";

/// The protocol the analysed path names.
const PROTOCOL: &str = "tcp";

/// The destination port it names.
const PORT: i32 = 22;

/// The resource type the ARN of each id prefix this suite meets carries ("Resource types
/// defined by Amazon EC2", IAM Service Authorization Reference) — the ARN of an EC2 resource is
/// `arn:aws:ec2:<region>:<account>:<resource type>/<id>`, and the id's own prefix is what says
/// which type that is.
const RESOURCE_TYPE_BY_PREFIX: [(&str, &str); 6] = [
    ("eni", "network-interface"),
    ("sg", "security-group"),
    ("rtb", "route-table"),
    ("acl", "network-acl"),
    ("subnet", "subnet"),
    ("vpc", "vpc"),
];

/// One `action` call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = super::ec2_query::call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One element of a response body, or a panic naming the case.
fn member(case: &str, body: &str, name: &str) -> String {
    element(body, name).unwrap_or_else(|| panic!("case {case:?}: no <{name}> in {body}"))
}

/// The network the analysed packet crosses: one VPC, two subnets and an interface in each, with
/// a `Name` tag on the VPC and on both subnets.
///
/// Neither interface names a security group, so both are in their VPC's default group — the
/// group "your VPC automatically comes with", whose rules admit traffic from the interfaces
/// that share it — which is what makes the path reachable and so gives it a return path.
struct Network {
    vpc_id: String,
    source_interface: String,
    destination_interface: String,
}

/// Build that network over the wire, and answer it.
async fn network(case: &str, router: &MultiServiceRouter) -> Network {
    let body = ok(case, router, "CreateVpc", &[param("CidrBlock", VPC_CIDR)]).await;
    let vpc_id = member(case, &body, "vpcId");
    let mut subnets = Vec::new();
    for cidr_block in [SOURCE_SUBNET_CIDR, DESTINATION_SUBNET_CIDR] {
        let body = ok(
            case,
            router,
            "CreateSubnet",
            &[param("VpcId", &vpc_id), param("CidrBlock", cidr_block)],
        )
        .await;
        subnets.push(member(case, &body, "subnetId"));
    }
    // The name of an EC2 resource is the value of its `Name` tag, so the hops can only report
    // one for a resource that carries it.
    let mut tagged = vec![param("Tag.1.Key", "Name")];
    tagged.push(param("Tag.1.Value", "path-under-test"));
    for (index, resource_id) in [vpc_id.clone(), subnets[0].clone(), subnets[1].clone()]
        .into_iter()
        .enumerate()
    {
        tagged.push(param(&format!("ResourceId.{}", index + 1), &resource_id));
    }
    ok(case, router, "CreateTags", &tagged).await;
    let mut interfaces = Vec::new();
    for subnet_id in &subnets {
        let body = ok(
            case,
            router,
            "CreateNetworkInterface",
            &[param("SubnetId", subnet_id)],
        )
        .await;
        interfaces.push(member(case, &body, "networkInterfaceId"));
    }
    Network {
        vpc_id,
        source_interface: interfaces[0].clone(),
        destination_interface: interfaces[1].clone(),
    }
}

/// One component of a path, as the XML reports it: `(id, arn, name)`, each the empty string
/// when the member is absent.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
struct Component {
    id: String,
    arn: String,
    name: String,
}

/// The `name` child of `node` read as an [`AnalysisComponent`], or `None` when `node` has none.
fn component(node: roxmltree::Node<'_, '_>, name: &str) -> Option<Component> {
    child(node, name).map(|found| Component {
        id: child_text(found, "id").unwrap_or_default(),
        arn: child_text(found, "arn").unwrap_or_default(),
        name: child_text(found, "name").unwrap_or_default(),
    })
}

/// One hop of a path, as the assertions below read it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Hop {
    sequence_number: String,
    component: Option<Component>,
    subnet: Option<Component>,
    vpc: Option<Component>,
    inbound_header: Option<String>,
    outbound_header: Option<String>,
    /// Whether the hop reports a rule read for the packet — a security group rule or a network
    /// ACL entry.
    carries_a_rule: bool,
}

/// The protocol, addresses and destination ports a packet header states, as one string — so a
/// row can assert the header is THERE and describes the packet the path named.
fn header(node: roxmltree::Node<'_, '_>, name: &str) -> Option<String> {
    child(node, name).map(|found| {
        let addresses: Vec<String> = ["sourceAddressSet", "destinationAddressSet"]
            .into_iter()
            .flat_map(|set| {
                set_items(found, set)
                    .into_iter()
                    .map(|item| item.text().unwrap_or_default().to_string())
            })
            .collect();
        let ports: Vec<String> = set_items(found, "destinationPortRangeSet")
            .into_iter()
            .map(|range| {
                format!(
                    "{}-{}",
                    child_text(range, "from").unwrap_or_default(),
                    child_text(range, "to").unwrap_or_default()
                )
            })
            .collect();
        format!(
            "{}|{}|{}",
            child_text(found, "protocol").unwrap_or_default(),
            addresses.join(","),
            ports.join(",")
        )
    })
}

/// The hops of the `set` of `analysis`, in the order it reports them.
fn hops(analysis: roxmltree::Node<'_, '_>, set: &str) -> Vec<Hop> {
    set_items(analysis, set)
        .into_iter()
        .map(|item| Hop {
            sequence_number: child_text(item, "sequenceNumber").unwrap_or_default(),
            component: component(item, "component"),
            subnet: component(item, "subnet"),
            vpc: component(item, "vpc"),
            inbound_header: header(item, "inboundHeader"),
            outbound_header: header(item, "outboundHeader"),
            carries_a_rule: child(item, "securityGroupRule").is_some()
                || child(item, "aclRule").is_some(),
        })
        .collect()
}

/// The forward and the return path of the analysis of `path_id`, once it is no longer running.
///
/// The condition is looked at AGAIN in a loop rather than waited out, so nothing here depends
/// on how fast the host runs; the deadline is a generous multiple of the service's own
/// transition span.
async fn analyse(
    case: &str,
    router: &MultiServiceRouter,
    path_id: &str,
) -> (Vec<Hop>, Option<Vec<Hop>>) {
    let started = ok(
        case,
        router,
        "StartNetworkInsightsAnalysis",
        &[
            param("NetworkInsightsPathId", path_id),
            param("ClientToken", "component-detail"),
        ],
    )
    .await;
    assert_eq!(
        element(&started, "status").as_deref(),
        Some(ANALYSIS_STATUS_RUNNING),
        "case {case:?}: an analysis is running when the start answers, got {started}"
    );
    let analysis_id = member(case, &started, "networkInsightsAnalysisId");
    let deadline = std::time::Instant::now() + TRANSITION_DELAY * 60;
    loop {
        let body = ok(
            case,
            router,
            "DescribeNetworkInsightsAnalyses",
            &indexed("NetworkInsightsAnalysisId", &[analysis_id.as_str()]),
        )
        .await;
        let status = member(case, &body, "status");
        if status != ANALYSIS_STATUS_RUNNING {
            assert_eq!(
                status, ANALYSIS_STATUS_SUCCEEDED,
                "case {case:?}: expected the analysis to succeed, got {body}"
            );
            assert_eq!(
                element(&body, "networkPathFound").as_deref(),
                Some("true"),
                "case {case:?}: the default group admits the packet, so the path is found: \
                 {body}"
            );
            let parsed = document(case, &body);
            let analysis = parsed
                .descendants()
                .find(|node| {
                    node.is_element() && child(*node, "networkInsightsAnalysisId").is_some()
                })
                .unwrap_or_else(|| panic!("case {case:?}: no analysis reported in {body}"));
            let forward = hops(analysis, "forwardPathComponentSet");
            let returned = child(analysis, "returnPathComponentSet")
                .map(|_| hops(analysis, "returnPathComponentSet"));
            return (forward, returned);
        }
        assert!(
            std::time::Instant::now() < deadline,
            "case {case:?}: the analysis {analysis_id} must end, last read {status:?}"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// The ARN an EC2 resource of this account carries for `id`, built the way the published format
/// does from the resource type the id's prefix names.
fn expected_arn(case: &str, id: &str) -> String {
    let prefix = id
        .rsplit_once('-')
        .map(|(prefix, _)| prefix)
        .unwrap_or_default();
    let resource_type = RESOURCE_TYPE_BY_PREFIX
        .iter()
        .find(|(known, _)| *known == prefix)
        .map(|(_, resource_type)| *resource_type)
        .unwrap_or_else(|| {
            panic!("case {case:?}: {id} carries a prefix this suite's table does not name")
        });
    format!(
        "arn:aws:ec2:{REGION}:{account}:{resource_type}/{id}",
        account = engine::emulator_account_id()
    )
}

/// The rule: every hop names its component by id, ARN and — where the resource has one — name,
/// reports the subnet and VPC it sits in and the packet it carries, and the reachable path
/// reports its return path too.
#[tokio::test]
async fn every_path_component_names_the_resource_it_reports() {
    let case = "an interface-to-interface path inside one VPC";
    let (router, _engine) = super::ec2_query::emulator();
    let built = network(case, &router).await;
    let created = ok(
        case,
        &router,
        "CreateNetworkInsightsPath",
        &[
            param("Source", &built.source_interface),
            param("Destination", &built.destination_interface),
            param("Protocol", PROTOCOL),
            param("DestinationPort", &PORT.to_string()),
            param("ClientToken", "component-detail-path"),
        ],
    )
    .await;
    let path_id = member(case, &created, "networkInsightsPathId");
    let (forward, returned) = analyse(case, &router, &path_id).await;

    assert!(
        forward.len() >= 4,
        "case {case:?}: expected the path to cross the two interfaces, a group and the route \
         table at least, got {forward:?}"
    );

    // Rows: one per hop of the path, so the assertions below span every KIND of resource a hop
    // of this path names — an interface, a security group, a route table and a network ACL.
    let mut kinds: Vec<String> = Vec::new();
    for (position, hop) in forward.iter().enumerate() {
        let row = format!("{case}, hop {}", position + 1);
        assert_eq!(
            hop.sequence_number,
            (position + 1).to_string(),
            "case {row:?}: the hops are numbered from one in the order the packet meets them, \
             got {hop:?}"
        );
        let component = hop
            .component
            .clone()
            .unwrap_or_else(|| panic!("case {row:?}: expected a component, got {hop:?}"));
        assert!(
            !component.id.is_empty(),
            "case {row:?}: expected the component to name a resource, got {component:?}"
        );
        assert_eq!(
            component.arn,
            expected_arn(&row, &component.id),
            "case {row:?}: expected the ARN of {id}, got {component:?}",
            id = component.id
        );
        kinds.push(
            component
                .id
                .rsplit_once('-')
                .map(|(prefix, _)| prefix.to_string())
                .unwrap_or_default(),
        );
        // A security group is CALLED its own `GroupName`; the kinds that carry a `Name` tag
        // report it, and the route table and ACL this VPC came with carry neither, so they are
        // named by their id alone.
        if component.id.starts_with("sg-") {
            assert!(
                !component.name.is_empty(),
                "case {row:?}: a security group is called its own name, got {component:?}"
            );
        }
        for (what, named) in [("subnet", &hop.subnet), ("vpc", &hop.vpc)] {
            let placed = named
                .clone()
                .unwrap_or_else(|| panic!("case {row:?}: expected the hop's {what}, got {hop:?}"));
            assert_eq!(
                placed.arn,
                expected_arn(&row, &placed.id),
                "case {row:?}: expected the {what} to carry its own ARN, got {placed:?}"
            );
            assert_eq!(
                placed.name, "path-under-test",
                "case {row:?}: expected the {what} to report its Name tag, got {placed:?}"
            );
        }
        assert_eq!(
            hop.vpc.clone().unwrap_or_default().id,
            built.vpc_id,
            "case {row:?}: every hop of this path sits in the one VPC, got {hop:?}"
        );
        // The packet the hop carries: this trace follows ONE packet and rewrites no address, so
        // both headers describe the protocol and port the path named.
        for (what, named) in [
            ("inboundHeader", &hop.inbound_header),
            ("outboundHeader", &hop.outbound_header),
        ] {
            let stated = named
                .clone()
                .unwrap_or_else(|| panic!("case {row:?}: expected the {what}, got {hop:?}"));
            assert!(
                stated.starts_with(&format!("{PROTOCOL}|")) && stated.ends_with(&format!("{PORT}-{PORT}")),
                "case {row:?}: expected the {what} to describe the path's own packet, got \
                 {stated:?}"
            );
        }
    }

    // The kinds the rows above covered: the path crosses an interface at each end, a security
    // group and the VPC's route table, so each of those is asserted on at least once.
    for kind in ["eni", "sg", "rtb"] {
        assert!(
            kinds.iter().any(|seen| seen == kind),
            "case {case:?}: expected a {kind}- hop among {kinds:?}"
        );
    }

    // "The components in the path from destination to source": the reply crosses the same
    // components in the opposite order, renumbered from one.
    let returned = returned
        .unwrap_or_else(|| panic!("case {case:?}: a path that was found reports a return path"));
    let forward_ids: Vec<String> = forward
        .iter()
        .map(|hop| hop.component.clone().unwrap_or_default().id)
        .collect();
    let mut expected_ids = forward_ids.clone();
    expected_ids.reverse();
    let returned_ids: Vec<String> = returned
        .iter()
        .map(|hop| hop.component.clone().unwrap_or_default().id)
        .collect();
    assert_eq!(
        returned_ids, expected_ids,
        "case {case:?}: expected the reply to cross the forward components in reverse, got \
         {returned_ids:?}"
    );
    let numbers: Vec<String> = returned
        .iter()
        .map(|hop| hop.sequence_number.clone())
        .collect();
    let expected_numbers: Vec<String> = (1..=returned.len()).map(|at| at.to_string()).collect();
    assert_eq!(
        numbers, expected_numbers,
        "case {case:?}: the return path is numbered from one in the order the reply meets its \
         components, got {numbers:?}"
    );

    // Each hop of the return path carries the REPLY — the forward packet with its two ends
    // exchanged — and no rule of its own: a security group is stateful, so nothing of the
    // forward direction is what admits the reply.
    for (position, hop) in returned.iter().enumerate() {
        let row = format!("{case}, return hop {}", position + 1);
        let forward_hop = forward
            .get(forward.len() - 1 - position)
            .unwrap_or_else(|| panic!("case {row:?}: no forward hop to match"));
        assert!(
            !hop.carries_a_rule,
            "case {row:?}: expected no rule on a hop of the reply, got {hop:?}"
        );
        for (what, replied, went) in [
            ("inboundHeader", &hop.inbound_header, &forward_hop.inbound_header),
            ("outboundHeader", &hop.outbound_header, &forward_hop.outbound_header),
        ] {
            let replied = replied
                .clone()
                .unwrap_or_else(|| panic!("case {row:?}: expected the reply's {what}, got {hop:?}"));
            let went = went.clone().unwrap_or_else(|| {
                panic!("case {row:?}: the forward hop states no {what}: {forward_hop:?}")
            });
            let mut ends = addresses_of(&went);
            ends.reverse();
            assert_eq!(
                addresses_of(&replied),
                ends,
                "case {row:?}: expected the reply's {what} to run the other way, got {replied:?} \
                 for {went:?}"
            );
        }
    }
}

/// The addresses a rendered header states, in the order it states them (see [`header`]).
fn addresses_of(rendered: &str) -> Vec<String> {
    rendered
        .split('|')
        .nth(1)
        .unwrap_or_default()
        .split(',')
        .map(str::to_string)
        .collect()
}
