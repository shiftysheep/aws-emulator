// SPDX-License-Identifier: CC0-1.0

//! What a program inside one instance's guest MEASURES about the path to another machine of the
//! account, driven through the one seam a program of a guest runs through
//! (`run_in_instance_guest`, which is what the agent inside a guest delivers a script to) over a
//! network built through this service's own API (`ec2Query`, through the crate's shared
//! [`super::ec2_query`] harness).
//!
//! RULE: the largest payload a packet may carry to an address is the smallest MTU of the links
//! the route to THAT ADDRESS crosses — jumbo frames "within a single VPC" and 1500 bytes where
//! "traffic outside of a single VPC" leaves it by a gateway (Amazon EC2 User Guide, "Network
//! maximum transmission unit (MTU) for your EC2 instance") — so a payload larger than that path
//! is dropped where fragmentation is prohibited and carried where it is not, and an echo is
//! answered at all only where the routes carry it and a rule of the far interface admits the
//! protocol it is sent with.
//!
//! The rows differ along what the rule generalises over: WHICH address of the same machine is
//! named (its private one inside the VPC, its public one through the internet gateway), HOW
//! large the payload is (one that fills the jumbo path, one that fills the 1500-byte path, one
//! larger than the sending interface's own link), WHETHER fragmentation is prohibited, WHICH
//! program asks (the one that sends a sized packet, the one that discovers the MTU), and
//! WHETHER a rule of the far interface admits the protocol. No row is the specification.
//!
//! Nothing waits a fixed time for a state the clock owes: the guests' first boot is looked for
//! AGAIN until the API reports it, under a deadline far past the service's own transition span.

use std::time::{Duration, Instant};

use ec2::state::{ComAmazonawsEc2Amazonec2State as Ec2State, ImageSpec, TRANSITION_DELAY};
use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::{call, element, elements};
use super::wire::{param, Param};

/// The Region every call here is signed for.
const REGION: &str = "us-west-2";

/// The network every row is measured over: one VPC with a subnet in each of two availability
/// zones, which is what makes the jumbo row a measurement ACROSS zones.
const VPC_CIDR: &str = "10.72.0.0/16";
const CLIENT_SUBNET_CIDR: &str = "10.72.1.0/24";
const SERVER_SUBNET_CIDR: &str = "10.72.2.0/24";
const CLIENT_ZONE: &str = "us-west-2a";
const SERVER_ZONE: &str = "us-west-2b";

/// The port the far end's group admits for the row whose rules name a port of another protocol
/// — so that row's outcome is decided by the protocol the rule names and nothing else.
const ADMITTED_TCP_PORT: u16 = 8_080;

/// How long a row waits for a state the clock owes, and how often it looks again. Generous on
/// purpose: the deadline is only here so a failure is a failure rather than a hang.
fn deadline() -> Duration {
    TRANSITION_DELAY * 60
}

/// One successful call of `action`, as its body.
async fn ok_body(case: &str, router: &MultiServiceRouter, action: &str, params: &[Param]) -> String {
    let (status, body) = call(router, REGION, action, params).await;
    assert_eq!(
        status, 200,
        "case {case:?}: expected HTTP 200 from {action}, got {status} with body {body}"
    );
    body
}

/// One emulator over its own engine, with one AMI of the calling account seeded the way a
/// register operation would store it.
fn emulator() -> (
    MultiServiceRouter,
    std::sync::Arc<engine::InMemoryEngine>,
    String,
) {
    let (router, engine) = super::ec2_query::emulator();
    let image_id = {
        let store = engine.state::<Ec2State>();
        let mut guard = store.lock();
        guard.insert_image(ImageSpec {
            name: "al2023-ami-2023.6.20241111.0-kernel-6.1-x86_64".to_string(),
            ..ImageSpec::default()
        })
    };
    (router, engine, image_id)
}

