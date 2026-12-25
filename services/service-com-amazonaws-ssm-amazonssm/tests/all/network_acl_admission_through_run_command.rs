// SPDX-License-Identifier: CC0-1.0

//! The VPC FILTERING data plane as a client observes it THROUGH Run Command: one managed node
//! probing another while the network ACL of the server's subnet and the security group on its
//! interface are rewritten between probes — Systems Manager, Amazon EC2 and IAM on one engine
//! ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: every leg of such a scenario is a Run Command round trip that SETTLES on
//! this emulator's own clock — the send answers `Pending` and the invocation reaches a terminal
//! status a short span later, with nothing asking it to — and the verdict each leg then carries
//! is the admission decision the VPC's two filters compute for that packet: a network ACL
//! filters each direction of a subnet's edge on its own, WITHOUT tracking the connection, the
//! first entry matching in ascending rule-number order deciding it; a security group DOES track
//! it, so the reply to a request a group admitted comes back whatever that group's outbound
//! rules say. A packet an ACL denies is DROPPED — nothing comes back at all, so the in-guest
//! client ends at its own deadline rather than at a refusal — and a request whose reply was
//! dropped never reaches the server's own listener, so that listener logs no hit for it.
//!
//! The legs differ along what the rule generalises over: which direction of the server subnet's
//! edge the deny is written in (the reply's way out, the request's way in), whether a
//! contradicting allow carries a LOWER rule number than the deny, whether the entry is there at
//! all, and whether it is the security group's outbound rules rather than the ACL that was
//! narrowed. Each leg is judged on three things at once: what the in-guest client exited with,
//! the response code it wrote, and whether the server's own listener logged the request.
//!
//! What ONE packet's admission comes to over the whole matrix of entries is tabled where that
//! decision lives, in the EC2 crate (`tests/all/network_acl_packet_admission.rs`); what this
//! suite adds is that a client driving the same data plane the only way it can from outside —
//! `SendCommand` into each guest, then `GetCommandInvocation` until the invocation settles —
//! reads the same decision for every leg, with no owed instant moved on its behalf.
//!
//! Nothing here waits a fixed time: the registration and every invocation's move off `Pending`
//! are stored due instants, so each step LOOKS AGAIN until the condition holds, and no
//! assertion is made about elapsed time.

use service_com_amazonaws_ec2_amazonec2 as ec2;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::guest_instance_profile_identity::online;
use super::run_command_in_the_guest::{finished, send};

/// The network every leg is observed over: one VPC with the CLIENT's subnet and the SERVER's
/// subnet in two availability zones, a third subnet the interface endpoints stand in, and the
/// address the server answers at.
const VPC_CIDR: &str = "10.73.0.0/16";
const CLIENT_SUBNET_CIDR: &str = "10.73.10.0/24";
const SERVER_SUBNET_CIDR: &str = "10.73.11.0/24";
const ENDPOINT_SUBNET_CIDR: &str = "10.73.20.0/24";
const SERVER_ADDRESS: &str = "10.73.11.10";

/// The services the VPC carries an INTERFACE endpoint of, which is how a node of a VPC with no
/// way out reaches Systems Manager at all ("ssm", "ssmmessages" and "ec2messages" are the three
/// the Systems Manager user guide names for Session Manager and Run Command).
const ENDPOINT_SERVICES: &[&str] = &["ssm", "ssmmessages", "ec2messages"];

/// The state such an endpoint is in service in, and the non-terminal one it is created in
/// (`smithy_query(query="shape",shape="State")` of `VpcEndpoint$State`).
const ENDPOINT_AVAILABLE: &str = "available";

/// The port the server's listener serves on, the directory it serves out of, the document it
/// serves and the file its own request log goes in.
const PORT: u16 = 8080;
const DOCUMENT_ROOT: &str = "/srv/pages";
const NONCE: &str = "sim2real-acl-nonce-5b27";
const REQUEST_LOG: &str = "/var/log/listener.log";

/// The protocol numbers a network ACL entry names: TCP, which the probe is carried over, and
/// the value that stands for every protocol ("the protocol number. A value of `-1` means all
/// protocols", `NetworkAclEntry$Protocol`).
const TCP: &str = "6";
const EVERY_PROTOCOL: &str = "-1";

