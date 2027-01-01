// SPDX-License-Identifier: CC0-1.0

//! What a client POLLING an open signal wait sees — end to end over the awsQuery wire.
//!
//! RULE under test: **reading a resource held at a signal wait never opens that wait. A client
//! probes its own gate — one read after another, each of which materialises whatever the
//! stack's clock already owes — and every one of those reads reports the gated resource
//! `CREATE_IN_PROGRESS` and the stack's create in flight, with NO `CREATE_COMPLETE` ever
//! recorded for that resource in the stack's event history, for a resource of ANY type, however
//! many gates the template declares and however many of the signals a gate asked for have
//! arrived so far — until the LAST of them does.** CloudFormation "doesn't proceed with a stack
//! creation or update until resources receive the required number of signals or the timeout
//! period is exceeded" (`SignalResource`), and a read is not a signal.
//!
//! Why it matters: the whole `cfn-signal` bootstrap pattern is a host that polls its own gate
//! until it is open and then signals it. A gate that opened because somebody LOOKED would report
//! a stack complete while nothing had reported itself ready — and a resource whose owning
//! service already holds it, an `AWS::EC2::Instance` under a `CreationPolicy` among them, is
//! exactly the case where "the service has it" is easy to mistake for "the gate is open".
//!
//! The rows differ along what the rule generalises over: which resource TYPE is gated (a wait
//! condition, and an `AWS::EC2::Instance` whose instance Amazon EC2 really creates and reports
//! while the gate still holds), which declaration asks for the wait, how many signals it asks
//! for (one, and two — so a gate still SHORT of its count is probed after a signal has already
//! arrived), and how many independent gates one create opens.
//!
//! Each row is probed `PROBES` times over at three points: as the wait opened, with the wait
//! moved deep into the span it asked for (`held_signal_waits::age_the_wait`, the same clock move
//! `unsignalled_gate_hold.rs` uses), and once every signal but the last has arrived. Nothing
//! here sleeps: the settled read at the end polls for the condition.
//!
//! Where this sits beside its siblings: `unsignalled_gate_hold.rs` reads a held gate at a LADDER
//! of ages inside the span it asked for and past it, and pins what the far bound does;
//! `independent_gate_ready_set.rs` pins what is NOT reported while a gate holds. What is pinned
//! HERE is that the reads THEMSELVES change nothing, however many of them a client takes and
//! however far through its signals the gate is.

use std::time::Duration;

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};

use crate::harness::{create_stack, router_with_engine, settled_stack, xml_text, REGION};
use crate::held_signal_waits::age_the_wait;
use crate::independent_gate_ready_set::{resource_status_of, signal, stack_status_of};
use crate::stack_lifecycle::resource_event_statuses;

/// How many successive reads one probe takes of each gate: enough that a wait opened by a read
/// — or by the n-th read — would be caught rather than squeezed between two observations.
const PROBES: usize = 24;

/// How far into the span each row's gates asked for the second probe reads: well past anything a
/// stack operation's own clock owes, and well inside the ten minutes the declarations ask for,
/// so the gate is still the only thing holding the create.
const DEEP_INTO_THE_WAIT: Duration = Duration::from_secs(60);

/// One gated resource: its logical id and the unique ids of the hosts that signal it — as many
/// as the declaration's `Count` asks for.
type Gate = (&'static str, &'static [&'static str]);

/// One row: a template whose gates wait on nothing yet, and the gates it declares.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    gates: &'static [Gate],
}

/// One gate a `CreationPolicy`'s `ResourceSignal` opens on a wait condition.
const ONE_GATE: &str = r#"{"Resources":{
    "Gate":{"Type":"AWS::CloudFormation::WaitCondition",
      "CreationPolicy":{"ResourceSignal":{"Count":1,"Timeout":"PT10M"}}}}}"#;

/// A gate that asks for TWO signals, declared by the wait condition's own properties: one
/// signal leaves it short, which is what the probe after a partial signal reads.
const TWO_SIGNAL_GATE: &str = r#"{"Resources":{
    "Handle":{"Type":"AWS::CloudFormation::WaitConditionHandle"},
    "Gate":{"Type":"AWS::CloudFormation::WaitCondition",
      "Properties":{"Handle":{"Ref":"Handle"},"Timeout":"600","Count":2}}}}"#;

/// A gate on a resource of ANOTHER type: the instance Amazon EC2 really creates and reports,
/// held at the `CreationPolicy` its own host signals.
const INSTANCE_GATE: &str = r#"{"Resources":{
    "Host":{"Type":"AWS::EC2::Instance",
      "Properties":{"ImageId":"ami-00000000000000001","InstanceType":"t3.micro"},
      "CreationPolicy":{"ResourceSignal":{"Count":1,"Timeout":"PT10M"}}}}}"#;

/// Two mutually independent gates, so a probe of one cannot be what opens the other.
const TWO_GATES: &str = r#"{"Resources":{
    "GateA":{"Type":"AWS::CloudFormation::WaitCondition",
      "CreationPolicy":{"ResourceSignal":{"Count":1,"Timeout":"PT10M"}}},
    "GateB":{"Type":"AWS::CloudFormation::WaitCondition",
      "Properties":{"Handle":{"Ref":"HandleB"},"Timeout":"600","Count":1}},
    "HandleB":{"Type":"AWS::CloudFormation::WaitConditionHandle"}}}"#;

