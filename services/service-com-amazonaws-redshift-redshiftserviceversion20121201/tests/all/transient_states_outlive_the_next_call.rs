// SPDX-License-Identifier: CC0-1.0

//! A transient status this service announces is still reported to the call a
//! client makes STRAIGHT AFTERWARDS.
//!
//! The RULE under test: **a resource this service admits in a non-terminal status
//! keeps reporting that status for an observable window after the call that
//! announced it — a window the next request a client issues is still served from
//! inside — so an asynchronous call is distinguishable from a no-op, and the
//! state refusals Amazon Redshift raises from those in-flight states are reachable
//! rather than dead code.**
//!
//! Every call a client makes straight after an announcing one is served from
//! inside that window — the READ that reports the resource as well as the WRITE
//! the state gate refuses — because nothing in this service sleeps a transition
//! out on the client's behalf: the due instant is stored and the client polls,
//! exactly as it does against Amazon Redshift.
//!
//! The window is held open by the clock it is measured against rather than by the
//! host being slow enough: the emulator's clock is STOPPED before any work starts,
//! so every due instant below stays in the future however long the host takes over
//! the calls inside the window, and it is ADVANCED by the span when a row is ready
//! to cross it. Nothing here sleeps for a span or measures elapsed time, and the
//! probe is still the very next request after the announcing one, exactly as a
//! client issues it.
//!
//! The rows span what the rule generalises over: WHICH resource carries the
//! transient status (a cluster, a snapshot of one, a zero-ETL integration), WHICH
//! call announces it (a create, a registration, a modify-resize, a classic
//! resize, a delete) and WHAT the probe is — the state gate that must still
//! refuse, or the read that must still report the transient status.
//!
//! The harness is shared with [`crate::cluster_lifecycle`], which owns it.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{assert_refusal, Answer, Emulator, REGION};

/// The consumer account a namespace registration row registers its namespace to:
/// the twelve-digit account identifier form the member takes.
const CONSUMER: &str = "111122223333";

/// What the call made straight after the announcing one has to answer.
enum Expected {
    /// A READ taken inside the window: the resource is still reported in the
    /// transient status the announcing call answered.
    ReportsTransient {
        /// The element the resource reports its status in.
        member: &'static str,
        /// The transient status that element has to carry.
        status: &'static str,
    },
    /// A GATE: the call is refused, with this HTTP status, awsQuery `Code` and
    /// whole `Message`.
    Refused {
        http: u16,
        code: &'static str,
        message: String,
    },
}