/// Every IPv4 address, which an entry or a rule that narrows nothing names.
const EVERY_ADDRESS: &str = "0.0.0.0/0";

/// The two actions an entry can take (`smithy_query(query="shape",shape="RuleAction")`).
const ALLOW: &str = "allow";
const DENY: &str = "deny";

/// The port an agent reaches Systems Manager over, which the narrowed outbound rule of the last
/// leg keeps: narrowing the group's egress is what that leg is about, not taking the node off
/// the service.
const AGENT_PORT: u16 = 443;

/// The ports a REPLY to one of the client's connections is addressed to: the range the kernel of
/// these images picks a connection's own port out of, which the guest publishes at
/// `/proc/sys/net/ipv4/ip_local_port_range` and the EC2 crate exports as `EPHEMERAL_PORT_RANGE`.
const EPHEMERAL_RETURN_PORTS: (u16, u16) = ec2::state::EPHEMERAL_PORT_RANGE;

/// The exit statuses the in-guest transfer program answers with, from the workspace's one
/// reading of that client: the transfer it made, and its own timeout for packets nothing
/// carried.
const FETCHED: &str = "0";
const TIMED_OUT: &str = "28";

/// What `%{http_code}` writes for a transfer that was never answered, and the status the
/// server's listener answers a request it served with.
const NO_STATUS: &str = "000";
const SERVED_STATUS: &str = "200";

/// The rule numbers the legs write their entries at: the allow-all the custom ACL is built with,
/// the deny below it, the ingress deny below that allow, and the ingress allow below the deny.
const ALLOW_ALL_RULE: i32 = 100;
const EGRESS_DENY_RULE: i32 = 50;
const INGRESS_DENY_RULE: i32 = 90;
const INGRESS_ALLOW_RULE: i32 = 80;

/// ONE entry a leg writes onto the server subnet's ACL.
#[derive(Debug, Clone, Copy)]
struct Entry {
    /// "The rule number for the entry" (`CreateNetworkAclEntryRequest$RuleNumber`), which is what
    /// decides WHICH matching entry applies.
    rule_number: i32,
    /// "Indicates whether this is an egress rule" (`$Egress`).
    egress: bool,
    /// "The protocol number" (`$Protocol`).
    protocol: &'static str,
    /// "Indicates whether to allow or deny the traffic that matches the rule" (`$RuleAction`).
    action: &'static str,
    /// "The IPv4 network range to allow or deny, in CIDR notation" (`$CidrBlock`).
    cidr: &'static str,
    /// "The range of ports the rule applies to" (`$PortRange`) — `None` for an entry over every
    /// protocol, which carries none.
    ports: Option<(u16, u16)>,
}

/// The entry that denies the REPLY leaving the server's subnet: the client's range, over the
/// ports a reply to its connection is addressed to, below the allow-all.
const DENY_THE_REPLY_OUT: Entry = Entry {
    rule_number: EGRESS_DENY_RULE,
    egress: true,
    protocol: TCP,
    action: DENY,
    cidr: CLIENT_SUBNET_CIDR,
    ports: Some(EPHEMERAL_RETURN_PORTS),
};

/// The entry that denies the REQUEST arriving in the server's subnet, below the allow-all.
const DENY_THE_REQUEST_IN: Entry = Entry {
    rule_number: INGRESS_DENY_RULE,
    egress: false,
    protocol: TCP,
    action: DENY,
    cidr: CLIENT_SUBNET_CIDR,
    ports: Some((PORT, PORT)),
};

/// The same request, allowed, at a still LOWER rule number than that deny.
const ALLOW_THE_REQUEST_IN: Entry = Entry {
    rule_number: INGRESS_ALLOW_RULE,
    egress: false,
    protocol: TCP,
    action: ALLOW,
    cidr: CLIENT_SUBNET_CIDR,
    ports: Some((PORT, PORT)),
};

