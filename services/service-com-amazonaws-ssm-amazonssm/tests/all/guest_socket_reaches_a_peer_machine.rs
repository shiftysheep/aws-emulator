// SPDX-License-Identifier: CC0-1.0

//! A program inside one managed node's guest opening a TCP CONNECTION OF ITS OWN to a port of
//! ANOTHER machine of the account's network — Systems Manager, Amazon EC2 and IAM on one engine
//! ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: a connection a guest's program opens to an address of the account's own
//! network is decided by that network and then by the machine at the far end, and the three
//! outcomes are a different diagnosis each:
//!
//! * the packets are carried and a server is listening there — the connection is ACCEPTED and
//!   that server answers the request written on it;
//! * the packets are carried and nothing is listening on the port — the machine REFUSES the
//!   connection, which is the one thing a host says for a closed port;
//! * nothing admits the packets, or no route carries them to a machine of the account at all —
//!   they are DROPPED with no reply, so only the program's own wait ends the attempt; while an
//!   address the network carries nothing toward is answered by the sender's own stack, which has
//!   no route to it.
//!
//! "All rules are permissive" and a source is "a CIDR range, security group, or prefix list"
//! (`RevokeSecurityGroupIngress`), so a rule whose source is another security group admits the
//! members of that group and a packet no rule names is simply dropped — never refused.
//!
//! The sibling suite [`super::security_group_resolution_through_run_command`] asserts the same
//! data plane through the transfer program the guest's image ships, and
//! [`super::guest_socket_reaches_its_own_listener`] asserts the machine's own ports for a program
//! that writes on a socket itself. This one is the cross-machine half of that second reading:
//! every in-guest reachability probe a client writes opens the connection itself, and until it
//! reaches the peer's listener a client cannot tell a drop from a deployment that serves nothing.
//!
//! The rows differ along what the rule generalises over: WHICH address the program dials (the
//! peer's own address, an address of the VPC no machine of it has, and an address outside the
//! VPC no route carries), WHICH port (one the peer serves and one nothing of it listens on), and
//! WHAT the receiving group admits at the time (nothing at all, a rule whose source is the
//! sender's own security group, and one whose source is a managed prefix list naming the sender's
//! subnet).

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};
use super::guest_instance_profile_identity::{online, read_in_guest};
use super::guest_program_machine_files::last_line;

/// The document the listener the server's own invocation starts serves.
const NONCE: &str = "sim2real-peersock-nonce-9c42";

/// The port that listener serves on, the directory of the machine it serves out of, and where its
/// own access log goes — what counts the requests that really reached it.
const SERVED_PORT: u16 = 8080;
const DOCUMENT_ROOT: &str = "/srv/pages";
const REQUEST_LOG: &str = "/var/log/listener.log";

/// A port of the SAME machine nothing of its guest is listening on, which a group may still
/// admit: an admitted port that is closed is refused by the machine itself.
const CLOSED_PORT: u16 = 8081;

/// The network the cases are built in: the VPC, the subnet each node stands in, and the address
/// the server answers at.
const VPC_CIDR: &str = "10.73.0.0/16";
const CLIENT_SUBNET_CIDR: &str = "10.73.10.0/24";
const SERVER_SUBNET_CIDR: &str = "10.73.11.0/24";
const SERVER_ADDRESS: &str = "10.73.11.10";

/// An address of the SAME VPC no machine of these cases has: the subnet's routes carry packets
/// toward it and nothing answers them.
const VACANT_ADDRESS: &str = "10.73.11.99";

/// An address outside the VPC that no route of its subnets names — a documentation range
/// (RFC 5737), which no interface of this account answers at.
const UNROUTED_ADDRESS: &str = "192.0.2.7";

/// The number a host answers a connection it has no route for with: `ENETUNREACH`.
const ENETUNREACH: i64 = 101;

/// What one attempt comes to, as the probe program classifies it.
const OPENED: &str = "OPEN";
const REFUSED: &str = "REFUSED";
const TIMED_OUT: &str = "TIMEOUT";
const ERRORED: &str = "ERR";

/// The status the peer's static server answers the document it serves with.
const SERVED_STATUS: &str = "200";

/// The program the probing invocation runs: it opens a connection to each address its argument
/// names, writes one request on it, reads the answer back, and prints ONE JSON line saying what
/// each attempt came to — the shape every in-guest reachability probe has.
///
/// The wait it gives a connection is GENEROUS: what the rows are about is what the network and
/// the far machine did with the packets, never how fast the host it runs on is, and every outcome
/// this emulator states is answered at once rather than waited out.
const PROBE: &str = r#"import json, socket, sys