/// The estate one row is measured over.
struct Estate {
    router: MultiServiceRouter,
    engine: std::sync::Arc<engine::InMemoryEngine>,
    /// The machine the probe runs on.
    client: String,
    /// The machine it probes.
    server: String,
    /// The group on the far end's own interface, which decides what reaches it.
    group: String,
    /// The addresses the machine it probes answers at: the private one of its own VPC, and the
    /// public one it is reached at through the internet gateway.
    server_private: String,
    server_public: String,
}

/// Build that estate: the VPC, a subnet per zone, an internet gateway with a default route, the
/// far end's own security group admitting what `admits_echo` asks for, and one instance in each
/// subnet.
async fn estate(case: &str, admits_echo: bool) -> Estate {
    let (router, engine, image_id) = emulator();
    let vpc = ok_body(case, &router, "CreateVpc", &[param("CidrBlock", VPC_CIDR)]).await;
    let vpc_id =
        element(&vpc, "vpcId").unwrap_or_else(|| panic!("case {case:?}: no VPC: {vpc}"));
    let client_subnet = create_subnet(case, &router, &vpc_id, CLIENT_SUBNET_CIDR, CLIENT_ZONE).await;
    let server_subnet = create_subnet(case, &router, &vpc_id, SERVER_SUBNET_CIDR, SERVER_ZONE).await;
    // The far end is reached at a PUBLIC address as well, which is what makes the row that names
    // it a measurement through the internet gateway: "network interfaces created in this subnet
    // receive a public IPv4 address" (`Subnet$MapPublicIpOnLaunch`).
    ok_body(
        case,
        &router,
        "ModifySubnetAttribute",
        &[
            param("SubnetId", &server_subnet),
            param("MapPublicIpOnLaunch.Value", "true"),
        ],
    )
    .await;
    // ... and the gateway that carries the packets addressed to it, with the default route
    // through it in the VPC's own table.
    let gateway = ok_body(case, &router, "CreateInternetGateway", &[]).await;
    let gateway_id = element(&gateway, "internetGatewayId")
        .unwrap_or_else(|| panic!("case {case:?}: no internet gateway: {gateway}"));
    ok_body(
        case,
        &router,
        "AttachInternetGateway",
        &[
            param("InternetGatewayId", &gateway_id),
            param("VpcId", &vpc_id),
        ],
    )
    .await;
    let route_table = main_route_table(case, &router, &vpc_id).await;
    ok_body(
        case,
        &router,
        "CreateRoute",
        &[
            param("RouteTableId", &route_table),
            param("DestinationCidrBlock", "0.0.0.0/0"),
            param("GatewayId", &gateway_id),
        ],
    )
    .await;
    // The far end's own group: either one that admits the protocol an echo carries, or one that
    // names a port of another protocol and nothing else.
    let group = ok_body(
        case,
        &router,
        "CreateSecurityGroup",
        &[
            param("GroupName", "the-far-end"),
            param("GroupDescription", "what the far end admits"),
            param("VpcId", &vpc_id),
        ],
    )
    .await;
    let group_id =
        element(&group, "groupId").unwrap_or_else(|| panic!("case {case:?}: no group: {group}"));
    let rule: Vec<Param> = if admits_echo {
        // "For the ICMP ... protocols, you must also specify the ICMP/ICMPv6 type and code", and
        // `-1` on both names every type and code of it.
        vec![
            param("GroupId", &group_id),
            param("IpPermissions.1.IpProtocol", "icmp"),
            param("IpPermissions.1.FromPort", "-1"),
            param("IpPermissions.1.ToPort", "-1"),
            param("IpPermissions.1.IpRanges.1.CidrIp", VPC_CIDR),
        ]
    } else {
        vec![
            param("GroupId", &group_id),
            param("IpPermissions.1.IpProtocol", "tcp"),
            param("IpPermissions.1.FromPort", &ADMITTED_TCP_PORT.to_string()),
            param("IpPermissions.1.ToPort", &ADMITTED_TCP_PORT.to_string()),
            param("IpPermissions.1.IpRanges.1.CidrIp", VPC_CIDR),
        ]
    };
    ok_body(case, &router, "AuthorizeSecurityGroupIngress", &rule).await;
    let (client, _, _) = launch(case, &router, &image_id, &client_subnet, None).await;
    let (server, server_private, server_public) =
        launch(case, &router, &image_id, &server_subnet, Some(&group_id)).await;
    for instance in [&client, &server] {
        await_boot(case, &router, &engine, instance).await;
    }
    Estate {
        router,
        engine,
        client,
        server,
        group: group_id,
        server_private,
        server_public: server_public
            .unwrap_or_else(|| panic!("case {case:?}: the far end must have a public address")),
    }
}