/// What ONE leg does to the fixture before it probes, and what the probe must then report.
struct Leg {
    case: &'static str,
    /// The entries written onto the server subnet's ACL first.
    written: &'static [Entry],
    /// The entries taken off it first, as `(rule number, egress)`.
    deleted: &'static [(i32, bool)],
    /// Whether the server group's outbound rules are narrowed to the agent's own call first.
    narrow_server_egress: bool,
    /// The status the in-guest client exits with.
    exits: &'static str,
    /// What it writes for `%{http_code}`.
    code: &'static str,
    /// Whether the document the server's listener serves comes back.
    served: bool,
    /// Whether the server's own listener LOGGED this probe, which is what tells a request that
    /// reached it from one whose packets were dropped on the way.
    logged: bool,
}

/// What one in-guest probe came to: the three fields its script wrote on one line.
#[derive(Debug)]
struct Probe {
    exits: String,
    code: String,
    body: String,
}

/// The estate every leg is observed over.
struct Estate {
    emulator: Emulator,
    client: String,
    server: String,
    server_group: String,
    network_acl_id: String,
}

/// One successful `ec2Query` call of `action`, as its body.
async fn ec2_ok(emulator: &Emulator, case: &str, action: &str, params: &[(&str, &str)]) -> String {
    emulator.ec2(case, action, params).await
}

/// The subnet `CreateSubnet` makes in `vpc`, in the zone `zone`.
async fn subnet(emulator: &Emulator, case: &str, vpc: &str, cidr: &str, zone: &str) -> String {
    Emulator::answered(
        &ec2_ok(
            emulator,
            case,
            "CreateSubnet",
            &[
                ("VpcId", vpc),
                ("CidrBlock", cidr),
                ("AvailabilityZone", zone),
            ],
        )
        .await,
        "subnetId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: CreateSubnet must mint a subnet"))
}

/// The security group `CreateSecurityGroup` makes in `vpc`, which carries no inbound rule.
async fn group(emulator: &Emulator, case: &str, vpc: &str, name: &str) -> String {
    Emulator::answered(
        &ec2_ok(
            emulator,
            case,
            "CreateSecurityGroup",
            &[
                ("VpcId", vpc),
                ("GroupName", name),
                ("GroupDescription", "a group of the admission legs"),
            ],
        )
        .await,
        "groupId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup must mint a group"))
}

/// Write `entry` onto the ACL `network_acl_id` through `CreateNetworkAclEntry`.
async fn write_entry(emulator: &Emulator, case: &str, network_acl_id: &str, entry: &Entry) {
    let rule_number = entry.rule_number.to_string();
    let mut params = vec![
        ("NetworkAclId", network_acl_id),
        ("RuleNumber", rule_number.as_str()),
        ("Egress", if entry.egress { "true" } else { "false" }),
        ("Protocol", entry.protocol),
        ("RuleAction", entry.action),
        ("CidrBlock", entry.cidr),
    ];
    let ports = entry
        .ports
        .map(|(from, to)| (from.to_string(), to.to_string()));
    if let Some((from, to)) = ports.as_ref() {
        params.push(("PortRange.From", from.as_str()));
        params.push(("PortRange.To", to.as_str()));
    }
    ec2_ok(emulator, case, "CreateNetworkAclEntry", &params).await;
}

/// Take the entry `rule_number` names in `egress`'s direction off the ACL.
async fn delete_entry(
    emulator: &Emulator,
    case: &str,
    network_acl_id: &str,
    rule_number: i32,
    egress: bool,
) {
    let rule_number = rule_number.to_string();
    ec2_ok(
        emulator,
        case,
        "DeleteNetworkAclEntry",
        &[
            ("NetworkAclId", network_acl_id),
            ("RuleNumber", rule_number.as_str()),
            ("Egress", if egress { "true" } else { "false" }),
        ],
    )
    .await;
}

/// The association id the subnet `subnet_id` carries now, read off the describe the way a client
/// reads it.
async fn association_of(emulator: &Emulator, case: &str, subnet_id: &str) -> String {
    let body = ec2_ok(
        emulator,
        case,
        "DescribeNetworkAcls",
        &[
            ("Filter.1.Name", "association.subnet-id"),
            ("Filter.1.Value.1", subnet_id),
        ],
    )
    .await;
    super::ec2_instance_managed_nodes::elements(&body, "networkAclAssociationId")
        .into_iter()
        .next()
        .unwrap_or_else(|| panic!("case {case:?}: {subnet_id} is associated with no ACL: {body}"))
}

