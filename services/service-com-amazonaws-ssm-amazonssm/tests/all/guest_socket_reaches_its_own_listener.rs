// SPDX-License-Identifier: CC0-1.0

//! A program inside a node's guest opening a TCP CONNECTION OF ITS OWN to a port a server of
//! that same machine is listening on, driven end to end with Systems Manager, Amazon EC2, IAM
//! and AWS STS on one engine ([`super::ec2_instance_managed_nodes`]).
//!
//! RULE under test: a connection a program of a guest opens to a port a server OF ITS OWN
//! MACHINE is listening on is ACCEPTED and answered by that server, whatever the program opens
//! it with — the machine's own stack carries it without a packet leaving the machine — and only
//! a port no server of the machine is listening on is refused. The sibling suite
//! ([`super::guest_listener_probed_by_a_later_invocation`]) asserts the same rule through the
//! machine's own HTTP client; this one asserts it for a program that writes the request on a
//! socket itself, which is what every in-guest reachability probe is built on.
//!
//! The rows differ along what the rule generalises over: WHICH address of its own machine the
//! program dials (the loopback address, the loopback NAME, the address of the machine's own
//! interface), which port it dials (two servers the machine started, and one nothing of it
//! listens on), and which document of that server's directory it asks for.

use serde_json::{json, Value};

use super::ec2_instance_managed_nodes::{elements, Emulator};
use super::guest_instance_profile_identity::read_in_guest;
use super::guest_program_machine_files::{last_line, node};

/// The documents the listeners the first invocation starts serve, and the directories they are
/// served out of.
const FIRST_DOCUMENT: &str = "socket-probe-first-5b31";
const SECOND_DOCUMENT: &str = "socket-probe-second-5b31";
const FIRST_ROOT: &str = "/srv/first";
const SECOND_ROOT: &str = "/srv/second";

/// The ports the two listeners serve on, and one nothing of the machine listens on.
const FIRST_PORT: u16 = 8080;
const SECOND_PORT: u16 = 9090;
const CLOSED_PORT: u16 = 8099;

/// The error a host answers a connection to a port nothing is listening on with, as a Python
/// program reads its name.
const REFUSED: &str = "ConnectionRefusedError";

/// The status a static server of a machine answers for a document its directory holds.
const SERVED: &str = "200";

/// The program the probing invocation runs: it opens a connection to each address its argument
/// names, writes one request on it, reads the answer back and prints ONE JSON line saying what
/// each attempt came to — the shape every in-guest reachability probe has.
///
/// The wait it gives a connection is GENEROUS: what the rows are about is whether the machine
/// accepts the connection at all, never how fast the host it runs on is, and a port nothing is
/// listening on is refused at once rather than waited out.
const PROBE: &str = r#"import json, socket, sys

# Far longer than a connection to one's own machine ever takes: the probe waits for the
# ANSWER, not for a span.
PATIENCE = 120


def probe(host, port, path):
    try:
        connection = socket.create_connection((host, int(port)), PATIENCE)
    except OSError as error:
        return {"outcome": "ERR", "detail": type(error).__name__}
    try:
        connection.sendall(("GET %s HTTP/1.0\r\n\r\n" % path).encode("ascii"))
        received = b""
        while True:
            block = connection.recv(65536)
            if not block:
                break
            received += block
    except OSError as error:
        return {"outcome": "ERR", "detail": type(error).__name__}
    finally:
        connection.close()
    head, _, body = received.partition(b"\r\n\r\n")
    status = head.split(b"\r\n")[0].decode("ascii", "replace").split(" ")
    return {
        "outcome": "OPEN",
        "status": status[1] if len(status) > 1 else "",
        "body": body.decode("utf-8", "replace").strip(),
    }


print(json.dumps({
    name: probe(host, port, path)
    for name, host, port, path in json.loads(sys.argv[1])
}))
"#;

/// One row: what it is about, the address and port the program dials, the document it asks for,
/// and what the attempt must come to.
struct ProbeCase {
    /// The member of the printed line this row is about.
    member: &'static str,
    /// What the row is about, for the assertion.
    case: &'static str,
    /// The address the program dials, as it writes it.
    host: &'static str,
    /// The port it dials.
    port: u16,
    /// The path it asks that server for.
    path: &'static str,
    /// What the attempt comes to: `OPEN` for a connection the machine accepted, `ERR` for one
    /// it answered an error for.
    outcome: &'static str,
    /// The status the machine's own server answered, and the empty text for an attempt nothing
    /// answered at all.
    status: &'static str,
    /// The document the server must answer with, and the empty text for an attempt nothing
    /// answered.
    body: &'static str,
    /// The name of the error a refused attempt raises, and the empty text for a served one.
    detail: &'static str,
}

