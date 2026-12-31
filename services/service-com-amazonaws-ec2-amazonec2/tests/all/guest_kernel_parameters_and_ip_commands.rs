// SPDX-License-Identifier: CC0-1.0

//! What a program inside one instance's guest reads and SETS of its own kernel — the tunable
//! parameters under `/proc/sys` and the commands the `ip` utility performs — driven through the
//! one seam such a program runs through
//! (`ec2::state::ComAmazonawsEc2Amazonec2State::run_in_instance_guest`) over the crate's shared
//! [`super::ec2_query`] harness.
//!
//! Two rules, each the reason a bootstrap script of a machine that is to PASS TRAFFIC ON gets
//! nowhere without it:
//!
//! RULE 1 — **a guest holds the tunable parameters its kernel publishes under `/proc/sys`, and
//! `sysctl` reads and sets them by their dotted name; a parameter a program of the boot set is
//! what every later reader of that boot sees, through the utility and through the file alike, and
//! a name the kernel has no file for is answered as the parameter it has not got.** "Enable IP
//! forwarding with a boolean flag" (`ip(7)`, `ip_forward`) is the first line of every documented
//! procedure for an instance that forwards.
//!
//! RULE 2 — **the `ip` utility performs the COMMANDS its own grammar defines for the object the
//! invocation names, and answers a word that is none of them with its own unknown-command
//! failure** — so `replace` configures an address whether or not the device already holds it
//! ("the same as add, except that if the address already exists it is replaced",
//! `ip-address(8)`), `flush` takes the configured ones off, `link set … up` is the state the
//! machine's devices are in, and a word the grammar names nothing of is NOT read as the device or
//! the address a command carries.
//!
//! The rows of each table differ along what its rule generalises over: which parameter and which
//! form of the invocation states it, and which command word and which object it is written for.

use std::time::{Duration, Instant};

use service_com_amazonaws_ec2_amazonec2 as ec2;
use smithy_server_runtime::MultiServiceRouter;

use super::ec2_query::element;
use super::instance_metric_publication::{ec2_ok, emulator, p};

/// The image every launch here names.
const AMI: &str = "ami-0123456789abcdef0";

/// The device the launch's own interface is presented as, the loopback every machine has, and a
/// name the machine has no device under.
const DEVICE: &str = "eth0";
const LOOPBACK: &str = "lo";
const NO_SUCH_DEVICE: &str = "nosuch0";

/// How long the polls below keep looking: far above the span the boot they wait for is owed in,
/// so a loaded or slow host never decides an outcome.
const POLL_DEADLINE: Duration = Duration::from_secs(90);

/// How often they look again.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The parameter every forwarding procedure sets, and the file the kernel publishes it at.
const FORWARD_PARAMETER: &str = "net.ipv4.ip_forward";
const FORWARD_PATH: &str = "/proc/sys/net/ipv4/ip_forward";

/// The machine one case of this suite runs its programs in.
struct Machine {
    router: MultiServiceRouter,
    engine: std::sync::Arc<engine::InMemoryEngine>,
    instance_id: String,
}

impl Machine {
    /// A launched instance of a VPC subnet whose guest has come up.
    async fn launched(case: &str) -> Self {
        let (router, engine) = emulator();
        let vpc_id = element(
            &ec2_ok(&router, case, "CreateVpc", &[p("CidrBlock", "10.72.0.0/16")]).await,
            "vpcId",
        )
        .expect("CreateVpc must report a VPC");
        let subnet_id = element(
            &ec2_ok(
                &router,
                case,
                "CreateSubnet",
                &[p("VpcId", &vpc_id), p("CidrBlock", "10.72.1.0/24")],
            )
            .await,
            "subnetId",
        )
        .expect("CreateSubnet must report a subnet");
        let body = ec2_ok(
            &router,
            case,
            "RunInstances",
            &[
                p("ImageId", AMI),
                p("InstanceType", "m5.large"),
                p("MinCount", "1"),
                p("MaxCount", "1"),
                p("SubnetId", &subnet_id),
            ],
        )
        .await;
        let instance_id = element(&body, "instanceId")
            .unwrap_or_else(|| panic!("case {case:?}: RunInstances must report an instance"));
        let machine = Self {
            router,
            engine,
            instance_id,
        };
        machine.until_the_guest_is_up(case).await;
        machine
    }