/// Put the ACL `network_acl_id` in the place of the one `subnet_id` carries now, the way a client
/// moves a subnet onto another ACL.
async fn associate(emulator: &Emulator, case: &str, subnet_id: &str, network_acl_id: &str) {
    let association_id = association_of(emulator, case, subnet_id).await;
    ec2_ok(
        emulator,
        case,
        "ReplaceNetworkAclAssociation",
        &[
            ("AssociationId", association_id.as_str()),
            ("NetworkAclId", network_acl_id),
        ],
    )
    .await;
}

/// Launch one instance in `subnet_id`, in the group `group_id`, running as `profile`, optionally
/// at the address `address` — as the instance id EC2 minted.
async fn launch(
    emulator: &Emulator,
    case: &str,
    image: &str,
    subnet_id: &str,
    group_id: &str,
    profile: &str,
    address: Option<&str>,
) -> String {
    let mut params = vec![
        ("ImageId", image),
        ("InstanceType", "t3.micro"),
        ("MinCount", "1"),
        ("MaxCount", "1"),
        ("SubnetId", subnet_id),
        ("SecurityGroupId.1", group_id),
        ("IamInstanceProfile.Name", profile),
    ];
    if let Some(address) = address {
        params.push(("PrivateIpAddress", address));
    }
    Emulator::answered(
        &ec2_ok(emulator, case, "RunInstances", &params).await,
        "instanceId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: RunInstances must mint an instance"))
}

/// Build the estate: the two subnets, a group on each node's interface with tcp/[`PORT`] admitted
/// inbound on the server's from the whole VPC, a custom ACL allowing both directions associated
/// onto both subnets in place of the VPC's default, and one managed node in each subnet.
///
/// Each node carries a group of its own because the VPC's DEFAULT group admits every member of
/// itself: two nodes left in it would be admitted by that rule rather than by what this writes.
async fn estate(case: &str) -> Estate {
    let emulator = Emulator::new();
    let vpc = Emulator::answered(
        &ec2_ok(&emulator, case, "CreateVpc", &[("CidrBlock", VPC_CIDR)]).await,
        "vpcId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must mint a VPC"));
    let client_subnet = subnet(
        &emulator,
        case,
        &vpc,
        CLIENT_SUBNET_CIDR,
        &format!("{REGION}a"),
    )
    .await;
    let server_subnet = subnet(
        &emulator,
        case,
        &vpc,
        SERVER_SUBNET_CIDR,
        &format!("{REGION}b"),
    )
    .await;
    let endpoint_subnet = subnet(
        &emulator,
        case,
        &vpc,
        ENDPOINT_SUBNET_CIDR,
        &format!("{REGION}a"),
    )
    .await;
    let client_group = group(&emulator, case, &vpc, "acl-legs-client").await;
    let server_group = group(&emulator, case, &vpc, "acl-legs-server").await;
    let port = PORT.to_string();
    ec2_ok(
        &emulator,
        case,
        "AuthorizeSecurityGroupIngress",
        &[
            ("GroupId", server_group.as_str()),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", port.as_str()),
            ("IpPermissions.1.ToPort", port.as_str()),
            ("IpPermissions.1.IpRanges.1.CidrIp", VPC_CIDR),
        ],
    )
    .await;

    // The custom ACL both subnets are moved onto: allow-all in each direction, which is the
    // posture every leg below starts from.
    let network_acl_id = Emulator::answered(
        &ec2_ok(&emulator, case, "CreateNetworkAcl", &[("VpcId", vpc.as_str())]).await,
        "networkAclId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: CreateNetworkAcl must mint an ACL"));
    for egress in [true, false] {
        write_entry(
            &emulator,
            case,
            &network_acl_id,
            &Entry {
                rule_number: ALLOW_ALL_RULE,
                egress,
                protocol: EVERY_PROTOCOL,
                action: ALLOW,
                cidr: EVERY_ADDRESS,
                ports: None,
            },
        )
        .await;
    }
    for subnet_id in [&client_subnet, &server_subnet] {
        associate(&emulator, case, subnet_id, &network_acl_id).await;
    }

    // The interface endpoints the scenario stands up before its nodes. An interface endpoint
    // carries PRIVATE DNS unless the request turns it off, and "enabling private DNS requires
    // both enableDnsSupport and enableDnsHostnames VPC attributes set to true", so the VPC's own
    // attribute is written first — a VPC a client created carries it off.
    ec2_ok(
        &emulator,
        case,
        "ModifyVpcAttribute",
        &[
            ("VpcId", vpc.as_str()),
            ("EnableDnsHostnames.Value", "true"),
        ],
    )
    .await;
    for service in ENDPOINT_SERVICES {
        let service_name = format!("com.amazonaws.{REGION}.{service}");
        ec2_ok(
            &emulator,
            case,
            "CreateVpcEndpoint",
            &[
                ("VpcId", vpc.as_str()),
                ("VpcEndpointType", "Interface"),
                ("ServiceName", service_name.as_str()),
                ("SubnetId.1", endpoint_subnet.as_str()),
                ("SecurityGroupId.1", server_group.as_str()),
            ],
        )
        .await;
    }
    endpoints_available(&emulator, case).await;

    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, "acl-legs-role", &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let server = launch(
        &emulator,
        case,
        &image,
        &server_subnet,
        &server_group,
        &profile,
        Some(SERVER_ADDRESS),
    )
    .await;
    let client = launch(
        &emulator,
        case,
        &image,
        &client_subnet,
        &client_group,
        &profile,
        None,
    )
    .await;
    // Both launches are moved far enough into the past that the spans the LAUNCH owes — the
    // instance's own move and the first boot of its guest — are already due, so what a leg
    // observes is the admission decision rather than how fast the host booted a machine. The
    // spans each INVOCATION owes are left exactly where the service put them.
    emulator.launched_ago(&server, launched_long_enough_ago());
    emulator.launched_ago(&client, launched_long_enough_ago());
    online(&emulator, case, &server).await;
    online(&emulator, case, &client).await;
    Estate {
        emulator,
        client,
        server,
        server_group,
        network_acl_id,
    }
}

