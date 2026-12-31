// SPDX-License-Identifier: CC0-1.0

//! End-to-end cover for WHICH paths a Network Access Scope analysis reports and WHAT the
//! finding of one says — `StartNetworkInsightsAccessScopeAnalysis` into
//! `GetNetworkInsightsAccessScopeAnalysisFindings` — driven over the wire the service actually
//! speaks: `ec2Query`, through the crate's shared [`super::ec2_query`] harness.
//!
//! The rules under test are:
//!
//! 1. the analysis reports only the paths the network CARRIES: a path whose destination's
//!    security groups admit the packet is a finding, and one whose groups admit nothing is not
//!    reported at all, whatever the scope matched;
//! 2. a finding's components are the hops the packet crosses, in sequence order, and the
//!    SECURITY GROUP whose rule admitted the packet is one of them — carrying that rule — so a
//!    client can read off WHY the path is open;
//! 3. a component is a hop the packet actually crosses: two interfaces of one subnet are not
//!    filtered by that subnet's network ACL twice.
//!
//! The rows differ along what the rules generalise over — the rule that admits the packet at
//! the destination (a port range, a wider range, every port of a protocol, every protocol) and
//! the port the scope asks about — with one interface per row whose group admits nothing, which
//! no row may report.

use std::time::Duration;

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};
use super::wire::{child, child_text, document, param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// How long a clock-owed transition takes to fall due: the service's own span, plus a margin so
/// a slow machine cannot read the analysis before it is due.
async fn past_the_transition() {
    tokio::time::sleep(ec2::state::TRANSITION_DELAY + Duration::from_millis(400)).await;
}

/// One call that has to succeed, and the body it answered.
async fn ok(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// A VPC with one subnet, as (VPC id, subnet id).
async fn network(case: &str, router: &MultiServiceRouter) -> (String, String) {
    let body = ok(case, router, "CreateVpc", &[param("CidrBlock", "10.70.0.0/16")]).await;
    let vpc_id = element(&body, "vpcId").unwrap_or_else(|| panic!("case {case:?}: no vpcId"));
    let body = ok(
        case,
        router,
        "CreateSubnet",
        &[param("VpcId", &vpc_id), param("CidrBlock", "10.70.1.0/24")],
    )
    .await;
    let subnet_id =
        element(&body, "subnetId").unwrap_or_else(|| panic!("case {case:?}: no subnetId"));
    (vpc_id, subnet_id)
}

/// One security group of `vpc_id`, as its id.
async fn security_group(
    case: &str,
    router: &MultiServiceRouter,
    vpc_id: &str,
    name: &str,
) -> String {
    let body = ok(
        case,
        router,
        "CreateSecurityGroup",
        &[
            param("VpcId", vpc_id),
            param("GroupName", name),
            param("GroupDescription", "an access scope analysis group"),
        ],
    )
    .await;
    element(&body, "groupId").unwrap_or_else(|| panic!("case {case:?}: no groupId"))
}

/// Authorize one ingress rule on `group_id`: the protocol, the port range it admits (`None` for
/// a rule that names none) and the range it admits from.
async fn admit(
    case: &str,
    router: &MultiServiceRouter,
    group_id: &str,
    protocol: &str,
    ports: Option<(i32, i32)>,
    cidr: &str,
) {
    let mut params = vec![
        param("GroupId", group_id),
        param("IpPermissions.1.IpProtocol", protocol),
        param("IpPermissions.1.IpRanges.1.CidrIp", cidr),
    ];
    if let Some((from, to)) = ports {
        params.push(param("IpPermissions.1.FromPort", &from.to_string()));
        params.push(param("IpPermissions.1.ToPort", &to.to_string()));
    }
    ok(case, router, "AuthorizeSecurityGroupIngress", &params).await;
}

/// One network interface of `subnet_id` in the group `group_id`, as its id.
async fn interface(
    case: &str,
    router: &MultiServiceRouter,
    subnet_id: &str,
    group_id: &str,
) -> String {
    let body = ok(
        case,
        router,
        "CreateNetworkInterface",
        &[
            param("SubnetId", subnet_id),
            param("SecurityGroupId.1", group_id),
        ],
    )
    .await;
    element(&body, "networkInterfaceId")
        .unwrap_or_else(|| panic!("case {case:?}: no networkInterfaceId in {body}"))
}

/// A Network Access Scope matching every path between the account's network interfaces, asking
/// about the TCP destination ports `asked` names, as its id.
///
/// `asked` is one entry of the port list as the request spells it: "a port number, or a port
/// range written as two port numbers in order", which is what the analysis reads the port it
/// walks off.
async fn scope_on_ports(case: &str, router: &MultiServiceRouter, asked: &str) -> String {
    let body = ok(
        case,
        router,
        "CreateNetworkInsightsAccessScope",
        &[
            param("ClientToken", &format!("scope-token-{asked}")),
            param(
                "MatchPath.1.Source.ResourceStatement.ResourceType.1",
                ec2::state::SCOPE_RESOURCE_TYPE_NETWORK_INTERFACE,
            ),
            param(
                "MatchPath.1.Destination.ResourceStatement.ResourceType.1",
                ec2::state::SCOPE_RESOURCE_TYPE_NETWORK_INTERFACE,
            ),
            param(
                "MatchPath.1.Destination.PacketHeaderStatement.Protocol.1",
                "tcp",
            ),
            param(
                "MatchPath.1.Destination.PacketHeaderStatement.DestinationPort.1",
                asked,
            ),
        ],
    )
    .await;
    element(&body, "networkInsightsAccessScopeId")
        .unwrap_or_else(|| panic!("case {case:?}: no networkInsightsAccessScopeId in {body}"))
}

/// The analysis started on `scope_id`, as its id.
async fn start(case: &str, router: &MultiServiceRouter, scope_id: &str) -> String {
    let body = ok(
        case,
        router,
        "StartNetworkInsightsAccessScopeAnalysis",
        &[
            param("NetworkInsightsAccessScopeId", scope_id),
            param("ClientToken", "analysis-token"),
        ],
    )
    .await;
    element(&body, "networkInsightsAccessScopeAnalysisId")
        .unwrap_or_else(|| panic!("case {case:?}: no analysis id in {body}"))
}

/// One finding of an analysis, as the test reads it: the components of the path it matched, in
/// the order they were reported, each as (sequence number, the component's own id, the
/// direction of the security group rule it carries, where it carries one), and the port ranges
/// the INGRESS rules on those components admit — the rules that let the packet in where it
/// arrived.
#[derive(Debug, Clone, PartialEq, Eq)]
struct ReportedFinding {
    components: Vec<(Option<String>, Option<String>, Option<String>)>,
    admitted_ports: Vec<(Option<String>, Option<String>)>,
}

impl ReportedFinding {
    /// The ids of the components, in sequence order.
    fn component_ids(&self) -> Vec<String> {
        self.components
            .iter()
            .filter_map(|(_, id, _)| id.clone())
            .collect()
    }

    /// Each component as the HOP it is: its id beside the direction of the rule read there, so
    /// one group read in both directions is two hops while a component crossed once is one.
    fn hops(&self) -> Vec<(Option<String>, Option<String>)> {
        self.components
            .iter()
            .map(|(_, id, direction)| (id.clone(), direction.clone()))
            .collect()
    }
}

/// The `WarningMessage` the analysis `analysis_id` carries, or `None` when it reports a complete
/// report.
async fn warning_message(
    case: &str,
    router: &MultiServiceRouter,
    analysis_id: &str,
) -> Option<String> {
    let body = ok(
        case,
        router,
        "DescribeNetworkInsightsAccessScopeAnalyses",
        &[param("NetworkInsightsAccessScopeAnalysisId.1", analysis_id)],
    )
    .await;
    element(&body, "warningMessage")
}

/// Every finding `GetNetworkInsightsAccessScopeAnalysisFindings` reports for `analysis_id`,
/// with the body it was read out of.
async fn findings(
    case: &str,
    router: &MultiServiceRouter,
    analysis_id: &str,
) -> (String, Vec<ReportedFinding>) {
    let body = ok(
        case,
        router,
        "GetNetworkInsightsAccessScopeAnalysisFindings",
        &[param("NetworkInsightsAccessScopeAnalysisId", analysis_id)],
    )
    .await;
    let parsed = document(case, &body);
    let mut found = Vec::new();
    for finding in parsed
        .descendants()
        .filter(|node| node.is_element() && child(*node, "findingId").is_some())
    {
        let mut components = Vec::new();
        let mut admitted_ports = Vec::new();
        for item in finding
            .descendants()
            .filter(|node| node.is_element() && child(*node, "sequenceNumber").is_some())
        {
            let rule = child(item, "securityGroupRule");
            let direction = rule.and_then(|rule| child_text(rule, "direction"));
            components.push((
                child_text(item, "sequenceNumber"),
                child(item, "component").and_then(|component| child_text(component, "id")),
                direction.clone(),
            ));
            // The ports the rule that ADMITTED the packet names: the ingress rule read where
            // the packet arrived, not the egress rule read where it left.
            if direction.as_deref() == Some("ingress") {
                if let Some(range) = rule.and_then(|rule| child(rule, "portRange")) {
                    admitted_ports.push((child_text(range, "from"), child_text(range, "to")));
                }
            }
        }
        found.push(ReportedFinding {
            components,
            admitted_ports,
        });
    }
    (body, found)
}

/// One row: what makes it different, the protocol the destination's group admits, the port
/// range that rule names (`None` for a rule that names none), the port list the scope asks
/// about as the request spells it, and the one port the analysis then walks.
type AdmissionRow = (
    &'static str,
    &'static str,
    Option<(i32, i32)>,
    &'static str,
    i32,
);

/// RULE 1, 2 and 3: the analysis reports the admitted path and nothing else, and its finding
/// names the security group whose rule admitted the packet, in sequence order, with the subnet's
/// network ACL crossed once.
///
/// The rows are the ingress rule that admits the packet at the destination, against the ports the
/// scope asks about in each form that member takes — a bare port number and a port RANGE, whose
/// first port is the one the walk evaluates — and against a rule naming the exact port, a range
/// around it, every port of the protocol, and every protocol. Each row holds a second interface
/// whose group admits nothing, which no row reports.
#[tokio::test]
async fn an_analysis_reports_only_the_paths_the_security_groups_admit() {
    // (case, the admitted protocol, the admitted port range, the ports the scope asks about, the
    // port the walk evaluates)
    let cases: [AdmissionRow; 6] = [
        (
            "the one port the scope asks about",
            "tcp",
            Some((443, 443)),
            "443",
            443,
        ),
        (
            "a range around that port",
            "tcp",
            Some((440, 450)),
            "443",
            443,
        ),
        (
            "every port of the protocol",
            "tcp",
            Some((0, 65535)),
            "8080",
            8080,
        ),
        ("every protocol", "-1", None, "22", 22),
        (
            "a scope naming the port as a one-port range",
            "tcp",
            Some((443, 443)),
            "443-443",
            443,
        ),
        (
            "a scope naming a range of several ports, whose first port is walked",
            "tcp",
            Some((443, 443)),
            "443-450",
            443,
        ),
    ];

    for (case, protocol, ports, asked_ports, asked_port) in cases {
        let (router, _engine) = super::ec2_query::emulator();
        let (vpc_id, subnet_id) = network(case, &router).await;
        let open_group = security_group(case, &router, &vpc_id, "admits-the-packet").await;
        admit(
            case,
            &router,
            &open_group,
            protocol,
            ports,
            "10.70.0.0/16",
        )
        .await;
        // A group with no ingress rule at all admits nothing: no packet reaches an interface
        // in it, so no path to it is a finding.
        let closed_group = security_group(case, &router, &vpc_id, "admits-nothing").await;
        let _source = interface(case, &router, &subnet_id, &open_group).await;
        let admitted = interface(case, &router, &subnet_id, &open_group).await;
        let denied = interface(case, &router, &subnet_id, &closed_group).await;

        let scope_id = scope_on_ports(case, &router, asked_ports).await;
        let analysis_id = start(case, &router, &scope_id).await;
        past_the_transition().await;

        let (body, reported) = findings(case, &router, &analysis_id).await;

        // RULE 1: a scope asking about MORE packets than one walk evaluates — a range of
        // several ports — gets the report it evaluated, said to be partial; one asking about a
        // single port gets a complete report.
        let names_several_ports = asked_ports
            .split_once('-')
            .is_some_and(|(first, last)| first != last);
        let warning = warning_message(case, &router, &analysis_id).await;
        assert_eq!(
            warning.is_some(),
            names_several_ports,
            "case {case:?}: expected a partial report: {names_several_ports}, got \
             {warning:?}"
        );

        // RULE 1: no reported path ENDS at the interface whose group admits nothing — a path
        // leaving it is another matter, since what a group admits is what reaches the interface
        // it is attached to, and a new group "allows all outbound traffic", so the group a
        // packet LEAVES through may well be that one.
        for finding in &reported {
            let ids = finding.component_ids();
            assert!(
                ids.last() != Some(&denied),
                "case {case:?}: the path to {denied}, whose group admits nothing, was reported: \
                 {ids:?} of {body}"
            );
            assert!(
                !finding
                    .hops()
                    .iter()
                    .any(|(id, direction)| id.as_ref() == Some(&closed_group)
                        && direction.as_deref() == Some("ingress")),
                "case {case:?}: {closed_group} admits nothing, so no path is let IN by a rule \
                 of it: {ids:?} of {body}"
            );
        }
        // RULE 1: the admitted interface IS reported, both from the source and from the other
        // interface of its own group.
        let to_admitted: Vec<&ReportedFinding> = reported
            .iter()
            .filter(|finding| finding.component_ids().last() == Some(&admitted))
            .collect();
        assert!(
            !to_admitted.is_empty(),
            "case {case:?}: the path to {admitted}, which {open_group} admits on port \
             {asked_port}, was not reported: {reported:?} of {body}"
        );

        // RULE 2: the components of such a path are the hops the packet crosses, in sequence
        // order, and the group whose rule admitted it is one of them.
        for finding in &to_admitted {
            let ids = finding.component_ids();
            assert!(
                ids.contains(&open_group),
                "case {case:?}: the path does not pass the security group that admits it: \
                 {ids:?} of {body}"
            );
            assert!(
                ids.first().is_some_and(|first| first.starts_with("eni-")),
                "case {case:?}: the path starts at the interface it leaves: {ids:?}"
            );
            let sequence: Vec<Option<String>> = finding
                .components
                .iter()
                .map(|(number, _, _)| number.clone())
                .collect();
            let ordered: Vec<Option<String>> = (1..=finding.components.len())
                .map(|position| Some(position.to_string()))
                .collect();
            assert_eq!(
                sequence, ordered,
                "case {case:?}: the components are numbered in sequence order, got {sequence:?}"
            );
            // RULE 3: the subnet's network ACL filters a packet crossing it ONCE, so a path
            // between two interfaces of one subnet reports no hop twice — a group read in both
            // directions being two hops, which is two rules rather than one component twice.
            let mut seen = finding.hops();
            seen.sort();
            let before = seen.len();
            seen.dedup();
            assert_eq!(
                seen.len(),
                before,
                "case {case:?}: a hop the packet crosses once is reported once, got {ids:?}"
            );
            // RULE 2: the rule that admitted the packet is reported with the ports it admits,
            // so a client reads off WHICH port is open.
            let expected_ports: Vec<(Option<String>, Option<String>)> = ports
                .iter()
                .map(|(from, to)| (Some(from.to_string()), Some(to.to_string())))
                .collect();
            assert_eq!(
                finding.admitted_ports, expected_ports,
                "case {case:?}: expected the admitting rule's ports {expected_ports:?}, got \
                 {:?} of {body}",
                finding.admitted_ports
            );
        }
        assert!(
            !elements(&body, "findingId").is_empty(),
            "case {case:?}: the analysis found the admitted path, got {body}"
        );
    }
}