    /// Look again until the guest can run a program at all — the CONDITION this suite waits on,
    /// the boot being owed to the clock.
    async fn until_the_guest_is_up(&self, case: &str) {
        let deadline = Instant::now() + POLL_DEADLINE;
        loop {
            let up = {
                let state = ec2::state::service_state(&*self.engine).expect("the EC2 store");
                let mut store = state.lock();
                store.materialize_due_transitions();
                store.instance_guest_is_up(&self.instance_id)
            };
            if up {
                return;
            }
            assert!(
                Instant::now() < deadline,
                "case {case:?}: the guest of {} never came up",
                self.instance_id
            );
            tokio::time::sleep(POLL_INTERVAL).await;
        }
    }

    /// Deliver `script` to that guest as ONE script and answer the status it ended on and what it
    /// wrote on each stream.
    fn delivered(&self, case: &str, script: &str) -> (i32, Vec<String>, Vec<String>) {
        let state = ec2::state::service_state(&*self.engine).expect("the EC2 store");
        let mut store = state.lock();
        let run = store
            .run_in_instance_guest(&self.instance_id, &[script.to_string()])
            .unwrap_or_else(|| panic!("case {case:?}: the guest must run a program"));
        (run.status, run.output, run.errors)
    }
}

/// One row of the tunable-parameter table: the invocation, and what the utility answers for it.
struct ParameterCase {
    case: &'static str,
    /// The script the row sends, which is one `sysctl` invocation unless the row is about what a
    /// later reader of the same boot sees.
    script: &'static str,
    status: i32,
    output: &'static [&'static str],
    errors: &'static [&'static str],
}