/// Look again until every interface endpoint of the VPC reports [`ENDPOINT_AVAILABLE`], the way a
/// client waits for one before it uses it.
async fn endpoints_available(emulator: &Emulator, case: &str) {
    let deadline = ::std::time::Instant::now() + ENDPOINT_DEADLINE;
    loop {
        let body = ec2_ok(emulator, case, "DescribeVpcEndpoints", &[]).await;
        let states = super::ec2_instance_managed_nodes::elements(&body, "state");
        if states.len() == ENDPOINT_SERVICES.len()
            && states.iter().all(|state| state == ENDPOINT_AVAILABLE)
        {
            return;
        }
        assert!(
            ::std::time::Instant::now() < deadline,
            "case {case:?}: expected every interface endpoint to reach {ENDPOINT_AVAILABLE:?}, \
             got {states:?}"
        );
        ::tokio::time::sleep(ENDPOINT_POLL).await;
    }
}

/// How long that look-again is given, and how long one cycle of it pauses. Generous on purpose:
/// the move is a stored due instant and nothing sleeps for it, so this bound only ever turns a
/// move that never comes into a failure.
const ENDPOINT_DEADLINE: ::std::time::Duration = ::std::time::Duration::from_secs(60);
const ENDPOINT_POLL: ::std::time::Duration = ::std::time::Duration::from_millis(25);

/// Run `commands` in the guest of `instance` through Run Command and answer what it wrote on
/// standard output.
///
/// The invocation settles on this emulator's own clock: the send is answered `Pending` and the
/// invocation is read again until it reports a terminal status, with no owed instant moved on
/// its behalf ([`finished`]).
async fn ran_in_guest(
    emulator: &Emulator,
    case: &str,
    instance: &str,
    commands: &[String],
) -> String {
    let borrowed: Vec<&str> = commands.iter().map(String::as_str).collect();
    let command_id = send(emulator, case, instance, &borrowed).await;
    let invocation = finished(emulator, case, &command_id, instance).await;
    assert_eq!(
        invocation["Status"].as_str(),
        Some("Success"),
        "case {case:?}: expected the script to run to success in the guest, got {invocation}"
    );
    invocation["StandardOutputContent"]
        .as_str()
        .unwrap_or_default()
        .to_string()
}