/// The rows the rule is asserted over.
const ROWS: &[ProbeCase] = &[
    ProbeCase {
        member: "loopback-address",
        case: "the loopback address of the machine's own listener",
        host: "127.0.0.1",
        port: FIRST_PORT,
        path: "/token",
        outcome: "OPEN",
        status: SERVED,
        body: FIRST_DOCUMENT,
        detail: "",
    },
    ProbeCase {
        member: "loopback-name",
        case: "the loopback NAME of the same listener",
        host: "localhost",
        port: FIRST_PORT,
        path: "/token",
        outcome: "OPEN",
        status: SERVED,
        body: FIRST_DOCUMENT,
        detail: "",
    },
    ProbeCase {
        member: "second-listener",
        case: "another listener of the same machine, on its own port and directory",
        host: "127.0.0.1",
        port: SECOND_PORT,
        path: "/token",
        outcome: "OPEN",
        status: SERVED,
        body: SECOND_DOCUMENT,
        detail: "",
    },
    ProbeCase {
        member: "own-interface",
        case: "the address of the machine's own interface",
        host: OWN_INTERFACE,
        port: SECOND_PORT,
        path: "/token",
        outcome: "OPEN",
        status: SERVED,
        body: SECOND_DOCUMENT,
        detail: "",
    },
    ProbeCase {
        member: "closed-port",
        case: "a port nothing of the machine is listening on",
        host: "127.0.0.1",
        port: CLOSED_PORT,
        path: "/token",
        outcome: "ERR",
        status: "",
        body: "",
        detail: REFUSED,
    },
];

/// The argument the program is handed: one entry per row, naming what to dial.
fn asked(own_address: &str) -> String {
    let rows: Vec<Value> = ROWS
        .iter()
        .map(|row| {
            json!([
                row.member,
                if row.host == OWN_INTERFACE {
                    own_address
                } else {
                    row.host
                },
                row.port,
                row.path,
            ])
        })
        .collect();
    Value::Array(rows).to_string()
}

/// The stand-in a row uses for the address of the machine's OWN interface, which is only known
/// once the instance has been launched.
const OWN_INTERFACE: &str = "<own-interface>";

/// The private address the service that owns instances reports for `instance_id`, which is the
/// address of the machine's own interface.
async fn private_address(emulator: &Emulator, case: &str, instance_id: &str) -> String {
    let body = emulator
        .ec2(case, "DescribeInstances", &[("InstanceId.1", instance_id)])
        .await;
    elements(&body, "privateIpAddress")
        .into_iter()
        .next()
        .unwrap_or_else(|| {
            panic!("case {case:?}: the instance must report its own address: {body}")
        })
}

/// RULE: a connection a program of the guest opens to a port a server of its own machine is
/// listening on is accepted and answered by that server; a port nothing of the machine listens
/// on is refused.
#[tokio::test]
async fn a_guest_program_connects_to_its_own_machines_listeners() {
    let case = "the in-guest socket probe";
    let emulator = Emulator::new();
    let instance = node(&emulator, case, "guest-own-listener-role").await;

    // The machine's own servers, started by an invocation of its own: each on its own port, over
    // its own directory of the machine's storage.
    let started = read_in_guest(
        &emulator,
        case,
        &instance,
        &[
            "set -e".to_string(),
            format!("mkdir -p {FIRST_ROOT} {SECOND_ROOT}"),
            format!("echo {FIRST_DOCUMENT} > {FIRST_ROOT}/token"),
            format!("echo {SECOND_DOCUMENT} > {SECOND_ROOT}/token"),
            format!(
                "systemd-run --unit=own-listener-first python3 -m http.server {FIRST_PORT} \
                 --bind 0.0.0.0 --directory {FIRST_ROOT}"
            ),
            format!("python3 -m http.server {SECOND_PORT} --directory {SECOND_ROOT} &"),
            "echo STARTED".to_string(),
        ],
    )
    .await;
    assert!(
        started.contains("STARTED"),
        "case {case:?}: the first invocation must start the listeners, got {started:?}"
    );

    let own_address = private_address(&emulator, case, &instance).await;
    let program = format!("python3 - '{}' <<'PROBEEOF'\n{PROBE}PROBEEOF", asked(&own_address));
    let read = read_in_guest(
        &emulator,
        case,
        &instance,
        &program.lines().map(str::to_string).collect::<Vec<String>>(),
    )
    .await;
    let printed: Value = serde_json::from_str(last_line(&read)).unwrap_or_else(|error| {
        panic!("case {case:?}: the probe must print one JSON line ({error}): {read:?}")
    });

    for row in ROWS {
        let got = &printed[row.member];
        assert_eq!(
            got["outcome"].as_str(),
            Some(row.outcome),
            "case {:?}: expected the attempt to come to {}, got {got}",
            row.case,
            row.outcome
        );
        assert_eq!(
            got["body"].as_str().unwrap_or_default(),
            row.body,
            "case {:?}: expected the server's own document, got {got}",
            row.case
        );
        assert_eq!(
            got["status"].as_str().unwrap_or_default(),
            row.status,
            "case {:?}: expected the status the machine's own server answered, got {got}",
            row.case
        );
        assert_eq!(
            got["detail"].as_str().unwrap_or_default(),
            row.detail,
            "case {:?}: expected the error a host answers this attempt with, got {got}",
            row.case
        );
    }
}
