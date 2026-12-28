// SPDX-License-Identifier: CC0-1.0

//! What a cluster that is still being PROVISIONED answers, and what it answers
//! once it serves: the two sides of the window `CreateCluster` opens, end to end
//! over the awsQuery wire.
//!
//! The RULE under test: **a cluster is admitted in the transitional status its
//! creation publishes and reaches the serving status only once the clock owes the
//! transition, so a read taken inside that window reports the transitional status
//! and a control-plane call that is legal only from a serving cluster is refused
//! there with the code and sentence Amazon Redshift answers — while a gate that
//! precedes the cluster-state check answers the same on both sides of the
//! window.** A window no call is served from inside is indistinguishable from no
//! window at all: every read then finds the cluster serving and every refusal the
//! transitional status earns becomes dead code.
//!
//! The table spans what the rule generalises over: WHICH call probes the window
//! (a read of the cluster, a pause of its compute, a registration of its
//! namespace, a request for an IAM Identity Center token), WHICH class the answer
//! falls in (served with the status the call reports, or refused with a code and a
//! fixed sentence) and WHICH side of the window it is taken on — each row is
//! driven on BOTH sides, so no row can pass by refusing or serving everything.
//! The sequence test then drives the whole run of calls a client makes in one
//! window against one cluster, as the operation order a client uses puts them.
//!
//! Each row runs on its OWN cluster in its own emulator, with the clock STOPPED,
//! so the window stays open however long the host takes over the calls inside it
//! and is crossed deliberately by ADVANCING the clock across the span rather than
//! by waiting for it. Nothing here sleeps, and nothing depends on how fast the
//! host runs.
//!
//! The harness is shared with [`crate::cluster_lifecycle`], which owns it;
//! [`crate::transient_states_outlive_the_next_call`] is the same rule on the
//! emulator's ordinary RUNNING clock.

use service_com_amazonaws_redshift_redshiftserviceversion20121201::state;

use crate::cluster_lifecycle::{assert_refusal, Answer, Emulator};

/// The consumer account a namespace registration names: the twelve-digit account
/// identifier form the member takes.
const CONSUMER: &str = "111122223333";

/// The sentence a pause of a cluster that is not serving is refused with.
///
/// Written out here independently of the handler, because the text is entirely
/// fixed — it takes nothing from the request, naming neither the cluster nor the
/// state it is in — so the whole sentence is the requirement.
const PAUSE_NEEDS_AN_ACTIVE_CLUSTER: &str = "You can only pause an ACTIVE Cluster";

/// The sentence a namespace registration of a cluster that cannot serve one is
/// refused with — fixed text as well.
const REGISTRATION_UNSUPPORTED: &str = "This cluster version doesn't support Register Namespace \
                                        operation. Please upgrade to the latest cluster version.";

/// The sentence a caller whose credentials carry no embedded IAM Identity Center
/// identity is refused with — fixed text as well.
const NOT_AN_IDENTITY_CENTER_CALLER: &str = "Request rejected: Not an IDC user acting";

/// What one probe of the window has to answer.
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

/// One row: the call a client makes against a cluster, and what it answers on
/// each side of the provisioning window.
struct Probe {
    /// What the row is, for every assertion message.
    case: &'static str,
    /// The cluster this row acts on — its own, so no row observes another's
    /// state.
    cluster: &'static str,
    /// The awsQuery action the probe calls.
    action: &'static str,
    /// The parameters it carries, built around the row's cluster.
    params: fn(&str) -> Vec<(String, String)>,
    /// What it answers while the cluster is still being provisioned.
    while_creating: Outcome,
    /// What it answers once the cluster serves.
    once_available: Outcome,
}

/// The parameters of a call that names nothing but the cluster.
fn cluster_only(cluster: &str) -> Vec<(String, String)> {
    vec![("ClusterIdentifier".to_string(), cluster.to_string())]
}

/// The parameters of a namespace registration of a provisioned cluster: the
/// modelled union's provisioned arm, as an SDK sends it.
fn namespace_registration(cluster: &str) -> Vec<(String, String)> {
    vec![
        (
            "NamespaceIdentifier.ProvisionedIdentifier.ClusterIdentifier".to_string(),
            cluster.to_string(),
        ),
        (
            "ConsumerIdentifiers.member.1".to_string(),
            CONSUMER.to_string(),
        ),
    ]
}

/// The parameters of a token request scoped to the one cluster: `ClusterIds`
/// travels as its member's own element name (`xmlName` `ClusterIdentifier`).
fn token_scope(cluster: &str) -> Vec<(String, String)> {
    vec![(
        "ClusterIds.ClusterIdentifier.1".to_string(),
        cluster.to_string(),
    )]
}