# Far longer than any answer this network takes: the probe waits for the ANSWER, not for a span.
PATIENCE = 120


def probe(host, port, path):
    try:
        connection = socket.create_connection((host, int(port)), PATIENCE)
    except ConnectionRefusedError as error:
        return {"outcome": "REFUSED", "errno": error.errno, "status": "", "body": ""}
    except socket.timeout as error:
        return {"outcome": "TIMEOUT", "errno": error.errno, "status": "", "body": ""}
    except OSError as error:
        return {"outcome": "ERR", "errno": error.errno, "status": "", "body": ""}
    try:
        connection.sendall(("GET %s HTTP/1.0\r\n\r\n" % path).encode("ascii"))
        received = b""
        while True:
            block = connection.recv(65536)
            if not block:
                break
            received += block
    except OSError as error:
        return {"outcome": "ERR", "errno": error.errno, "status": "", "body": ""}
    finally:
        connection.close()
    head, _, body = received.partition(b"\r\n\r\n")
    status = head.split(b"\r\n")[0].decode("ascii", "replace").split(" ")
    return {
        "outcome": "OPEN",
        "errno": None,
        "status": status[1] if len(status) > 1 else "",
        "body": body.decode("utf-8", "replace").strip(),
    }


print(json.dumps({
    name: probe(host, port, path)
    for name, host, port, path in json.loads(sys.argv[1])
}))
"#;

/// One row: the member of the printed line it is about, what it is about, the address and port the
/// program dials, and what the attempt must come to.
struct ProbeCase {
    member: &'static str,
    case: &'static str,
    host: &'static str,
    port: u16,
    outcome: &'static str,
    errno: Option<i64>,
    status: &'static str,
    body: &'static str,
}

/// The rows asserted with NO rule admitting the sender: everything the sender writes is dropped,
/// and only an address the network carries nothing toward is answered by its own stack.
const BEFORE_THE_RULE: &[ProbeCase] = &[
    ProbeCase {
        member: "served-port",
        case: "the peer's served port with no rule admitting the sender",
        host: SERVER_ADDRESS,
        port: SERVED_PORT,
        outcome: TIMED_OUT,
        errno: None,
        status: "",
        body: "",
    },
    ProbeCase {
        member: "closed-port",
        case: "a port of the peer nothing listens on, with no rule admitting the sender",
        host: SERVER_ADDRESS,
        port: CLOSED_PORT,
        outcome: TIMED_OUT,
        errno: None,
        status: "",
        body: "",
    },
    ProbeCase {
        member: "vacant-address",
        case: "an address of the same VPC no machine of it has",
        host: VACANT_ADDRESS,
        port: SERVED_PORT,
        outcome: TIMED_OUT,
        errno: None,
        status: "",
        body: "",
    },
    ProbeCase {
        member: "unrouted-address",
        case: "an address no route of the sender's subnet carries packets toward",
        host: UNROUTED_ADDRESS,
        port: SERVED_PORT,
        outcome: ERRORED,
        errno: Some(ENETUNREACH),
        status: "",
        body: "",
    },
];

/// The rows asserted once a rule whose SOURCE IS THE SENDER'S OWN GROUP admits both ports: the
/// served one answers, the closed one is refused by the machine, and the two addresses no machine
/// of the account answers at are unchanged — a rule admits members of a group, not addresses
/// nothing holds.
const AFTER_THE_RULE: &[ProbeCase] = &[
    ProbeCase {
        member: "served-port",
        case: "the peer's served port once the source-group rule admits the sender",
        host: SERVER_ADDRESS,
        port: SERVED_PORT,
        outcome: OPENED,
        errno: None,
        status: SERVED_STATUS,
        body: NONCE,
    },
    ProbeCase {
        member: "closed-port",
        case: "an admitted port of the peer nothing listens on",
        host: SERVER_ADDRESS,
        port: CLOSED_PORT,
        outcome: REFUSED,
        errno: None,
        status: "",
        body: "",
    },
    ProbeCase {
        member: "vacant-address",
        case: "an address of the same VPC no machine of it has, under the same rule",
        host: VACANT_ADDRESS,
        port: SERVED_PORT,
        outcome: TIMED_OUT,
        errno: None,
        status: "",
        body: "",
    },
    ProbeCase {
        member: "unrouted-address",
        case: "an address no route carries packets toward, under the same rule",
        host: UNROUTED_ADDRESS,
        port: SERVED_PORT,
        outcome: ERRORED,
        errno: Some(ENETUNREACH),
        status: "",
        body: "",
    },
];