/// RULE 1: the parameters a guest's kernel publishes are read and set by `sysctl`, in every form
/// the utility takes, and a name it publishes no file for is the parameter the kernel has not got.
#[tokio::test]
async fn a_guest_reads_and_sets_the_tunable_parameters_of_its_own_kernel() {
    let machine = Machine::launched("the parameter table").await;

    // Every row's source: `net.ipv4.ip_forward` and the per-interface `forwarding` are ONE flag
    // ("it also sets the forwarding flag on all interfaces", `ip(7)`), `send_redirects` is the
    // other parameter a forwarding instance's own procedure sets, and
    // `net.ipv4.ip_local_port_range` is the parameter this machine's kernel publishes that a
    // program of the guest may only read (`crate::state::GUEST_EPHEMERAL_PORT_RANGE_PATH`).
    let rows: &[ParameterCase] = &[
        ParameterCase {
            case: "the flag a machine that forwards nothing holds",
            script: "sysctl net.ipv4.ip_forward",
            status: 0,
            output: &["net.ipv4.ip_forward = 0"],
            errors: &[],
        },
        ParameterCase {
            case: "the write every forwarding procedure makes",
            script: "sysctl -w net.ipv4.ip_forward=1",
            status: 0,
            output: &["net.ipv4.ip_forward = 1"],
            errors: &[],
        },
        ParameterCase {
            case: "the value a later reader of the same boot sees",
            script: "sysctl -n net.ipv4.ip_forward",
            status: 0,
            output: &["1"],
            errors: &[],
        },
        ParameterCase {
            case: "the file the kernel publishes it at",
            script: "cat /proc/sys/net/ipv4/ip_forward",
            status: 0,
            output: &["1"],
            errors: &[],
        },
        ParameterCase {
            case: "the per-interface name of that same flag",
            script: "sysctl net.ipv4.conf.eth0.forwarding",
            status: 0,
            output: &["net.ipv4.conf.eth0.forwarding = 1"],
            errors: &[],
        },
        ParameterCase {
            case: "the flag of ONE interface, which is that interface's own",
            script: "sysctl -w net.ipv4.conf.lo.forwarding=0",
            status: 0,
            output: &["net.ipv4.conf.lo.forwarding = 0"],
            errors: &[],
        },
        ParameterCase {
            // A write of one interface's flag leaves the global one and the other interfaces
            // where they were: the fan-out runs the other way (`ip(7)`, `ip_forward`).
            case: "the global flag after one interface was turned off",
            script: "sysctl -n net.ipv4.ip_forward",
            status: 0,
            output: &["1"],
            errors: &[],
        },
        ParameterCase {
            case: "the other interface after that write",
            script: "sysctl -n net.ipv4.conf.eth0.forwarding",
            status: 0,
            output: &["1"],
            errors: &[],
        },
        ParameterCase {
            case: "an assignment written without the write option",
            script: "sysctl net.ipv4.conf.eth0.send_redirects=0",
            status: 0,
            output: &["net.ipv4.conf.eth0.send_redirects = 0"],
            errors: &[],
        },
        ParameterCase {
            case: "the per-interface parameter of another interface, which is its own",
            script: "sysctl -n net.ipv4.conf.lo.send_redirects",
            status: 0,
            output: &["1"],
            errors: &[],
        },
        ParameterCase {
            case: "a write the invocation asked to be quiet about",
            script: "sysctl -q -w net.ipv4.conf.lo.send_redirects=0",
            status: 0,
            output: &[],
            errors: &[],
        },
        ParameterCase {
            case: "the name alone",
            script: "sysctl -N net.ipv4.ip_forward",
            status: 0,
            output: &["net.ipv4.ip_forward"],
            errors: &[],
        },
        ParameterCase {
            case: "a parameter of this kernel a program of the guest may only read",
            script: "sysctl -n net.ipv4.ip_local_port_range",
            status: 0,
            output: &["32768\t60999"],
            errors: &[],
        },
        ParameterCase {
            case: "a write of that same parameter",
            script: "sysctl -w net.ipv4.ip_local_port_range=1",
            status: 255,
            output: &[],
            errors: &["sysctl: setting key \"net.ipv4.ip_local_port_range\": Read-only file system"],
        },
        ParameterCase {
            case: "a name this kernel publishes no file for",
            script: "sysctl net.ipv4.no_such_parameter",
            status: 255,
            output: &[],
            errors: &[
                "sysctl: cannot stat /proc/sys/net/ipv4/no_such_parameter: No such file or \
                 directory",
            ],
        },
        ParameterCase {
            case: "that same name with the errors about unknown keys ignored",
            script: "sysctl -e net.ipv4.no_such_parameter",
            status: 0,
            output: &[],
            errors: &[],
        },
        ParameterCase {
            case: "a value that is no number of the kernel's",
            script: "sysctl -w net.ipv4.ip_forward=yes",
            status: 255,
            output: &[],
            errors: &["sysctl: setting key \"net.ipv4.ip_forward\": Invalid argument"],
        },
        ParameterCase {
            case: "the assignments a configuration file carries",
            script: "printf '# a comment\\nnet.ipv4.ip_forward = 0\\n' > /tmp/forward.conf\n\
                     sysctl -p /tmp/forward.conf",
            status: 0,
            output: &["net.ipv4.ip_forward = 0"],
            errors: &[],
        },
        ParameterCase {
            case: "a configuration file the machine does not hold",
            script: "sysctl -p /tmp/not-there.conf",
            status: 255,
            output: &[],
            errors: &["sysctl: cannot open \"/tmp/not-there.conf\": No such file or directory"],
        },
    ];

    for row in rows {
        let (status, output, errors) = machine.delivered(row.case, row.script);
        let output: Vec<&str> = output.iter().map(String::as_str).collect();
        let errors: Vec<&str> = errors.iter().map(String::as_str).collect();
        assert_eq!(
            (status, output.as_slice(), errors.as_slice()),
            (row.status, row.output, row.errors),
            "case {:?}: expected status {} with {:?} and {:?}, got {status} with {output:?} and \
             {errors:?}",
            row.case,
            row.status,
            row.output,
            row.errors
        );
    }

    // ... and every parameter the machine publishes is in the listing of them, each with the
    // value this boot holds.
    let (status, output, errors) = machine.delivered("every parameter at once", "sysctl -a");
    assert_eq!(
        status, 0,
        "expected the listing to be answered, got {status} with {errors:?}"
    );
    assert!(
        output.contains(&"net.ipv4.ip_forward = 0".to_string())
            && output.contains(&"net.ipv4.conf.all.forwarding = 0".to_string())
            && output.contains(&"net.ipv4.conf.eth0.send_redirects = 0".to_string())
            && output.contains(&"net.ipv4.conf.lo.forwarding = 0".to_string()),
        "expected the machine's own parameters with the values this boot holds, got {output:?}"
    );
}