/// Start the listener in the server's guest: it serves [`NONCE`] on tcp/[`PORT`] out of
/// [`DOCUMENT_ROOT`] and writes its own request log to [`REQUEST_LOG`].
async fn start_listener(estate: &Estate, case: &str) {
    let started = ran_in_guest(
        &estate.emulator,
        case,
        &estate.server,
        &[
            "set -e".to_string(),
            format!("mkdir -p {DOCUMENT_ROOT}"),
            format!("echo {NONCE} > {DOCUMENT_ROOT}/index.html"),
            format!(
                "nohup python3 -m http.server {PORT} --directory {DOCUMENT_ROOT} \
                 > {REQUEST_LOG} 2>&1 &"
            ),
            "echo STARTED".to_string(),
        ],
    )
    .await;
    assert!(
        started.contains("STARTED"),
        "case {case:?}: the invocation that starts the listener must run, got {started:?}"
    );
}

/// What the CLIENT node's probe of the server came to, read off the one line its script wrote:
/// the status the transfer program exited with, the response code it reported and the document it
/// saved.
async fn probe(estate: &Estate, case: &str) -> Probe {
    let wrote = ran_in_guest(
        &estate.emulator,
        case,
        &estate.client,
        &[
            "set -uo pipefail".to_string(),
            "rm -f /tmp/body".to_string(),
            format!(
                "CODE=$(curl -s -m 8 -o /tmp/body -w '%{{http_code}}' \
                 http://{SERVER_ADDRESS}:{PORT}/index.html) ; RC=$?"
            ),
            "BODY=$(cat /tmp/body 2>/dev/null || true)".to_string(),
            "echo \"probe rc=$RC code=$CODE body=$BODY\"".to_string(),
        ],
    )
    .await;
    let line = wrote
        .lines()
        .find(|line| line.starts_with("probe "))
        .unwrap_or_else(|| panic!("case {case:?}: the probe must write its one line, got {wrote:?}"));
    let field = |name: &str| {
        line.split_whitespace()
            .find_map(|field| field.strip_prefix(name))
            .unwrap_or_default()
            .to_string()
    };
    Probe {
        exits: field("rc="),
        code: field("code="),
        body: field("body="),
    }
}

/// How many requests the server's own listener has LOGGED, read in the server's guest.
async fn logged_requests(estate: &Estate, case: &str) -> usize {
    let wrote = ran_in_guest(
        &estate.emulator,
        case,
        &estate.server,
        &[
            "set -uo pipefail".to_string(),
            format!("HITS=$(grep -c 'GET /' {REQUEST_LOG} || true)"),
            "echo \"hits=$HITS\"".to_string(),
        ],
    )
    .await;
    wrote
        .lines()
        .find_map(|line| line.trim().strip_prefix("hits="))
        .and_then(|count| count.trim().parse::<usize>().ok())
        .unwrap_or_else(|| panic!("case {case:?}: the server must count its own log, got {wrote:?}"))
}

/// Narrow the server group's outbound rules to the agent's own HTTPS call: the all-traffic rule a
/// new group carries is revoked and tcp/[`AGENT_PORT`] authorized in its place, so the group no
/// longer lets this leg's REPLY out by any rule of its own while the node goes on reporting to
/// Systems Manager.
async fn narrow_egress(estate: &Estate, case: &str) {
    ec2_ok(
        &estate.emulator,
        case,
        "RevokeSecurityGroupEgress",
        &[
            ("GroupId", estate.server_group.as_str()),
            ("IpPermissions.1.IpProtocol", EVERY_PROTOCOL),
            ("IpPermissions.1.IpRanges.1.CidrIp", EVERY_ADDRESS),
        ],
    )
    .await;
    let agent_port = AGENT_PORT.to_string();
    ec2_ok(
        &estate.emulator,
        case,
        "AuthorizeSecurityGroupEgress",
        &[
            ("GroupId", estate.server_group.as_str()),
            ("IpPermissions.1.IpProtocol", "tcp"),
            ("IpPermissions.1.FromPort", agent_port.as_str()),
            ("IpPermissions.1.ToPort", agent_port.as_str()),
            ("IpPermissions.1.IpRanges.1.CidrIp", EVERY_ADDRESS),
        ],
    )
    .await;
}