/// The rows, each with its own cluster.
fn probes() -> Vec<Probe> {
    vec![
        // A READ of the cluster reports the status it is in on each side: the
        // transitional one inside the window, the serving one after it. The
        // status vocabulary is `Cluster$ClusterStatus`
        // (`smithy_query(query="doc", shape="Cluster", member="ClusterStatus")`).
        Probe {
            case: "a read of the cluster",
            cluster: "window-read",
            action: "DescribeClusters",
            params: cluster_only,
            while_creating: Outcome::Served {
                member: "ClusterStatus",
                value: state::STATUS_CREATING,
            },
            once_available: Outcome::Served {
                member: "ClusterStatus",
                value: state::STATUS_AVAILABLE,
            },
        },
        // A PAUSE is legal only from a serving cluster: refused inside the
        // window with the modelled `InvalidClusterStateFault` (awsQuery code
        // `InvalidClusterState`, httpError 400), accepted after it and reported
        // in the status of its own.
        Probe {
            case: "a pause of the cluster's compute",
            cluster: "window-pause",
            action: "PauseCluster",
            params: cluster_only,
            while_creating: Outcome::Refused {
                code: "InvalidClusterState",
                message: PAUSE_NEEDS_AN_ACTIVE_CLUSTER,
            },
            once_available: Outcome::Served {
                member: "ClusterStatus",
                value: state::STATUS_PAUSING,
            },
        },
        // A namespace REGISTRATION asks for a namespace the cluster cannot offer
        // yet: refused inside the window as a parameter value this cluster
        // cannot serve, accepted after it and reported as under way.
        Probe {
            case: "a registration of the cluster's namespace",
            cluster: "window-namespace",
            action: "RegisterNamespace",
            params: namespace_registration,
            while_creating: Outcome::Refused {
                code: "InvalidParameterValue",
                message: REGISTRATION_UNSUPPORTED,
            },
            once_available: Outcome::Served {
                member: "Status",
                value: state::NAMESPACE_REGISTERING,
            },
        },
        // The IAM Identity Center token is gated on the CALLER, and that gate
        // precedes every judgement of the cluster: the same refusal on both
        // sides of the window (`UnsupportedOperationFault`, awsQuery code
        // `UnsupportedOperation`, httpError 400).
        Probe {
            case: "a request for an Identity Center auth token",
            cluster: "window-token",
            action: "GetIdentityCenterAuthToken",
            params: token_scope,
            while_creating: Outcome::Refused {
                code: "UnsupportedOperation",
                message: NOT_AN_IDENTITY_CENTER_CALLER,
            },
            once_available: Outcome::Refused {
                code: "UnsupportedOperation",
                message: NOT_AN_IDENTITY_CENTER_CALLER,
            },
        },
    ]
}

/// The `ClusterStatus` a `DescribeClusters` reports for one cluster.
async fn cluster_status(emulator: &Emulator, cluster: &str) -> Option<String> {
    emulator
        .call("DescribeClusters", &[("ClusterIdentifier", cluster)])
        .await
        .text("ClusterStatus")
}