/// RULE 1, the half about the BOOT: a parameter a program set is one the machine holds until it
/// comes up again — "changes made using `sysctl` are not persistent across reboots" — so the
/// value a guest reads after a restart is the one its kernel starts it at.
#[tokio::test]
async fn a_parameter_a_program_set_does_not_survive_the_machines_next_boot() {
    let case = "the restart";
    let machine = Machine::launched(case).await;
    let (status, _output, errors) = machine.delivered(case, "sysctl -q -w net.ipv4.ip_forward=1");
    assert_eq!(
        status, 0,
        "case {case:?}: the write must be performed, got {status} with {errors:?}"
    );
    let (_status, output, _errors) = machine.delivered(case, &format!("cat {FORWARD_PATH}"));
    assert_eq!(
        output,
        vec!["1".to_string()],
        "case {case:?}: the machine must hold what the write set, got {output:?}"
    );

    ec2_ok(
        &machine.router,
        case,
        "RebootInstances",
        &[p("InstanceId.1", &machine.instance_id)],
    )
    .await;

    // The CONDITION the restart owes: the machine has come up again, which is when its kernel
    // holds the parameter at the value it starts it at.
    let deadline = Instant::now() + POLL_DEADLINE;
    loop {
        {
            let state = ec2::state::service_state(&*machine.engine).expect("the EC2 store");
            let mut store = state.lock();
            store.materialize_due_transitions();
        }
        let (_status, output, _errors) = machine.delivered(case, &format!("sysctl -n {FORWARD_PARAMETER}"));
        if output == vec!["0".to_string()] {
            return;
        }
        assert!(
            Instant::now() < deadline,
            "case {case:?}: expected the restarted machine to hold the kernel's own value for \
             {FORWARD_PARAMETER}, it holds {output:?}"
        );
        tokio::time::sleep(POLL_INTERVAL).await;
    }
}

/// One row of the command-word table: the invocation, and what `ip` answers for it.
struct CommandCase {
    case: &'static str,
    command: String,
    status: i32,
    errors: Vec<String>,
}

