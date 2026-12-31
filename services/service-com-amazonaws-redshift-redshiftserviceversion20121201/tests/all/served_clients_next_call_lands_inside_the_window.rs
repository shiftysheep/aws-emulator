// SPDX-License-Identifier: CC0-1.0

//! The window a cluster's bring-up opens is still open for the call a client of
//! the SERVED emulator makes straight after the create — with nothing done to the
//! emulator's clock, because a client cannot do anything to it.
//!
//! The RULE under test: **a resource this service announces in a non-terminal
//! status keeps reporting that status, and keeps refusing the calls that status
//! gates, for a window the NEXT request a client issues is still served from
//! inside — so the span a clock-owed transition falls due after is longer than the
//! round trip of that request.** A span shorter than that round trip is
//! indistinguishable from no span at all: every read a client takes finds the
//! resource already settled, and every refusal the transitional status earns is
//! unreachable for anyone driving the emulator over the wire, however carefully
//! the handler checks for it.
//!
//! The sibling suites that stop the clock ([`crate::transient_states_outlive_the_next_call`],
//! [`crate::provisioning_window_state_gates`]) pin what each side of the window
//! answers; this one pins that the window is THERE for a client that can only make
//! requests, which is the half a stopped clock cannot show. Nothing here stops,
//! advances or waits on that clock; the wait on the far side is on the CONDITION
//! (the harness's poll loop, under its generous deadline), so a loaded host only
//! costs a row more polls.
//!
//! The rows span what the rule generalises over: WHICH call a client makes next (a
//! read of the cluster, turning audit logging on, turning it off, suspending the
//! cluster's compute), WHICH class the answer falls in (served with the status the
//! call reports, or refused with a code and a fixed sentence) and — for the
//! logging rows — WHICH destination the change names. Every row is driven on both
//! sides of the window, so no row can pass by refusing or serving everything.
//!
//! The harness is shared with [`crate::cluster_lifecycle`], which owns it.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{all_text, assert_refusal, Answer, Emulator};

/// The sentence `EnableLogging` refuses a cluster that is not serving with,
/// spelled out here rather than read off the crate under test, so a row cannot
/// pass by restating whatever the handler happened to build. The text is entirely
/// fixed: it names the configuration change that cannot be made and asks the
/// caller back for it.
const ENABLE_REFUSAL: &str = "Logging cannot be enabled at this time. Please try again later.";

/// The sentence `DisableLogging` refuses such a cluster with. See
/// [`ENABLE_REFUSAL`].
const DISABLE_REFUSAL: &str = "Logging cannot be disabled at this time. Please try again later.";

/// The sentence a pause of a cluster that is not serving is refused with — fixed
/// text as well.
const PAUSE_REFUSAL: &str = "You can only pause an ACTIVE Cluster";

/// What one call made inside the window — or past it — has to answer.
enum Outcome {
    /// The call is SERVED, and reports this value in this element.
    Served {
        member: &'static str,
        value: &'static str,
    },
    /// The call is REFUSED with HTTP 400, this awsQuery `Code` and this whole
    /// `Message`.
    Refused {
        code: &'static str,
        message: &'static str,
    },
}

/// One row: the call a client makes straight after the create, and what it
/// answers on each side of the window that create opened.
struct Probe {
    /// What the row is, for every assertion message.
    case: &'static str,
    /// The cluster this row acts on — its own, so no row observes another's
    /// state.
    cluster: &'static str,
    /// The awsQuery action the row calls.
    action: &'static str,
    /// What it carries beside the cluster identifier.
    extra: Vec<(&'static str, &'static str)>,
    /// What it answers while the cluster is still being provisioned.
    inside: Outcome,
    /// What it answers once the cluster serves.
    once_serving: Outcome,
}