const ROWS: &[Row] = &[
    Row {
        case: "one gate a CreationPolicy's ResourceSignal opens",
        stack: "probe-one-gate",
        template: ONE_GATE,
        gates: &[("Gate", &["probe-host"])],
    },
    Row {
        case: "a gate that asks for two signals, probed while one has arrived",
        stack: "probe-two-signals",
        template: TWO_SIGNAL_GATE,
        gates: &[("Gate", &["probe-host-first", "probe-host-second"])],
    },
    Row {
        case: "an EC2 instance Amazon EC2 already holds, gated by its CreationPolicy",
        stack: "probe-instance-gate",
        template: INSTANCE_GATE,
        gates: &[("Host", &["probe-instance-host"])],
    },
    Row {
        case: "two independent gates, one per declaration form",
        stack: "probe-two-gates",
        template: TWO_GATES,
        gates: &[
            ("GateA", &["probe-host-a"]),
            ("GateB", &["probe-host-b"]),
        ],
    },
];

/// Take `PROBES` successive reads of every gate of a row, and of the stack, holding each one to
/// the in-flight statuses the open wait owes — and the stack's event HISTORY to carrying no
/// completion for a gated resource at all, so a completion recorded and then moved on from
/// cannot pass as a read that saw nothing.
///
/// `at` says WHERE in the wait the probe was taken, so a failure names the read that saw the
/// gate open as well as the row.
async fn probe(router: &smithy_server_runtime::MultiServiceRouter, row: &Row, at: &str) {
    let case = row.case;
    for read in 1..=PROBES {
        for (logical_id, _) in row.gates {
            let reported = resource_status_of(case, router, row.stack, logical_id).await;
            assert_eq!(
                reported,
                resource_status::CREATE_IN_PROGRESS,
                "case {case:?}: read {read} of {PROBES} {at} reported {logical_id} \
                 {reported:?}, so a read opened the wait it is held at"
            );
        }
        let reported = stack_status_of(case, router, row.stack).await;
        assert_eq!(
            reported,
            status::CREATE_IN_PROGRESS,
            "case {case:?}: read {read} of {PROBES} {at} reported the stack {reported:?}, so a \
             read settled a create its gates hold open"
        );
    }
    for (logical_id, _) in row.gates {
        let recorded = resource_event_statuses(router, case, row.stack, logical_id).await;
        assert!(
            !recorded.iter().any(|status| status == resource_status::CREATE_COMPLETE),
            "case {case:?}: {logical_id} recorded {recorded:?} {at}, so a completion was \
             written for a resource still held at its wait"
        );
    }
}

#[tokio::test]
async fn a_probed_signal_wait_reports_no_completion_before_its_signals() {
    for row in ROWS {
        let case = row.case;
        let (router, engine) = router_with_engine();
        let (http_status, created) = create_stack(&router, row.stack, row.template, &[]).await;
        assert_eq!(
            http_status, 200,
            "case {case:?}: expected CreateStack to succeed, got {http_status} {created}"
        );

        probe(&router, row, "as the wait opened").await;
        // The same reads taken deep inside the span the declarations asked for: the wait is
        // moved back rather than waited out, so what the probe sees is the stack at that instant
        // of the wait.
        age_the_wait(&engine, row.stack, DEEP_INTO_THE_WAIT);
        probe(&router, row, "deep into the wait").await;

        // Every signal but the LAST one a gate asked for: a gate short of its `Count` is still
        // held, so the same probe must read the same thing.
        let mut partly_signalled = false;
        for (logical_id, signals) in row.gates {
            let (_, earlier) = signals
                .split_last()
                .expect("a row states the signals its gate asked for");
            for unique_id in earlier {
                let (http_status, signalled) =
                    signal(&router, row.stack, logical_id, unique_id).await;
                assert_eq!(
                    http_status, 200,
                    "case {case:?}: expected the signal {unique_id} for {logical_id} to be \
                     accepted, got {http_status} {signalled}"
                );
                partly_signalled = true;
            }
        }
        if partly_signalled {
            probe(&router, row, "with a gate short of the signals it asked for").await;
        }

        // ...and the LAST signal of each gate does open it, so what the probe established is
        // that reads change nothing rather than that nothing ever completes.
        for (logical_id, signals) in row.gates {
            let last = signals.last().expect("a row states at least one signal");
            let (http_status, signalled) = signal(&router, row.stack, logical_id, last).await;
            assert_eq!(
                http_status, 200,
                "case {case:?}: expected the signal {last} for {logical_id} to be accepted, got \
                 {http_status} {signalled}"
            );
        }
        let settled = settled_stack(case, &router, REGION, row.stack).await;
        assert_eq!(
            xml_text(&settled, "StackStatus").as_deref(),
            Some(status::CREATE_COMPLETE),
            "case {case:?}: expected the signalled create to complete, got {settled}"
        );
        for (logical_id, _) in row.gates {
            let reported = resource_status_of(case, &router, row.stack, logical_id).await;
            assert_eq!(
                reported,
                resource_status::CREATE_COMPLETE,
                "case {case:?}: expected the signalled {logical_id} to be created, got \
                 {reported:?}"
            );
        }
    }
}