/// The subnet `CreateSubnet` makes in `vpc_id`, in `zone`.
async fn create_subnet(
    case: &str,
    router: &MultiServiceRouter,
    vpc_id: &str,
    cidr_block: &str,
    zone: &str,
) -> String {
    let body = ok_body(
        case,
        router,
        "CreateSubnet",
        &[
            param("VpcId", vpc_id),
            param("CidrBlock", cidr_block),
            param("AvailabilityZone", zone),
        ],
    )
    .await;
    element(&body, "subnetId")
        .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet answered no subnetId: {body}"))
}

/// The route table the subnets of `vpc_id` route through: the MAIN table a fresh VPC comes with.
async fn main_route_table(case: &str, router: &MultiServiceRouter, vpc_id: &str) -> String {
    let body = ok_body(
        case,
        router,
        "DescribeRouteTables",
        &[
            param("Filter.1.Name", "vpc-id"),
            param("Filter.1.Value.1", vpc_id),
        ],
    )
    .await;
    elements(&body, "routeTableId")
        .first()
        .cloned()
        .unwrap_or_else(|| panic!("case {case:?}: the VPC {vpc_id} has no route table: {body}"))
}

/// One instance launched in `subnet_id`, answered as its id, its private address and the public
/// one it was given.
async fn launch(
    case: &str,
    router: &MultiServiceRouter,
    image_id: &str,
    subnet_id: &str,
    group_id: Option<&str>,
) -> (String, String, Option<String>) {
    let mut params = vec![
        param("ImageId", image_id),
        param("InstanceType", "t3.micro"),
        param("MinCount", "1"),
        param("MaxCount", "1"),
        param("SubnetId", subnet_id),
    ];
    if let Some(group_id) = group_id {
        params.push(param("SecurityGroupId.1", group_id));
    }
    let body = ok_body(case, router, "RunInstances", &params).await;
    let instance_id = element(&body, "instanceId")
        .unwrap_or_else(|| panic!("case {case:?}: RunInstances answered no instance: {body}"));
    let private_ip = element(&body, "privateIpAddress").unwrap_or_else(|| {
        panic!("case {case:?}: the launch must report the instance's own address: {body}")
    });
    (instance_id, private_ip, element(&body, "ipAddress"))
}

/// Look at the instance through the API until its guest has BOOTED, so a probe is made against a
/// machine that is really up.
async fn await_boot(
    case: &str,
    router: &MultiServiceRouter,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    instance_id: &str,
) {
    let give_up = Instant::now() + deadline();
    loop {
        ok_body(
            case,
            router,
            "DescribeInstances",
            &[param("InstanceId.1", instance_id)],
        )
        .await;
        let booted = {
            let store = engine.state::<Ec2State>();
            let guard = store.lock();
            guard
                .instances
                .get(instance_id)
                .is_some_and(|instance| !instance.boots.is_empty())
        };
        if booted {
            return;
        }
        assert!(
            Instant::now() < give_up,
            "case {case:?}: the guest of {instance_id} never came up"
        );
        tokio::time::sleep(TRANSITION_DELAY / 10).await;
    }
}