/// The rows, each with its own cluster.
///
/// The destination types are the published vocabulary's
/// (`smithy_query(query="shape", shape="LogDestinationType")`: `s3`, `cloudwatch`
/// and `s3table`), and the log types are the ones a delivery to each of them
/// exports (`smithy_query(query="doc", shape="EnableLoggingMessage",
/// member="LogExports")`).
fn probes() -> Vec<Probe> {
    vec![
        Probe {
            case: "a read of the cluster",
            cluster: "next-call-read",
            action: "DescribeClusters",
            extra: Vec::new(),
            inside: Outcome::Served {
                member: "ClusterStatus",
                value: state::STATUS_CREATING,
            },
            once_serving: Outcome::Served {
                member: "ClusterStatus",
                value: state::STATUS_AVAILABLE,
            },
        },
        Probe {
            case: "turning audit logging on, delivered to CloudWatch Logs",
            cluster: "next-call-enable-cloudwatch",
            action: "EnableLogging",
            extra: vec![
                ("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH),
                ("LogExports.member.1", "connectionlog"),
            ],
            inside: Outcome::Refused {
                code: "InvalidClusterState",
                message: ENABLE_REFUSAL,
            },
            once_serving: Outcome::Served {
                member: "LoggingEnabled",
                value: "true",
            },
        },
        Probe {
            case: "turning audit logging on, system tables published to S3 Tables",
            cluster: "next-call-enable-s3table",
            action: "EnableLogging",
            extra: vec![
                ("LogDestinationType", state::LOG_DESTINATION_S3_TABLE),
                ("LogExports.member.1", "all"),
            ],
            inside: Outcome::Refused {
                code: "InvalidClusterState",
                message: ENABLE_REFUSAL,
            },
            once_serving: Outcome::Served {
                member: "LoggingEnabled",
                value: "true",
            },
        },
        Probe {
            case: "turning audit logging off",
            cluster: "next-call-disable",
            action: "DisableLogging",
            extra: Vec::new(),
            inside: Outcome::Refused {
                code: "InvalidClusterState",
                message: DISABLE_REFUSAL,
            },
            once_serving: Outcome::Served {
                member: "LoggingEnabled",
                value: "false",
            },
        },
        Probe {
            case: "suspending the cluster's compute",
            cluster: "next-call-pause",
            action: "PauseCluster",
            extra: Vec::new(),
            inside: Outcome::Refused {
                code: "InvalidClusterState",
                message: PAUSE_REFUSAL,
            },
            once_serving: Outcome::Served {
                member: "ClusterStatus",
                value: state::STATUS_PAUSING,
            },
        },
    ]
}

/// Make one row's call against its cluster.
async fn call_probe(emulator: &Emulator, probe: &Probe) -> Answer {
    let mut params: Vec<(&str, &str)> = vec![("ClusterIdentifier", probe.cluster)];
    params.extend(probe.extra.iter().copied());
    emulator.call(probe.action, &params).await
}

/// Assert one answer against what the row expects of it on this side of the
/// window.
fn assert_outcome(case: &str, side: &str, answer: &Answer, outcome: &Outcome) {
    match outcome {
        Outcome::Served { member, value } => assert_eq!(
            (answer.status, answer.text(member).as_deref()),
            (200, Some(*value)),
            "case {case}, {side}: expected 200 with {member}={value:?}, got {} / {:?} with body {}",
            answer.status,
            answer.text(member),
            answer.body
        ),
        Outcome::Refused { code, message } => {
            assert_refusal(&format!("{case}, {side}"), answer, 400, code, message)
        }
    }
}

/// Whether a cluster's audit logging is on, as `DescribeLoggingStatus` reports
/// it.
async fn logging_enabled(emulator: &Emulator, cluster: &str) -> Option<String> {
    emulator
        .call("DescribeLoggingStatus", &[("ClusterIdentifier", cluster)])
        .await
        .text("LoggingEnabled")
}

/// Every row's call — the very next request after the create, with no wait of any
/// kind between them and nothing done to the emulator's clock — is served from
/// INSIDE the window the create opened, and the same call past the window answers
/// the other side of the row.
#[tokio::test]
async fn the_call_a_client_makes_straight_after_the_create_lands_inside_the_window() {
    let emulator = Emulator::new();

    for probe in probes() {
        let created = emulator.create_minimal(probe.cluster).await;
        assert_eq!(
            (created.status, created.text("ClusterStatus").as_deref()),
            (200, Some(state::STATUS_CREATING)),
            "case {}: expected the create to answer 200 with the transitional status, got {} / \
             {:?} with body {}",
            probe.case,
            created.status,
            created.text("ClusterStatus"),
            created.body
        );

        // The PROBE: the next request, issued straight after the create.
        let inside = call_probe(&emulator, &probe).await;
        assert_outcome(
            probe.case,
            "while the cluster is still being provisioned",
            &inside,
            &probe.inside,
        );
        if matches!(probe.inside, Outcome::Refused { .. }) {
            // A refusal is no write: the cluster is still being provisioned
            // after one, so the gate refused the call rather than moving the
            // cluster on — and the audit logging the refused change would have
            // configured is still off.
            let after = emulator
                .call("DescribeClusters", &[("ClusterIdentifier", probe.cluster)])
                .await;
            assert_eq!(
                after.text("ClusterStatus").as_deref(),
                Some(state::STATUS_CREATING),
                "case {}: expected a refused call to leave the cluster where it was, got {:?}",
                probe.case,
                after.text("ClusterStatus")
            );
            let logging = logging_enabled(&emulator, probe.cluster).await;
            assert_eq!(
                logging.as_deref(),
                Some("false"),
                "case {}: expected a refused call to leave the cluster's logging off, got \
                 {logging:?}",
                probe.case
            );
        }

        // The far side is reached by READS alone — a client of the served
        // emulator can do nothing else — and the loop waits for the condition,
        // never for a fixed time.
        emulator
            .poll_until(
                probe.case,
                "DescribeClusters",
                &[("ClusterIdentifier", probe.cluster)],
                |answer| answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE),
            )
            .await;

        let serving = call_probe(&emulator, &probe).await;
        assert_outcome(
            probe.case,
            "once the cluster serves",
            &serving,
            &probe.once_serving,
        );
    }
}