/// One row: the cluster it acts on, the call that announces the transition and
/// the probe a client makes next.
struct Row {
    /// What the row is, for every assertion message.
    case: &'static str,
    /// The cluster this row acts on — its own, so no row observes another's
    /// state.
    cluster: &'static str,
    /// Extra `CreateCluster` parameters beside the ones every create carries.
    created: Vec<(&'static str, &'static str)>,
    /// Whether the row waits the CREATE out first, because the window it is
    /// about is the announcing call's own rather than the create's.
    serving_first: bool,
    /// The call that announces the transition, or `None` when the create itself
    /// announces it.
    announce: Option<(&'static str, Vec<(&'static str, &'static str)>)>,
    /// The call a client makes straight afterwards.
    probe: (&'static str, Vec<(&'static str, &'static str)>),
    /// Whether the probe carries the cluster's CURRENT database revision as its
    /// `RevisionTarget` — the one value that earns the already-on-latest refusal
    /// when the busy-state gate is not evaluated first.
    probe_current_revision: bool,
    /// What the probe has to answer.
    expected: Expected,
}

/// The namespace identifier of a provisioned cluster, as the awsQuery form
/// carries the modelled union's provisioned arm.
fn provisioned_namespace(cluster: &str) -> Vec<(&'static str, &str)> {
    vec![
        (
            "NamespaceIdentifier.ProvisionedIdentifier.ClusterIdentifier",
            cluster,
        ),
        ("ConsumerIdentifiers.member.1", CONSUMER),
    ]
}

/// The revision the cluster RUNS, read back through the operation whose answer a
/// `RevisionTarget` is taken from ("you can retrieve this value from the response
/// to the DescribeClusterDbRevisions request").
async fn current_revision(emulator: &Emulator, case: &str, cluster: &str) -> String {
    let published = emulator
        .call("DescribeClusterDbRevisions", &[("ClusterIdentifier", cluster)])
        .await;
    assert_eq!(
        published.status, 200,
        "case {case}: expected DescribeClusterDbRevisions 200, got {} with body {}",
        published.status, published.body
    );
    published.text("CurrentDatabaseRevision").unwrap_or_else(|| {
        panic!("case {case}: expected the revision {cluster} runs, got body {}", published.body)
    })
}

/// The rows, each with its own cluster.
fn rows() -> Vec<Row> {
    vec![
        Row {
            case: "a cluster still being provisioned",
            cluster: "transient-created",
            created: Vec::new(),
            serving_first: false,
            announce: None,
            probe: (
                "DescribeClusters",
                vec![("ClusterIdentifier", "transient-created")],
            ),
            probe_current_revision: false,
            expected: Expected::ReportsTransient {
                member: "ClusterStatus",
                status: state::STATUS_CREATING,
            },
        },
        Row {
            case: "a pause of a cluster still being provisioned",
            cluster: "transient-pause",
            created: Vec::new(),
            serving_first: false,
            announce: None,
            probe: (
                "PauseCluster",
                vec![("ClusterIdentifier", "transient-pause")],
            ),
            probe_current_revision: false,
            expected: Expected::Refused {
                http: 400,
                code: "InvalidClusterState",
                message: state::PAUSE_REQUIRES_ACTIVE_CLUSTER.to_string(),
            },
        },
        Row {
            case: "a snapshot still being taken",
            cluster: "transient-snapshot-source",
            created: Vec::new(),
            serving_first: true,
            announce: Some((
                "CreateClusterSnapshot",
                vec![
                    ("SnapshotIdentifier", "transient-snapshot"),
                    ("ClusterIdentifier", "transient-snapshot-source"),
                ],
            )),
            probe: (
                "DescribeClusterSnapshots",
                vec![("SnapshotIdentifier", "transient-snapshot")],
            ),
            probe_current_revision: false,
            expected: Expected::ReportsTransient {
                member: "Status",
                status: state::STATUS_CREATING,
            },
        },
        Row {
            case: "a namespace release while a registration applies",
            cluster: "transient-namespace",
            created: Vec::new(),
            serving_first: true,
            announce: Some((
                "RegisterNamespace",
                provisioned_namespace("transient-namespace"),
            )),
            probe: (
                "DeregisterNamespace",
                provisioned_namespace("transient-namespace"),
            ),
            probe_current_revision: false,
            expected: Expected::Refused {
                http: 400,
                code: "InvalidClusterState",
                message: "Cluster transient-namespace is not in available state.".to_string(),
            },
        },
        Row {
            case: "a revision upgrade while a resize applies",
            cluster: "transient-revision",
            created: vec![("ClusterType", "multi-node"), ("NumberOfNodes", "2")],
            serving_first: true,
            announce: Some((
                "ModifyCluster",
                vec![
                    ("ClusterIdentifier", "transient-revision"),
                    ("NodeType", "ra3.4xlarge"),
                ],
            )),
            probe: (
                "ModifyClusterDbRevision",
                vec![("ClusterIdentifier", "transient-revision")],
            ),
            probe_current_revision: true,
            expected: Expected::Refused {
                http: 400,
                code: "InvalidClusterState",
                message: state::DB_REVISION_MODIFY_REQUIRES_AVAILABLE_CLUSTER.to_string(),
            },
        },
        Row {
            case: "a cancel of a classic resize that is still running",
            cluster: "transient-resize",
            created: vec![("ClusterType", "multi-node"), ("NumberOfNodes", "2")],
            serving_first: true,
            announce: Some((
                "ResizeCluster",
                vec![
                    ("ClusterIdentifier", "transient-resize"),
                    ("Classic", "true"),
                    ("NodeType", "ra3.4xlarge"),
                    ("NumberOfNodes", "3"),
                ],
            )),
            probe: (
                "CancelResize",
                vec![("ClusterIdentifier", "transient-resize")],
            ),
            probe_current_revision: false,
            expected: Expected::Refused {
                http: 400,
                code: "UnsupportedOperation",
                message: state::CLASSIC_RESIZE_CANNOT_BE_CANCELLED.to_string(),
            },
        },
    ]
}

/// Create the row's cluster with the members a create cannot leave out, plus
/// whatever shape the row asks for.
async fn create(emulator: &Emulator, row: &Row) -> Answer {
    let mut params: Vec<(&str, &str)> = vec![
        ("ClusterIdentifier", row.cluster),
        ("NodeType", "ra3.xlplus"),
        ("MasterUsername", "adminuser"),
        ("MasterUserPassword", "Probe-Passw0rd"),
    ];
    params.extend(row.created.iter().copied());
    let created = emulator.call("CreateCluster", &params).await;
    assert_eq!(
        created.status, 200,
        "case {}: expected CreateCluster 200, got {} with body {}",
        row.case, created.status, created.body
    );
    created
}

/// Assert `answer` against what the row expects of its probe.
fn assert_probe(row: &Row, answer: &Answer) {
    match &row.expected {
        Expected::ReportsTransient { member, status } => {
            assert_eq!(answer.status, 200, "case {}: expected the read served, got {} with body {}", row.case, answer.status, answer.body);
            assert_eq!(
                answer.text(member).as_deref(),
                Some(*status),
                "case {}: expected the read taken inside the window to report \
                 {member}={status}, got {:?} with body {}",
                row.case,
                answer.text(member),
                answer.body
            );
        }
        Expected::Refused {
            http,
            code,
            message,
        } => assert_refusal(row.case, answer, *http, code, message),
    }
}

/// Every row's probe — the request issued straight after the announcing call —
/// is served from INSIDE the window the announcing call opened.
#[tokio::test]
async fn the_next_call_sees_the_work_in_flight() {
    let emulator = Emulator::new();
    // Stopped BEFORE any work starts, so every due instant below is this clock's
    // and the window stays open however long the host takes over the probe.
    emulator.stop_clock();

    for row in rows() {
        let created = create(&emulator, &row).await;
        if row.announce.is_none() {
            // The create itself is the announcing call, and it answers the
            // transient status on its own wire.
            assert_eq!(
                created.text("ClusterStatus").as_deref(),
                Some(state::STATUS_CREATING),
                "case {}: expected CreateCluster to answer the transient status, got {:?}",
                row.case,
                created.text("ClusterStatus")
            );
        }
        if row.serving_first {
            // The window this row is about is the ANNOUNCING call's, so the
            // create's own is crossed first — by advancing the clock it is
            // measured against, never by waiting for it.
            emulator.advance_clock(state::PROVISIONING_SPAN);
            let serving = emulator
                .call("DescribeClusters", &[("ClusterIdentifier", row.cluster)])
                .await;
            assert_eq!(
                serving.text("ClusterStatus").as_deref(),
                Some(state::STATUS_AVAILABLE),
                "case {}: expected the cluster to be serving before the row's own call, got \
                 {:?} with body {}",
                row.case,
                serving.text("ClusterStatus"),
                serving.body
            );
        }

        // The revision target is read BEFORE the announcing call, so the probe
        // carries the revision the cluster runs rather than one invented here.
        let revision = if row.probe_current_revision {
            Some(current_revision(&emulator, row.case, row.cluster).await)
        } else {
            None
        };

        if let Some((action, params)) = &row.announce {
            let announced = emulator.call(action, &params.clone()).await;
            assert_eq!(
                announced.status, 200,
                "case {}: expected {action} 200, got {} with body {}",
                row.case, announced.status, announced.body
            );
        }

        // The PROBE: the very next request, with no wait of any kind between it
        // and the announcing call above.
        let (action, params) = &row.probe;
        let mut probe_params: Vec<(&str, &str)> = params.clone();
        if let Some(revision) = revision.as_deref() {
            probe_params.push(("RevisionTarget", revision));
        }
        let answered = emulator.call(action, &probe_params).await;
        assert_probe(&row, &answered);
    }
}

/// How many times in a row a client's burst repeats its probe inside one window.
///
/// A client does not make ONE call after an asynchronous one: it polls, so the
/// window has to outlast the whole run of calls it makes, not just the first.
/// Each of these is a fresh request issued straight after the last, with no wait
/// of any kind between them.
const BURST: usize = 4;

/// Every row again, this time with the probe repeated as a client's own poll
/// loop repeats it: the window the announcing call opened outlasts the WHOLE
/// burst, and the advance across the span is what closes it.
///
/// This is the half of the rule a single probe cannot show: a client does not
/// make one call after an asynchronous one, it polls, so every round of the burst
/// has to answer what the single probe answered — and then the resource settles
/// when the CLOCK crosses the due instant, not because it was asked repeatedly.
///
/// The window is held open by the stopped clock and crossed by one advance, so
/// nothing here sleeps for a span or depends on how fast the host runs.
#[tokio::test]
async fn the_window_outlasts_a_whole_burst_of_calls_and_the_clock_closes_it() {
    let emulator = Emulator::new();
    emulator.stop_clock();

    for row in rows() {
        create(&emulator, &row).await;
        if row.serving_first {
            emulator.advance_clock(state::PROVISIONING_SPAN);
            let serving = emulator
                .call("DescribeClusters", &[("ClusterIdentifier", row.cluster)])
                .await;
            assert_eq!(
                serving.text("ClusterStatus").as_deref(),
                Some(state::STATUS_AVAILABLE),
                "case {}: expected the cluster to be serving before the row's own call, got \
                 {:?} with body {}",
                row.case,
                serving.text("ClusterStatus"),
                serving.body
            );
        }

        let revision = if row.probe_current_revision {
            Some(current_revision(&emulator, row.case, row.cluster).await)
        } else {
            None
        };

        if let Some((action, params)) = &row.announce {
            let announced = emulator.call(action, &params.clone()).await;
            assert_eq!(
                announced.status, 200,
                "case {}: expected {action} 200, got {} with body {}",
                row.case, announced.status, announced.body
            );
        }

        // The BURST: the probe repeated as a client repeats it, every round of
        // it served from inside the one window the announcing call opened.
        let (action, params) = &row.probe;
        let mut probe_params: Vec<(&str, &str)> = params.clone();
        if let Some(revision) = revision.as_deref() {
            probe_params.push(("RevisionTarget", revision));
        }
        for _round in 1..=BURST {
            let answered = emulator.call(action, &probe_params).await;
            assert_probe(&row, &answered);
        }

        // And the window closes when the CLOCK crosses the due instant, not
        // because the resource was asked about: one advance across the span, and
        // the resource the row's window belongs to reports the settled status —
        // the row's own probe where that probe is a read, and the cluster the
        // busy state is reported on where it is a gate.
        let (settle_action, settle_params, settle_member) = match &row.expected {
            Expected::ReportsTransient { member, .. } => (*action, params.clone(), *member),
            Expected::Refused { .. } => (
                "DescribeClusters",
                vec![("ClusterIdentifier", row.cluster)],
                "ClusterStatus",
            ),
        };
        emulator.advance_clock(state::PROVISIONING_SPAN);
        let settled = emulator.call(settle_action, &settle_params).await;
        assert_eq!(
            settled.text(settle_member).as_deref(),
            Some(state::STATUS_AVAILABLE),
            "case {}: expected the read past the due instant to report {settle_member}={}, got \
             {:?} with body {}",
            row.case,
            state::STATUS_AVAILABLE,
            settled.text(settle_member),
            settled.body
        );
    }
}

/// A zero-ETL integration carries the same rule: the delete of one its target
/// warehouse has not finished taking is refused by the call made straight after
/// the create, and an integration a delete accepted stays readable in the status
/// the delete put it in for the read a client takes next.
///
/// The spans are crossed by advancing this emulator's clock rather than by
/// waiting, so each window stays open for exactly the calls the case makes inside
/// it.
#[tokio::test]
async fn an_integration_is_gated_and_then_readable_while_its_delete_drains() {
    let emulator = Emulator::new();
    emulator.stop_clock();
    let cluster = "transient-integration-target";
    let created = emulator.create_minimal(cluster).await;
    assert_eq!(
        created.status, 200,
        "case seed the target cluster: expected 200, got {} with body {}",
        created.status, created.body
    );
    let namespace = created
        .text("ClusterNamespaceArn")
        .expect("case seed the target cluster: the cluster reports its namespace ARN");
    emulator.advance_clock(state::PROVISIONING_SPAN);
    let serving = emulator
        .call("DescribeClusters", &[("ClusterIdentifier", cluster)])
        .await;
    assert_eq!(
        serving.text("ClusterStatus").as_deref(),
        Some(state::STATUS_AVAILABLE),
        "case seed the target cluster: expected it serving past its span, got {:?} with body {}",
        serving.text("ClusterStatus"),
        serving.body
    );
    // The data warehouse is what AUTHORIZES an integration into it; the grant is
    // its own rule (see [`crate::zero_etl_integration_authorization`]).
    crate::zero_etl_integration_targets::authorize_target(
        &emulator,
        "seed the target's resource policy",
        &namespace,
    )
    .await;

    let name = "transient-integration";
    let arn = state::integration_arn(name, REGION);
    let integration = emulator
        .call(
            "CreateIntegration",
            &[
                ("IntegrationName", name),
                ("SourceArn", "arn:aws:s3:::transient-landing-zone"),
                ("TargetArn", namespace.as_str()),
            ],
        )
        .await;
    assert_eq!(
        (integration.status, integration.text("Status").as_deref()),
        (200, Some(state::INTEGRATION_STATUS_CREATING)),
        "case create the integration: expected 200 and the transient status, got {} with body {}",
        integration.status,
        integration.body
    );

    // The very next call: a delete of an integration whose target warehouse has
    // not finished taking it is refused, so a client cannot destroy it
    // mid-provision.
    let refused = emulator
        .call("DeleteIntegration", &[("IntegrationArn", arn.as_str())])
        .await;
    assert_refusal(
        "a delete while the integration is still being created",
        &refused,
        400,
        "IntegrationConflictOperationFault",
        state::INTEGRATION_DELETE_TARGET_NOT_ACTIVE,
    );

    // Once the create has settled the delete is accepted, and the record stays
    // readable in the status the delete put it in for the read a client takes
    // next — the documented way to watch a delete drain.
    emulator.advance_clock(state::PROVISIONING_SPAN);
    let active = emulator
        .call("DescribeIntegrations", &[("IntegrationArn", arn.as_str())])
        .await;
    assert_eq!(
        active.text("Status").as_deref(),
        Some(state::INTEGRATION_STATUS_ACTIVE),
        "case the integration becoming active: expected {} past its span, got {:?} with body {}",
        state::INTEGRATION_STATUS_ACTIVE,
        active.text("Status"),
        active.body
    );
    let deleted = emulator
        .call("DeleteIntegration", &[("IntegrationArn", arn.as_str())])
        .await;
    assert_eq!(
        (deleted.status, deleted.text("Status").as_deref()),
        (200, Some(state::INTEGRATION_STATUS_DELETING)),
        "case delete the integration: expected 200 and the deleting status, got {} with body {}",
        deleted.status,
        deleted.body
    );
    let during = emulator
        .call("DescribeIntegrations", &[("IntegrationArn", arn.as_str())])
        .await;
    assert_eq!(
        (during.status, during.text("Status").as_deref()),
        (200, Some(state::INTEGRATION_STATUS_DELETING)),
        "case read the integration while its delete drains: expected 200 and the deleting status, \
         got {} with body {}",
        during.status,
        during.body
    );
}