/// What one script came to in the guest of `instance_id`: the status its last command exited
/// with, and the lines it wrote.
fn run_in_guest(
    case: &str,
    engine: &std::sync::Arc<engine::InMemoryEngine>,
    instance_id: &str,
    script: &[String],
) -> (i32, Vec<String>) {
    let store = engine.state::<Ec2State>();
    let mut guard = store.lock();
    let run = guard
        .run_in_instance_guest(instance_id, script)
        .unwrap_or_else(|| panic!("case {case:?}: the running guest must perform the script"));
    (run.status, run.output)
}

/// WHICH address of the far end a row names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Address {
    /// Its private address, which the VPC's own local route carries.
    InsideTheVpc,
    /// Its public address, which the default route carries through the internet gateway.
    ThroughTheGateway,
    /// An address NO machine of the account answers at, which that same default route carries
    /// out of the VPC.
    Outside,
}

/// The address outside the account's own network a row probes: one of the public space, which
/// the subnet's default route carries through the internet gateway and nothing of this emulator
/// answers at.
const OUTSIDE_ADDRESS: &str = "3.0.0.3";

/// One row: the program line the probe is written as, and what it must then report.
struct Row {
    case: &'static str,
    /// The address it is sent to.
    address: Address,
    /// Whether a rule of the far interface admits the protocol it is sent with.
    admits_echo: bool,
    /// The line the probe is written as, with `{address}` standing for the address above.
    program: &'static str,
    /// The status the probe must exit with.
    status: i32,
    /// What its output must carry, each in full.
    reports: &'static [&'static str],
}

/// What `ping` exits with when something answered it, and when nothing did (`ping(8)`).
const ANSWERED: i32 = 0;
const UNANSWERED: i32 = 1;

/// The rows the rule is asserted over.
const ROWS: &[Row] = &[
    Row {
        case: "a jumbo payload inside one VPC, across two availability zones",
        address: Address::InsideTheVpc,
        admits_echo: true,
        program: "ping -M do -s 8972 -c 3 {address}",
        status: ANSWERED,
        reports: &["8972(9000) bytes of data", "0% packet loss", "8980 bytes from"],
    },
    Row {
        case: "the same payload through the internet gateway, where the path collapses to 1500",
        address: Address::ThroughTheGateway,
        admits_echo: true,
        program: "ping -M do -s 8972 -c 3 {address}",
        status: UNANSWERED,
        reports: &[
            "Frag needed and DF set (mtu = 1500)",
            "100% packet loss",
            "+3 errors",
        ],
    },
    Row {
        case: "a payload the link past that gateway carries",
        address: Address::ThroughTheGateway,
        admits_echo: true,
        program: "ping -M do -s 1472 -c 2 {address}",
        status: ANSWERED,
        reports: &["1472(1500) bytes of data", "0% packet loss"],
    },
    Row {
        case: "a payload larger than the sending interface's own link",
        address: Address::InsideTheVpc,
        admits_echo: true,
        program: "ping -M do -s 9000 -c 1 {address}",
        status: UNANSWERED,
        reports: &["100% packet loss", "+1 errors"],
    },
    Row {
        case: "a payload larger than the path that may be fragmented on the way",
        address: Address::ThroughTheGateway,
        admits_echo: true,
        program: "ping -M want -s 8972 -c 1 {address}",
        status: ANSWERED,
        reports: &["0% packet loss"],
    },
    Row {
        case: "a payload the jumbo path carries, with no fragmentation stated at all",
        address: Address::InsideTheVpc,
        admits_echo: true,
        program: "ping -s 8972 -c 1 {address}",
        status: ANSWERED,
        reports: &["0% packet loss"],
    },
    Row {
        case: "an echo no rule of the far interface admits",
        address: Address::InsideTheVpc,
        admits_echo: false,
        program: "ping -c 2 {address}",
        status: UNANSWERED,
        reports: &["2 packets transmitted, 0 received", "100% packet loss"],
    },
    Row {
        case: "the path to an address outside the account's own network, through that gateway",
        address: Address::Outside,
        admits_echo: true,
        program: "ping -M do -s 8972 -c 1 {address}",
        status: UNANSWERED,
        reports: &["Frag needed and DF set (mtu = 1500)", "100% packet loss"],
    },
    Row {
        case: "an address outside the account's own network, which answers nothing",
        address: Address::Outside,
        admits_echo: true,
        program: "ping -c 2 {address}",
        status: UNANSWERED,
        reports: &["2 packets transmitted, 0 received", "100% packet loss"],
    },
    Row {
        case: "the MTU the path inside one VPC is discovered to have",
        address: Address::InsideTheVpc,
        admits_echo: true,
        program: "tracepath -n {address}",
        status: ANSWERED,
        reports: &["pmtu 9001", "Resume: pmtu 9001 hops 1 back 1", "reached"],
    },
    Row {
        case: "the MTU the path through the internet gateway is discovered to have",
        address: Address::ThroughTheGateway,
        admits_echo: true,
        program: "tracepath -n {address}",
        status: ANSWERED,
        reports: &["pmtu 1500", "Resume: pmtu 1500 hops 1 back 1"],
    },
    Row {
        case: "the path to an address no machine of the account answers at",
        address: Address::InsideTheVpc,
        admits_echo: true,
        program: "tracepath -n -m 3 10.72.9.99",
        status: UNANSWERED,
        reports: &["no reply", "Resume: pmtu 9001"],
    },
];