/// The audit-logging sequence a client drives end to end, with the clock left
/// alone: the change asked for straight after the create is refused and leaves
/// logging off, and the IDENTICAL change once the cluster serves is taken and
/// reads back through `DescribeLoggingStatus` as what it asked for.
///
/// The round trip is the point of the second half: the configuration a client
/// reads back is the one it asked for, so the accepted call wrote the record the
/// reader reports rather than answering out of the request.
#[tokio::test]
async fn a_logging_change_refused_inside_the_window_is_taken_once_the_cluster_serves() {
    let emulator = Emulator::new();
    let cluster = "next-call-logging-sequence";
    let created = emulator.create_minimal(cluster).await;
    assert_eq!(
        created.status, 200,
        "case create the cluster: expected 200, got {} with body {}",
        created.status, created.body
    );

    let change: Vec<(&str, &str)> = vec![
        ("ClusterIdentifier", cluster),
        ("LogDestinationType", state::LOG_DESTINATION_CLOUDWATCH),
        ("LogExports.member.1", "connectionlog"),
        ("LogExports.member.2", "userlog"),
    ];

    let refused = emulator.call("EnableLogging", &change).await;
    assert_refusal(
        "the change asked for straight after the create",
        &refused,
        400,
        "InvalidClusterState",
        ENABLE_REFUSAL,
    );
    let logging = logging_enabled(&emulator, cluster).await;
    assert_eq!(
        logging.as_deref(),
        Some("false"),
        "case the refused change: expected the cluster's logging still off, got {logging:?}"
    );

    emulator
        .poll_until(
            "the cluster coming up",
            "DescribeClusters",
            &[("ClusterIdentifier", cluster)],
            |answer| answer.text("ClusterStatus").as_deref() == Some(state::STATUS_AVAILABLE),
        )
        .await;

    let accepted = emulator.call("EnableLogging", &change).await;
    assert_eq!(
        (accepted.status, accepted.text("LoggingEnabled").as_deref()),
        (200, Some("true")),
        "case the identical change once the cluster serves: expected 200 with logging on, got {} \
         / {:?} with body {}",
        accepted.status,
        accepted.text("LoggingEnabled"),
        accepted.body
    );

    // Read back through the reporting operation: the destination and the log
    // types a client reads are the ones it asked for.
    let reported = emulator
        .call("DescribeLoggingStatus", &[("ClusterIdentifier", cluster)])
        .await;
    assert_eq!(
        (
            reported.status,
            reported.text("LoggingEnabled").as_deref(),
            reported.text("LogDestinationType").as_deref()
        ),
        (
            200,
            Some("true"),
            Some(state::LOG_DESTINATION_CLOUDWATCH)
        ),
        "case the logging status read back: expected 200 with logging on to CloudWatch Logs, got \
         {} / {:?} / {:?} with body {}",
        reported.status,
        reported.text("LoggingEnabled"),
        reported.text("LogDestinationType"),
        reported.body
    );
    assert_eq!(
        all_text(&reported.body, "member"),
        vec!["connectionlog".to_string(), "userlog".to_string()],
        "case the logging status read back: expected the log types the change asked for, got {:?} \
         with body {}",
        all_text(&reported.body, "member"),
        reported.body
    );
}