/// The rows asserted once the source-group rule is replaced by one whose source is a MANAGED
/// PREFIX LIST naming the sender's subnet: the served port answers again — the source kind changed
/// and the rule admits the same sender — while the port that rule does not name is back to being
/// dropped.
const BY_PREFIX_LIST: &[ProbeCase] = &[
    ProbeCase {
        member: "served-port",
        case: "the peer's served port under a rule whose source is a prefix list",
        host: SERVER_ADDRESS,
        port: SERVED_PORT,
        outcome: OPENED,
        errno: None,
        status: SERVED_STATUS,
        body: NONCE,
    },
    ProbeCase {
        member: "closed-port",
        case: "a port of the peer that prefix-list rule does not name",
        host: SERVER_ADDRESS,
        port: CLOSED_PORT,
        outcome: TIMED_OUT,
        errno: None,
        status: "",
        body: "",
    },
];

/// The estate the rows are observed over.
struct Estate {
    emulator: Emulator,
    server: String,
    client: String,
    server_group: String,
    client_group: String,
}

/// Build it: a VPC with a subnet per node, a group of its own on each node's interface, and one
/// managed node in each — the server at [`SERVER_ADDRESS`].
///
/// Each node carries a group of its own because the VPC's DEFAULT group admits every member of
/// itself: two nodes left in it would be admitted by that rule rather than by what a case writes.
async fn estate(case: &str, name: &str) -> Estate {
    let emulator = Emulator::new();
    let vpc = Emulator::answered(
        &emulator
            .ec2(case, "CreateVpc", &[("CidrBlock", VPC_CIDR)])
            .await,
        "vpcId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: CreateVpc must mint a VPC"));
    let client_subnet = subnet(&emulator, case, &vpc, CLIENT_SUBNET_CIDR).await;
    let server_subnet = subnet(&emulator, case, &vpc, SERVER_SUBNET_CIDR).await;
    let server_group = group(&emulator, case, &vpc, &format!("{name}-server")).await;
    let client_group = group(&emulator, case, &vpc, &format!("{name}-client")).await;

    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let profile = emulator
        .profile(case, name, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let server = launched(
        &emulator,
        case,
        "the server",
        &[
            ("ImageId", image.as_str()),
            ("InstanceType", "t3.micro"),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("SubnetId", server_subnet.as_str()),
            ("PrivateIpAddress", SERVER_ADDRESS),
            ("SecurityGroupId.1", server_group.as_str()),
            ("IamInstanceProfile.Name", profile.as_str()),
        ],
    )
    .await;
    let client = launched(
        &emulator,
        case,
        "the client",
        &[
            ("ImageId", image.as_str()),
            ("InstanceType", "t3.micro"),
            ("MinCount", "1"),
            ("MaxCount", "1"),
            ("SubnetId", client_subnet.as_str()),
            ("SecurityGroupId.1", client_group.as_str()),
            ("IamInstanceProfile.Name", profile.as_str()),
        ],
    )
    .await;
    // Both launches are moved far enough into the past that every span they are owed — the
    // instance's own move and the first boot of its guest — is already due, so a case about what
    // a COMMAND reads is not a race with how fast the host runs.
    emulator.launched_ago(&server, launched_long_enough_ago());
    emulator.launched_ago(&client, launched_long_enough_ago());
    online(&emulator, case, &server).await;
    online(&emulator, case, &client).await;
    Estate {
        emulator,
        server,
        client,
        server_group,
        client_group,
    }
}

/// The instance `RunInstances` mints for `params`.
async fn launched(
    emulator: &Emulator,
    case: &str,
    which: &str,
    params: &[(&str, &str)],
) -> String {
    Emulator::answered(
        &emulator.ec2(case, "RunInstances", params).await,
        "instanceId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: RunInstances must mint {which}"))
}