/// The rule, over every row.
#[tokio::test]
async fn a_guest_measures_the_path_to_another_machine_of_the_account() {
    for row in ROWS {
        let case = row.case;
        let estate = estate(case, row.admits_echo).await;
        let address = match row.address {
            Address::InsideTheVpc => estate.server_private.clone(),
            Address::ThroughTheGateway => estate.server_public.clone(),
            Address::Outside => OUTSIDE_ADDRESS.to_string(),
        };
        let script = vec![row.program.replace("{address}", &address)];
        let (status, output) = run_in_guest(case, &estate.engine, &estate.client, &script);
        let written = output.join("\n");
        assert_eq!(
            status, row.status,
            "case {case:?}: expected the probe to exit {expected}, got {status} with {written:?}",
            expected = row.status
        );
        for reported in row.reports {
            assert!(
                written.contains(reported),
                "case {case:?}: expected the probe to report {reported:?}, got {written:?}"
            );
        }
    }
}

/// RULE: every reply a measurement gets is reported with the round trip it took — a time greater
/// than zero, in the milliseconds `ping` states to three decimal places — so a client reading the
/// statistics of a round can tell replies that were timed from packets nothing answered. A round
/// that got no reply reports no round trip at all.
///
/// The rows differ along what the rule generalises over: how many packets the round sends,
/// whether the per-reply lines are written at all (`-q`, "nothing is displayed except the summary
/// lines at startup time and when finished"), how large the payload is, and whether anything
/// answers on the path.
#[tokio::test]
async fn every_reply_a_measurement_gets_carries_the_round_trip_it_took() {
    // (case, the line the round is written as, whether anything answers it, how many per-reply
    // lines it must write — one per packet for a round that writes them, none for a quiet one)
    let rounds: [(&str, &str, bool, usize); 5] = [
        (
            "the quiet, many-packet form a latency probe is written as",
            "ping -c 20 -i 0.05 -W 1 -q {address}",
            true,
            0,
        ),
        (
            "a single packet with the per-reply line written out",
            "ping -c 1 {address}",
            true,
            1,
        ),
        (
            "a round of a few packets carrying the jumbo payload",
            "ping -M do -s 8972 -c 3 {address}",
            true,
            3,
        ),
        (
            "a quiet round of two packets",
            "ping -c 2 -q {address}",
            true,
            0,
        ),
        (
            "a round nothing on the path answers",
            "ping -c 3 -q {address}",
            false,
            0,
        ),
    ];

    // One estate per ADMISSION, built on first use: the rounds the far end answers share the
    // network they are measured over, and only the row nothing answers needs its own.
    let mut admitting: Option<Estate> = None;
    let mut refusing: Option<Estate> = None;

    for (case, program, answered, replies) in rounds {
        if answered && admitting.is_none() {
            admitting = Some(estate(case, true).await);
        }
        if !answered && refusing.is_none() {
            refusing = Some(estate(case, false).await);
        }
        let estate = if answered {
            admitting.as_ref().expect("the admitting estate is built")
        } else {
            refusing.as_ref().expect("the refusing estate is built")
        };
        let script = vec![program.replace("{address}", &estate.server_private)];
        let (_, output) = run_in_guest(case, &estate.engine, &estate.client, &script);
        let written = output.join("\n");
        let statistics = output
            .iter()
            .find(|line| line.starts_with("rtt min/avg/max/mdev = "));
        let Some(statistics) = statistics else {
            assert!(
                !answered,
                "case {case:?}: expected the round to report its round trips, got {written:?}"
            );
            continue;
        };
        assert!(
            answered,
            "case {case:?}: expected no round trip for a round nothing answered, got \
             {statistics:?}"
        );
        // `rtt min/avg/max/mdev = <min>/<avg>/<max>/<mdev> ms`: the figures the line carries.
        let figures: Vec<f64> = statistics
            .trim_start_matches("rtt min/avg/max/mdev = ")
            .trim_end_matches(" ms")
            .split('/')
            .map(|figure| {
                figure.parse::<f64>().unwrap_or_else(|_| {
                    panic!("case {case:?}: expected a number per figure, got {statistics:?}")
                })
            })
            .collect();
        assert_eq!(
            figures.len(),
            4,
            "case {case:?}: expected the four figures of the statistics line, got {statistics:?}"
        );
        for (name, figure) in ["min", "avg", "max"].iter().zip(&figures) {
            assert!(
                *figure > 0.0,
                "case {case:?}: expected a positive {name} round trip, got {figure} in \
                 {statistics:?}"
            );
        }
        assert!(
            figures[0] <= figures[1] && figures[1] <= figures[2],
            "case {case:?}: expected min <= avg <= max, got {statistics:?}"
        );
        // ... and the same for the line a reply of its own is written on: one per packet for a
        // round that writes them, and none at all for a quiet one.
        let reply_lines: Vec<&String> = output
            .iter()
            .filter(|line| line.contains(&format!("bytes from {}", estate.server_private)))
            .collect();
        assert_eq!(
            reply_lines.len(),
            replies,
            "case {case:?}: expected {replies} per-reply line(s), got {reply_lines:?}"
        );
        for line in reply_lines {
            let timed = line
                .split_once("time=")
                .and_then(|(_, rest)| rest.trim_end_matches(" ms").trim().parse::<f64>().ok())
                .unwrap_or_else(|| {
                    panic!("case {case:?}: expected a reply to carry its time, got {line:?}")
                });
            assert!(
                timed > 0.0,
                "case {case:?}: expected a positive round trip on the reply line, got {line:?}"
            );
        }
    }
}