/// The legs, in the order they are driven: each one changes the filters and then probes.
const LEGS: &[Leg] = &[
    Leg {
        case: "the allow-all ACL and the inbound rule that admits the probe",
        written: &[],
        deleted: &[],
        narrow_server_egress: false,
        exits: FETCHED,
        code: SERVED_STATUS,
        served: true,
        logged: true,
    },
    // The ACL is STATELESS: the inbound allow that admitted the request says nothing about the
    // reply, so a deny on the reply's way out drops it — and because nothing came back to the
    // client's connection, the request never reached the listener at all.
    Leg {
        case: "a deny on the reply's way out of the server subnet, below the allow",
        written: &[DENY_THE_REPLY_OUT],
        deleted: &[],
        narrow_server_egress: false,
        exits: TIMED_OUT,
        code: NO_STATUS,
        served: false,
        logged: false,
    },
    Leg {
        case: "that entry deleted again",
        written: &[],
        deleted: &[(EGRESS_DENY_RULE, true)],
        narrow_server_egress: false,
        exits: FETCHED,
        code: SERVED_STATUS,
        served: true,
        logged: true,
    },
    // Rule number, not specificity, decides which of two matching entries applies.
    Leg {
        case: "a deny on the request's way in, below the allow",
        written: &[DENY_THE_REQUEST_IN],
        deleted: &[],
        narrow_server_egress: false,
        exits: TIMED_OUT,
        code: NO_STATUS,
        served: false,
        logged: false,
    },
    Leg {
        case: "the same request allowed at a still lower rule number",
        written: &[ALLOW_THE_REQUEST_IN],
        deleted: &[],
        narrow_server_egress: false,
        exits: FETCHED,
        code: SERVED_STATUS,
        served: true,
        logged: true,
    },
    // The security group DOES track the connection: with every ACL entry of this leg's own gone
    // and the group's outbound rules narrowed to the agent's call, the reply to the request the
    // group admitted still comes back.
    Leg {
        case: "no ACL entry of its own and the server group's egress narrowed",
        written: &[],
        deleted: &[
            (INGRESS_ALLOW_RULE, false),
            (INGRESS_DENY_RULE, false),
        ],
        narrow_server_egress: true,
        exits: FETCHED,
        code: SERVED_STATUS,
        served: true,
        logged: true,
    },
];

/// RULE: each leg of a VPC filtering scenario is a Run Command round trip that settles on this
/// emulator's own clock, and the verdict it carries is the admission decision the two filters
/// compute — a stateless ACL deciding each direction by rule number, a stateful group admitting
/// the reply to a request it let in.
#[tokio::test]
async fn every_filtering_leg_settles_and_carries_the_admission_decision() {
    let case = "the filtering legs";
    let estate = estate(case).await;
    start_listener(&estate, case).await;

    // Every probe the listener answered, counted as the legs go: a leg whose packets were
    // dropped adds none, which is what tells a dropped request from a refused or served one.
    let mut answered = 0_usize;
    for leg in LEGS {
        let case = leg.case;
        for (rule_number, egress) in leg.deleted {
            delete_entry(
                &estate.emulator,
                case,
                &estate.network_acl_id,
                *rule_number,
                *egress,
            )
            .await;
        }
        for entry in leg.written {
            write_entry(&estate.emulator, case, &estate.network_acl_id, entry).await;
        }
        if leg.narrow_server_egress {
            narrow_egress(&estate, case).await;
        }

        let probed = probe(&estate, case).await;
        assert_eq!(
            probed.exits, leg.exits,
            "case {case:?}: expected the in-guest client to exit {expected:?}, got {probed:?}",
            expected = leg.exits
        );
        assert_eq!(
            probed.code, leg.code,
            "case {case:?}: expected the response code {expected:?}, got {probed:?}",
            expected = leg.code
        );
        assert_eq!(
            probed.body == NONCE,
            leg.served,
            "case {case:?}: expected the served document to come back={expected}, got {probed:?}",
            expected = leg.served
        );

        if leg.logged {
            answered += 1;
        }
        let hits = logged_requests(&estate, case).await;
        assert_eq!(
            hits, answered,
            "case {case:?}: expected the server's own listener to have logged {answered} \
             request(s), got {hits}"
        );
    }
}