/// The subnet `CreateSubnet` makes in `vpc`.
async fn subnet(emulator: &Emulator, case: &str, vpc: &str, cidr: &str) -> String {
    Emulator::answered(
        &emulator
            .ec2(
                case,
                "CreateSubnet",
                &[
                    ("VpcId", vpc),
                    ("CidrBlock", cidr),
                    ("AvailabilityZone", format!("{REGION}a").as_str()),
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
        &emulator
            .ec2(
                case,
                "CreateSecurityGroup",
                &[
                    ("VpcId", vpc),
                    ("GroupName", name),
                    ("GroupDescription", "a group of the peer-socket cases"),
                ],
            )
            .await,
        "groupId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: CreateSecurityGroup must mint a group"))
}

/// Start the listener in the server's guest through Run Command, serving [`NONCE`] on
/// [`SERVED_PORT`] and nothing at all on [`CLOSED_PORT`].
async fn start_listener(estate: &Estate, case: &str) {
    let started = read_in_guest(
        &estate.emulator,
        case,
        &estate.server,
        &[
            "set -e".to_string(),
            format!("mkdir -p {DOCUMENT_ROOT}"),
            format!("echo {NONCE} > {DOCUMENT_ROOT}/index.html"),
            format!(
                "nohup python3 -m http.server {SERVED_PORT} --directory {DOCUMENT_ROOT} \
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

/// The argument the probe program is handed: one entry per row, naming what to dial.
fn asked(rows: &[ProbeCase]) -> String {
    let entries: Vec<Value> = rows
        .iter()
        .map(|row| json!([row.member, row.host, row.port, "/index.html"]))
        .collect();
    Value::Array(entries).to_string()
}

/// Run the probe in the CLIENT's guest over `rows` and answer the one JSON line it printed.
async fn probed(estate: &Estate, case: &str, rows: &[ProbeCase]) -> Value {
    let program = format!("python3 - '{}' <<'PROBEEOF'\n{PROBE}PROBEEOF", asked(rows));
    let read = read_in_guest(
        &estate.emulator,
        case,
        &estate.client,
        &program.lines().map(str::to_string).collect::<Vec<String>>(),
    )
    .await;
    serde_json::from_str(last_line(&read)).unwrap_or_else(|error| {
        panic!("case {case:?}: the probe must print one JSON line ({error}): {read:?}")
    })
}

/// Check every row of `rows` against the document the probe printed.
fn answered_as(printed: &Value, rows: &[ProbeCase]) {
    for row in rows {
        let got = &printed[row.member];
        assert_eq!(
            got["outcome"].as_str(),
            Some(row.outcome),
            "case {:?}: expected the attempt to come to {}, got {got}",
            row.case,
            row.outcome
        );
        if let Some(errno) = row.errno {
            assert_eq!(
                got["errno"].as_i64(),
                Some(errno),
                "case {:?}: expected errno {errno} on the attempt, got {got}",
                row.case
            );
        }
        assert_eq!(
            got["status"].as_str().unwrap_or_default(),
            row.status,
            "case {:?}: expected the status the peer's own server answered, got {got}",
            row.case
        );
        assert_eq!(
            got["body"].as_str().unwrap_or_default(),
            row.body,
            "case {:?}: expected the document the peer's own server serves, got {got}",
            row.case
        );
    }
}

/// How many requests the server's OWN access log counts, read in the server's guest — the count a
/// client reads to tell a request that reached the listener from one nothing carried.
async fn logged_hits(estate: &Estate, case: &str) -> String {
    read_in_guest(
        &estate.emulator,
        case,
        &estate.server,
        &[
            "set -uo pipefail".to_string(),
            format!("grep -c 'GET /' {REQUEST_LOG} || true"),
        ],
    )
    .await
    .trim()
    .to_string()
}

/// The ec2Query fields of ONE inbound rule of `group` over `from_port`..`to_port` whose source is
/// the security group `source_group` — "the source is the security group itself", which admits
/// the members of that group.
fn source_group_rule(
    group: &str,
    source_group: &str,
    from_port: u16,
    to_port: u16,
) -> Vec<(String, String)> {
    vec![
        ("GroupId".to_string(), group.to_string()),
        (
            "IpPermissions.1.IpProtocol".to_string(),
            "tcp".to_string(),
        ),
        (
            "IpPermissions.1.FromPort".to_string(),
            from_port.to_string(),
        ),
        ("IpPermissions.1.ToPort".to_string(), to_port.to_string()),
        (
            "IpPermissions.1.Groups.1.GroupId".to_string(),
            source_group.to_string(),
        ),
    ]
}

/// The ec2Query fields of ONE inbound rule of `group` on [`SERVED_PORT`] whose source is the
/// managed prefix list `prefix_list` — a source kind of its own ("a CIDR range, security group,
/// or prefix list", `RevokeSecurityGroupIngress`), which admits exactly the addresses that list's
/// entries hold.
fn prefix_list_rule(group: &str, prefix_list: &str) -> Vec<(String, String)> {
    vec![
        ("GroupId".to_string(), group.to_string()),
        (
            "IpPermissions.1.IpProtocol".to_string(),
            "tcp".to_string(),
        ),
        (
            "IpPermissions.1.FromPort".to_string(),
            SERVED_PORT.to_string(),
        ),
        (
            "IpPermissions.1.ToPort".to_string(),
            SERVED_PORT.to_string(),
        ),
        (
            "IpPermissions.1.PrefixListIds.1.PrefixListId".to_string(),
            prefix_list.to_string(),
        ),
    ]
}

/// One ec2Query call carrying `fields`, which must be served — the wire helper asserts the status
/// itself, and the answer carries the acknowledgement the action reports.
async fn ec2_ok(emulator: &Emulator, case: &str, action: &str, fields: &[(String, String)]) {
    let params: Vec<(&str, &str)> = fields
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let answered = emulator.ec2(case, action, &params).await;
    assert!(
        Emulator::answered(&answered, "return").as_deref() == Some("true"),
        "case {case:?}: {action} must report it was carried out, got {answered}"
    );
}

/// RULE: a connection a guest's program opens to another machine of the account is carried only
/// where a rule of a group on the receiving interface names the sender — a rule whose source is
/// the sender's own security group does, and so does one whose source is a managed prefix list
/// holding the sender's range — and then the machine at that address decides it: the served port
/// answers with its own document and logs the request, an admitted port nothing listens on is
/// refused, a packet no rule admits is dropped so the program's own wait ends the attempt, and an
/// address no route carries packets toward is answered by the sender's own stack.
#[tokio::test]
async fn a_guest_program_connects_to_a_peer_machine_the_network_admits() {
    let case = "the peer-socket table";
    let estate = estate(case, "peer-socket-role").await;
    start_listener(&estate, case).await;

    // Nothing admits the sender yet.
    let before = probed(&estate, "before the source-group rule", BEFORE_THE_RULE).await;
    answered_as(&before, BEFORE_THE_RULE);
    // ... and nothing of what it wrote reached the listener, which is what its own log says.
    let hits_before = logged_hits(&estate, case).await;
    assert_eq!(
        hits_before, "0",
        "case {case:?}: expected the listener to have answered nothing yet, got {hits_before:?}"
    );

    // The rule whose source is the sender's own group, over both ports.
    let by_group = source_group_rule(
        &estate.server_group,
        &estate.client_group,
        SERVED_PORT,
        CLOSED_PORT,
    );
    ec2_ok(
        &estate.emulator,
        case,
        "AuthorizeSecurityGroupIngress",
        &by_group,
    )
    .await;

    let after = probed(&estate, "after the source-group rule", AFTER_THE_RULE).await;
    answered_as(&after, AFTER_THE_RULE);

    // The admitted request is one the listener really answered, so its own log counts it — and
    // counts it ONCE: the attempt on the closed port and the two addresses nothing answers at
    // never reached a server at all.
    let hits_after = logged_hits(&estate, case).await;
    assert_eq!(
        hits_after, "1",
        "case {case:?}: expected the listener's own log to count the one admitted request, got \
         {hits_after:?}"
    );

    // The SOURCE KIND is what the rule generalises over: with the group rule revoked and a managed
    // prefix list naming the sender's subnet authorized in its place, what admits the sender is
    // what that list holds — the same connection, admitted by a reference resolved at the instant
    // the packet is decided.
    ec2_ok(
        &estate.emulator,
        case,
        "RevokeSecurityGroupIngress",
        &by_group,
    )
    .await;
    let list = Emulator::answered(
        &estate
            .emulator
            .ec2(
                case,
                "CreateManagedPrefixList",
                &[
                    ("PrefixListName", "peer-socket-clients"),
                    ("MaxEntries", "4"),
                    ("AddressFamily", "IPv4"),
                    ("Entry.1.Cidr", CLIENT_SUBNET_CIDR),
                    ("Entry.1.Description", "the client subnet"),
                ],
            )
            .await,
        "prefixListId",
    )
    .unwrap_or_else(|| panic!("case {case:?}: CreateManagedPrefixList must mint a list"));
    let by_list = prefix_list_rule(&estate.server_group, &list);
    ec2_ok(
        &estate.emulator,
        case,
        "AuthorizeSecurityGroupIngress",
        &by_list,
    )
    .await;

    let by_prefix_list = probed(&estate, "under the prefix-list rule", BY_PREFIX_LIST).await;
    answered_as(&by_prefix_list, BY_PREFIX_LIST);
}