/// RULE 2: `ip` performs the command words of the object's own grammar, and a word that is none
/// of them is its own unknown-command failure rather than an operand.
#[tokio::test]
async fn the_ip_utility_performs_its_own_command_words_and_refuses_the_words_it_has_none_of() {
    let case = "the command-word table";
    let machine = Machine::launched(case).await;
    // The address this machine's own interface holds, which a `replace` of is a change the kernel
    // has already made.
    let interfaces = ec2_ok(
        &machine.router,
        case,
        "DescribeNetworkInterfaces",
        &[
            p("Filter.1.Name", "attachment.instance-id"),
            p("Filter.1.Value.1", &machine.instance_id),
        ],
    )
    .await;
    let primary = element(&interfaces, "privateIpAddress")
        .unwrap_or_else(|| panic!("case {case:?}: the API must report a private address"));

    let rows: Vec<CommandCase> = vec![
        CommandCase {
            case: "a replace of an address the device does not hold",
            command: format!("ip addr replace 192.0.2.10/32 dev {LOOPBACK}"),
            status: 0,
            errors: Vec::new(),
        },
        CommandCase {
            // The whole point of the form: it is performed again over an address that is there.
            case: "the same replace a second time",
            command: format!("ip addr replace 192.0.2.10/32 dev {LOOPBACK}"),
            status: 0,
            errors: Vec::new(),
        },
        CommandCase {
            case: "an add of that same address, which the kernel refuses",
            command: format!("ip addr add 192.0.2.10/32 dev {LOOPBACK}"),
            status: 2,
            errors: vec!["RTNETLINK answers: File exists".to_string()],
        },
        CommandCase {
            case: "the other spelling of a replace",
            command: format!("ip addr change 192.0.2.11/32 dev {LOOPBACK}"),
            status: 0,
            errors: Vec::new(),
        },
        CommandCase {
            case: "a replace of the address the interface itself holds",
            command: format!("ip addr replace {primary}/24 dev {DEVICE}"),
            status: 0,
            errors: Vec::new(),
        },
        CommandCase {
            case: "a replace naming a device the machine has not got",
            command: format!("ip addr replace 192.0.2.12/32 dev {NO_SUCH_DEVICE}"),
            status: 1,
            errors: vec![format!("Cannot find device \"{NO_SUCH_DEVICE}\"")],
        },
        CommandCase {
            case: "the state the machine's devices are already in",
            command: format!("ip link set {LOOPBACK} up"),
            status: 0,
            errors: Vec::new(),
        },
        CommandCase {
            case: "that same state named with the device keyword",
            command: format!("ip link set dev {DEVICE} up"),
            status: 0,
            errors: Vec::new(),
        },
        CommandCase {
            case: "a link state asked of a device the machine has not got",
            command: format!("ip link set {NO_SUCH_DEVICE} up"),
            status: 1,
            errors: vec![format!("Cannot find device \"{NO_SUCH_DEVICE}\"")],
        },
        CommandCase {
            case: "the link object's command word written for the address object",
            command: format!("ip addr set {LOOPBACK} up"),
            status: 1,
            errors: vec!["Command \"set\" is unknown, try \"ip address help\".".to_string()],
        },
        CommandCase {
            case: "a word the address grammar names no command of",
            command: "ip addr frobnicate".to_string(),
            status: 1,
            errors: vec![
                "Command \"frobnicate\" is unknown, try \"ip address help\".".to_string(),
            ],
        },
        CommandCase {
            case: "a device name written where a command word belongs",
            command: format!("ip addr {LOOPBACK}"),
            status: 1,
            errors: vec![format!(
                "Command \"{LOOPBACK}\" is unknown, try \"ip address help\"."
            )],
        },
        CommandCase {
            case: "the same word written for the link object",
            command: "ip link frobnicate".to_string(),
            status: 1,
            errors: vec!["Command \"frobnicate\" is unknown, try \"ip link help\".".to_string()],
        },
        CommandCase {
            case: "and for the route object",
            command: "ip route frobnicate".to_string(),
            status: 1,
            errors: vec!["Command \"frobnicate\" is unknown, try \"ip route help\".".to_string()],
        },
    ];

    for row in &rows {
        let (status, output, errors) = machine.delivered(row.case, &row.command);
        assert_eq!(
            (status, errors.clone()),
            (row.status, row.errors.clone()),
            "case {:?}: expected status {} with {:?}, got {status} with {errors:?} and output \
             {output:?}",
            row.case,
            row.status,
            row.errors
        );
    }

    // What those commands LEFT on the device: the two addresses the replaces configured, beside
    // the loopback's own — which is what makes the replace a change rather than a report.
    let (status, output, errors) = machine.delivered(
        "what the replaces configured",
        &format!("ip -o -4 addr show dev {LOOPBACK}"),
    );
    assert_eq!(
        (status, inet_addresses(&output)),
        (
            0,
            vec![
                "127.0.0.1".to_string(),
                "192.0.2.10".to_string(),
                "192.0.2.11".to_string(),
            ]
        ),
        "expected the device to hold what the replaces configured, got {output:?} ({errors:?})"
    );

    // ... and a flush takes the configured ones off again, leaving the loopback's own.
    let (status, _output, errors) =
        machine.delivered("a flush", &format!("ip addr flush dev {LOOPBACK}"));
    assert_eq!(
        (status, errors.as_slice()),
        (0, [].as_slice()),
        "expected the flush to be performed, got {status}"
    );
    let (_status, output, _errors) = machine.delivered(
        "what the flush left",
        &format!("ip -o -4 addr show dev {LOOPBACK}"),
    );
    assert_eq!(
        inet_addresses(&output),
        vec!["127.0.0.1".to_string()],
        "expected the flush to leave the loopback's own address alone, got {output:?}"
    );

    // ... and a flush of a device the machine has not got is that utility's own argument failure.
    let (status, _output, errors) = machine.delivered(
        "a flush of a device the machine has not got",
        &format!("ip addr flush dev {NO_SUCH_DEVICE}"),
    );
    assert_eq!(
        (status, errors),
        (1, vec![format!("Cannot find device \"{NO_SUCH_DEVICE}\"")]),
        "expected the utility's own argument failure for a device the machine has not got"
    );
}

/// The addresses the `ip -o -4 addr show` lines of `output` report: the word after each `inet`,
/// without the prefix length.
fn inet_addresses(output: &[String]) -> Vec<String> {
    output
        .iter()
        .filter_map(|line| {
            let written = line
                .split_whitespace()
                .skip_while(|word| *word != "inet")
                .nth(1)?;
            written.split('/').next().map(str::to_string)
        })
        .collect()
}