/// RULE: the routes a guest's own kernel holds are the ones its network configured it with — the
/// DEFAULT route through the VPC router of its own subnet, and the on-link route of that
/// subnet's range — so a program that asks WHICH route carries a packet to an address is told the
/// device it leaves on and the address it is sent from, and can read that device's own MTU off
/// the machine.
///
/// The rows differ along what the rule generalises over: which address is asked about (one of
/// another subnet, one of the machine's own, a loopback address), and whether the whole table or
/// the default route alone is reported.
#[tokio::test]
async fn a_guest_reads_the_route_a_packet_to_an_address_takes() {
    let case = "the routes of a guest's own kernel";
    let estate = estate(case, true).await;
    let client_address = {
        let store = estate.engine.state::<Ec2State>();
        let guard = store.lock();
        guard
            .instances
            .get(&estate.client)
            .map(|instance| instance.private_ip.clone())
            .expect("the estate holds the machine the probe runs on")
    };
    // The VPC router of the client's own subnet: "the second IP address of the subnet's CIDR
    // block is reserved by AWS for the VPC router" (Amazon VPC User Guide, "Subnet CIDR blocks").
    let router = "10.72.1.1";
    for (row, line, reports) in [
        (
            "the whole table",
            "ip route".to_string(),
            vec![
                format!("default via {router}"),
                format!("{CLIENT_SUBNET_CIDR} dev"),
                "proto kernel scope link".to_string(),
            ],
        ),
        (
            "the default route alone",
            "ip -o -4 route show default".to_string(),
            vec![format!("default via {router} dev")],
        ),
        (
            "the route to an address of another subnet of the VPC",
            format!("ip route get {address}", address = estate.server_private),
            vec![
                format!("{address} via {router} dev", address = estate.server_private),
                format!("src {client_address}"),
            ],
        ),
        (
            "the route to an address of the machine's own subnet",
            format!("ip route get {CLIENT_SUBNET_NEIGHBOUR}"),
            vec![format!("{CLIENT_SUBNET_NEIGHBOUR} dev")],
        ),
        (
            "the route to the machine's own address",
            format!("ip route get {client_address}"),
            vec![format!("local {client_address} dev lo")],
        ),
    ] {
        let (status, output) = run_in_guest(
            case,
            &estate.engine,
            &estate.client,
            std::slice::from_ref(&line),
        );
        let written = output.join("\n");
        assert_eq!(
            status, 0,
            "case {row:?}: expected {line:?} to be performed, got {written:?}"
        );
        for reported in reports {
            assert!(
                written.contains(&reported),
                "case {row:?}: expected {line:?} to report {reported:?}, got {written:?}"
            );
        }
    }
    // ... and the whole idiom a probe is written as: the device the route to the far end names,
    // and that device's own MTU off the machine's own kernel.
    let (status, measured) = run_in_guest(
        case,
        &estate.engine,
        &estate.client,
        &[
            format!(
                "DEV=$(ip route get {address} | awk '{{print $5}}')",
                address = estate.server_private
            ),
            "cat /sys/class/net/$DEV/mtu".to_string(),
        ],
    );
    assert_eq!(
        status, 0,
        "case {case:?}: expected the probe's own idiom to be performed, got {measured:?}"
    );
    assert_eq!(
        measured.last().map(String::as_str),
        Some("9001"),
        "case {case:?}: expected the sending interface's own MTU, got {measured:?}"
    );
    // ... and what PATH MTU DISCOVERY leaves in the route cache: the MTU the hop that could not
    // forward an oversized packet answered with, held for exactly the destination it was
    // discovered for.
    let (_, cached) = run_in_guest(
        case,
        &estate.engine,
        &estate.client,
        &[
            format!(
                "ping -M do -s 8972 -c 2 {address} > /dev/null 2>&1 || true",
                address = estate.server_public
            ),
            format!("ip route get {address}", address = estate.server_public),
        ],
    );
    assert!(
        cached.join("\n").contains("mtu 1500"),
        "case {case:?}: expected the route cache to hold the discovered MTU, got {cached:?}"
    );
    let (_, uncached) = run_in_guest(
        case,
        &estate.engine,
        &estate.client,
        &[format!(
            "ip route get {address}",
            address = estate.server_private
        )],
    );
    assert!(
        !uncached.join("\n").contains("mtu"),
        "case {case:?}: expected no discovered MTU for a path nothing probed, got {uncached:?}"
    );
}