/// Make one probe's call.
async fn call_probe(emulator: &Emulator, probe: &Probe) -> Answer {
    let params = (probe.params)(probe.cluster);
    let borrowed: Vec<(&str, &str)> = params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    emulator.call(probe.action, &borrowed).await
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

/// Create the row's cluster and assert the create itself announces the
/// transitional status on its own wire.
async fn create_creating(emulator: &Emulator, case: &str, cluster: &str) {
    let created = emulator.create_minimal(cluster).await;
    assert_eq!(
        (created.status, created.text("ClusterStatus").as_deref()),
        (200, Some(state::STATUS_CREATING)),
        "case {case}: expected the create to answer 200 with the transitional status, got {} / \
         {:?} with body {}",
        created.status,
        created.text("ClusterStatus"),
        created.body
    );
}

/// Every probe answers by the side of the window it is taken on: the read reports
/// the transitional status inside it and the serving one after it, each
/// state-gated write is refused inside it and served after it, and the gate that
/// precedes the cluster-state check answers the same on both sides.
///
/// A refusal taken inside the window is also asserted to be no WRITE: the cluster
/// is still reported in the transitional status after it, so the gate refused the
/// call rather than moving the cluster on.
#[tokio::test]
async fn every_call_answers_by_the_side_of_the_provisioning_window_it_is_taken_on() {
    for probe in probes() {
        let emulator = Emulator::new();
        // Stopped BEFORE the create, so the window the create opens stays open
        // across every call this row makes inside it.
        emulator.stop_clock();
        create_creating(&emulator, probe.case, probe.cluster).await;
        assert_eq!(
            cluster_status(&emulator, probe.cluster).await.as_deref(),
            Some(state::STATUS_CREATING),
            "case {}: expected the first read after the create to report the transitional \
             status, got {:?}",
            probe.case,
            cluster_status(&emulator, probe.cluster).await
        );

        let inside = call_probe(&emulator, &probe).await;
        assert_outcome(
            probe.case,
            "while the cluster is still being provisioned",
            &inside,
            &probe.while_creating,
        );
        if matches!(probe.while_creating, Outcome::Refused { .. }) {
            assert_eq!(
                cluster_status(&emulator, probe.cluster).await.as_deref(),
                Some(state::STATUS_CREATING),
                "case {}: expected a refused call to leave the cluster where it was, got {:?}",
                probe.case,
                cluster_status(&emulator, probe.cluster).await
            );
        }

        // The window is crossed deliberately: one advance by the span the
        // transition falls due after, with nothing sleeping for it.
        emulator.advance_clock(state::PROVISIONING_SPAN);
        assert_eq!(
            cluster_status(&emulator, probe.cluster).await.as_deref(),
            Some(state::STATUS_AVAILABLE),
            "case {}: expected the cluster to be serving once the transition fell due, got {:?}",
            probe.case,
            cluster_status(&emulator, probe.cluster).await
        );

        let after = call_probe(&emulator, &probe).await;
        assert_outcome(
            probe.case,
            "once the cluster serves",
            &after,
            &probe.once_available,
        );
    }
}

/// The whole run of calls a client makes inside ONE window, against one cluster
/// and in the order a client makes them: the window outlasts all of them, every
/// state-gated call is refused there and none of the refusals moves the cluster
/// on — and once the transition falls due the caller-gated one is refused
/// unchanged while the state-gated one is served.
#[tokio::test]
async fn one_window_serves_every_gated_call_a_client_makes_in_it() {
    let emulator = Emulator::new();
    emulator.stop_clock();
    let cluster = "window-sequence";
    create_creating(&emulator, "the sequence", cluster).await;

    // Inside the window, in the order a client issues them. Each is a fresh
    // request made straight after the last, with no wait of any kind between
    // them.
    for (case, action, params) in [
        (
            "a pause inside the window",
            "PauseCluster",
            cluster_only(cluster),
        ),
        (
            "a registration inside the window",
            "RegisterNamespace",
            namespace_registration(cluster),
        ),
        (
            "a token request inside the window",
            "GetIdentityCenterAuthToken",
            token_scope(cluster),
        ),
    ] {
        let borrowed: Vec<(&str, &str)> = params
            .iter()
            .map(|(name, value)| (name.as_str(), value.as_str()))
            .collect();
        let answer = emulator.call(action, &borrowed).await;
        assert_eq!(
            answer.status, 400,
            "case {case}: expected the call to be refused inside the window, got {} with body {}",
            answer.status, answer.body
        );
        assert_eq!(
            cluster_status(&emulator, cluster).await.as_deref(),
            Some(state::STATUS_CREATING),
            "case {case}: expected the cluster to still be reported as being provisioned, got {:?}",
            cluster_status(&emulator, cluster).await
        );
    }

    emulator.advance_clock(state::PROVISIONING_SPAN);
    assert_eq!(
        cluster_status(&emulator, cluster).await.as_deref(),
        Some(state::STATUS_AVAILABLE),
        "case the sequence: expected the cluster to be serving once the transition fell due, \
         got {:?}",
        cluster_status(&emulator, cluster).await
    );

    // The caller's credentials are judged whatever the cluster is doing, so the
    // token request is refused in exactly the same terms once the cluster serves.
    let token_params = token_scope(cluster);
    let borrowed: Vec<(&str, &str)> = token_params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let token = emulator
        .call("GetIdentityCenterAuthToken", &borrowed)
        .await;
    assert_refusal(
        "a token request once the cluster serves",
        &token,
        400,
        "UnsupportedOperation",
        NOT_AN_IDENTITY_CENTER_CALLER,
    );

    // And the state-gated call the window refused is served now, so the refusals
    // above were about the cluster's state and nothing else.
    let registration_params = namespace_registration(cluster);
    let borrowed: Vec<(&str, &str)> = registration_params
        .iter()
        .map(|(name, value)| (name.as_str(), value.as_str()))
        .collect();
    let registered = emulator.call("RegisterNamespace", &borrowed).await;
    assert_eq!(
        (registered.status, registered.text("Status").as_deref()),
        (200, Some(state::NAMESPACE_REGISTERING)),
        "case a registration once the cluster serves: expected 200 with the registration under \
         way, got {} / {:?} with body {}",
        registered.status,
        registered.text("Status"),
        registered.body
    );
}