/// An address of the client's own subnet that no machine of the estate answers at, for the row
/// that asks which route an ON-LINK address takes.
const CLIENT_SUBNET_NEIGHBOUR: &str = "10.72.1.200";

/// RULE: a bounded stream listener a guest's own program starts is listening on the port it
/// named from then on — the machine's own socket report names it — and it hands a client that
/// connects exactly the bytes the command that started it was given, while what such a client
/// SENDS lands in the file that command sent the listener's stream to, on the listener's own
/// machine.
///
/// Both ends are asserted, because they are the two halves of one capability: a probe reads a
/// nonce off the machine it dialled, and a transfer leaves its bytes on the machine it dialled.
#[tokio::test]
async fn a_guests_stream_listener_serves_what_it_was_given_and_keeps_what_it_is_sent() {
    let case = "a bounded stream listener of the guest";
    let nonce = "guest-listener-nonce-6f21";
    let sent = "carried-by-the-client-9ab3";
    let sink = "/var/log/listener.log";
    let estate = estate(case, true).await;
    // The far end admits the port the listener will hold, so what the client's connection comes
    // to is decided by the listener rather than by the groups on the two interfaces.
    ok_body(
        case,
        &estate.router,
        "AuthorizeSecurityGroupIngress",
        &[
            param("GroupId", &estate.group),
            param("IpPermissions.1.IpProtocol", "tcp"),
            param("IpPermissions.1.FromPort", &ADMITTED_TCP_PORT.to_string()),
            param("IpPermissions.1.ToPort", &ADMITTED_TCP_PORT.to_string()),
            param("IpPermissions.1.IpRanges.1.CidrIp", VPC_CIDR),
        ],
    )
    .await;
    // The far end stands the listener up, serving the nonce and sending its own stream to a file
    // of its own storage.
    let (status, _) = run_in_guest(
        case,
        &estate.engine,
        &estate.server,
        &[
            "set -e".to_string(),
            format!("printf '%s\\n' {nonce} > /tmp/nonce"),
            format!("nohup nc -l {ADMITTED_TCP_PORT} < /tmp/nonce > {sink} 2>&1 &"),
            "echo STARTED".to_string(),
        ],
    );
    assert_eq!(
        status, 0,
        "case {case:?}: the script that starts the listener must run"
    );
    // The machine's own socket report names it, which is how a client reads that something is
    // listening there at all.
    let (_, sockets) = run_in_guest(
        case,
        &estate.engine,
        &estate.server,
        &["ss -ltn".to_string()],
    );
    assert!(
        sockets
            .join("\n")
            .contains(&format!(":{ADMITTED_TCP_PORT}")),
        "case {case:?}: expected the socket report to name the listening port, got {sockets:?}"
    );
    // A client of another machine reads what the listener serves ...
    let (status, read) = run_in_guest(
        case,
        &estate.engine,
        &estate.client,
        &[format!(
            "nc {address} {ADMITTED_TCP_PORT}",
            address = estate.server_private
        )],
    );
    assert_eq!(
        status, 0,
        "case {case:?}: expected the client to connect, got {read:?}"
    );
    assert!(
        read.join("\n").contains(nonce),
        "case {case:?}: expected the client to read the nonce the listener serves, got {read:?}"
    );
    // ... and what it SENDS lands on the listener's own machine, in the file that command sent
    // the listener's stream to.
    let (status, _) = run_in_guest(
        case,
        &estate.engine,
        &estate.client,
        &[format!(
            "printf '%s\\n' {sent} | nc {address} {ADMITTED_TCP_PORT}",
            address = estate.server_private
        )],
    );
    assert_eq!(status, 0, "case {case:?}: expected the transfer to connect");
    let kept = {
        let store = estate.engine.state::<Ec2State>();
        let guard = store.lock();
        guard
            .read_in_instance_guest(&estate.server, sink)
            .unwrap_or_default()
    };
    assert!(
        kept.contains(sent),
        "case {case:?}: expected the listener's own machine to hold what the client sent at \
         {sink}, got {kept:?}"
    );
}
