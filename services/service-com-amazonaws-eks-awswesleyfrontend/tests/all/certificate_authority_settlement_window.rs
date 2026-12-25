// SPDX-License-Identifier: CC0-1.0

//! WHEN each stage of a certificate-authority rotation falls due: the instants the
//! accepting call records, and what a client that polls from the moment its write is
//! accepted therefore observes.
//!
//! RULE under test: **every asynchronous stage of the certificate-authority lifecycle —
//! a cluster's own `CREATING` -> `ACTIVE` move, the `Update` a
//! `CreateCertificateAuthority` returns together with the appended CA's trust
//! distribution, and the `Update` a `DeleteCertificateAuthority` on a `NOT_USED` CA
//! returns together with that CA leaving the trust bundle — is owed by the CLOCK at an
//! instant the accepting call RECORDS, strictly after the record it is about was created
//! (so the transient status is observable to a caller reading inside the span) and no
//! later than ONE settlement window after it
//! ([`OWED_MOVE_SETTLEMENT_WINDOW`], the longest span this service owes any record). A
//! stage therefore needs no second write and no prompting: whichever read runs after that
//! instant materialises it, so a client that polls the stage it just started reaches the
//! terminal value by looking again — the update `Successful`, the distribution `COMPLETE`,
//! the deleted id out of `ListCertificateAuthorities` and its read refused 404
//! `ResourceNotFoundException`.**
//!
//! Both halves matter to a client and neither implies the other: a stage owed at or before
//! its record's creation has no observable transient state (every precondition that exists
//! BECAUSE the resource is still settling becomes unreachable), while a stage owed further
//! out than the settlement window makes a rotation — which crosses four of these stages —
//! cost a polling client more of its session than the window it allots the whole flow.
//! Amazon EKS publishes these as the statuses a client polls on: "This is an asynchronous
//! operation that returns an update object"; "Amazon EKS then distributes the successor CA
//! to the Amazon Web Services managed components in your cluster; you can track this
//! through the CA's distributionStatus" (`CreateCertificateAuthority`).
//!
//! The due instants are read from the STORE and compared against the record's own
//! `createdAt`, never against the test's clock: what is asserted is the instant the
//! service recorded, so the suite says the same thing on a fast host and on a loaded one.
//! Every terminal value is then reached by LOOKING AGAIN ([`crate::wire::read_until`]),
//! never by waiting a span out.
//!
//! The rows differ along what the rule generalises over: the ROUND of rotation the stage
//! sits in (the first rotation of a fresh cluster, and a second one on a cluster that
//! already carries the updates of the first), whether the append and the delete carry an
//! idempotency token, and the Region the flow is driven in. The contrasting refusal half —
//! the signer that cannot be deleted — is
//! `tests/all/certificate_authority_delete_positive_control.rs`; this suite is about WHEN
//! each accepted stage falls due.
//!
//! The wire harness and every request builder are the ones the suites beside this file
//! already own, so no suite grows a second client.

use std::sync::Arc;
use std::time::SystemTime;

use service_com_amazonaws_eks_awswesleyfrontend::state::{
    ComAmazonawsEksAwswesleyfrontendState, OWED_MOVE_SETTLEMENT_WINDOW,
};

use crate::certificate_authority::{
    append_authority, create_cluster, describe_authority, describe_cluster, describe_update,
    str_member,
};
use crate::certificate_authority_deletion::delete_authority;
use crate::certificate_authority_listing::{list_authorities_in, listed_ids};
use crate::wire::{emulator_with_engine, error_code, read_until};

/// One stage of the flow as the STORE holds it: the instant the record the stage is about
/// was created at, and the instant the clock owes that stage its terminal value at.
///
/// Reachable from the sibling suites of this test binary, so a suite that holds another of
/// this service's owed moves against the same window reads it the same way rather than
/// through a copy ([`crate::deploy_stages_are_owed_inside_one_window`]).
#[derive(Debug)]
pub(crate) struct Owed {
    pub(crate) created_at: SystemTime,
    pub(crate) due: Option<SystemTime>,
}

/// Assert the two halves of the rule on one stage: the move is owed STRICTLY AFTER the
/// record it is about was created, and no later than one settlement window after it.
///
/// Reachable from the sibling suites for the same reason [`Owed`] is: the rule is ONE
/// rule, so a second copy of its assertion is a second place it can drift.
pub(crate) fn assert_owed_promptly(case: &str, stage: &str, owed: &Owed) {
    let Some(due) = owed.due else {
        panic!("case {case:?}: {stage} must record the instant its move falls due, got {owed:?}");
    };
    assert!(
        due > owed.created_at,
        "case {case:?}: {stage} must leave its transient status observable, so it cannot be \
         owed at or before the instant its record was created: due {due:?}, created {:?}",
        owed.created_at
    );
    let ceiling = owed.created_at + OWED_MOVE_SETTLEMENT_WINDOW;
    assert!(
        due <= ceiling,
        "case {case:?}: {stage} must fall due inside one settlement window \
         ({OWED_MOVE_SETTLEMENT_WINDOW:?}) of the call that accepted it: due {due:?}, which is \
         past {ceiling:?}"
    );
}

/// The stage a cluster's `CREATING` -> `ACTIVE` move is, as the store holds it.
///
/// Reachable from the sibling suites for the same reason [`Owed`] is.
pub(crate) fn cluster_activation(engine: &Arc<engine::InMemoryEngine>, region: &str, cluster: &str) -> Owed {
    let store = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let guard = store.lock();
    let record = guard
        .clusters
        .get(&(region.to_string(), cluster.to_string()))
        .unwrap_or_else(|| panic!("the cluster {cluster:?} must be in the store"));
    Owed {
        created_at: record.created_at,
        due: record.active_at,
    }
}

/// The stage one asynchronous `Update` of a cluster is, as the store holds it.
fn update_completion(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    cluster: &str,
    update_id: &str,
) -> Owed {
    let store = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let guard = store.lock();
    let record = guard
        .clusters
        .get(&(region.to_string(), cluster.to_string()))
        .unwrap_or_else(|| panic!("the cluster {cluster:?} must be in the store"));
    let update = record
        .updates
        .get(update_id)
        .unwrap_or_else(|| panic!("the update {update_id:?} must be on {cluster:?}"));
    Owed {
        created_at: update.created_at,
        due: update.succeeds_at,
    }
}

/// The stage one certificate authority's trust distribution is, as the store holds it.
fn authority_distribution(
    engine: &Arc<engine::InMemoryEngine>,
    region: &str,
    cluster: &str,
    authority_id: &str,
) -> Owed {
    let store = engine.state::<ComAmazonawsEksAwswesleyfrontendState>();
    let mut guard = store.lock();
    let record = guard
        .clusters
        .get_mut(&(region.to_string(), cluster.to_string()))
        .unwrap_or_else(|| panic!("the cluster {cluster:?} must be in the store"));
    let authority = record
        .certificate_authority_mut(authority_id)
        .unwrap_or_else(|| panic!("the certificate authority {authority_id:?} must be stored"));
    Owed {
        created_at: authority.created_at,
        due: authority.distribution_complete_at,
    }
}

/// One rotation round driven on a cluster: append a successor, then delete it.
struct Round {
    label: &'static str,
    /// The `clientRequestToken` of the append, and `None` for a call that carries none.
    append_token: Option<&'static str>,
    /// The `clientRequestToken` of the delete.
    delete_token: Option<&'static str>,
}

/// One row: the cluster the rounds run on, the Region it is created in, and the rounds.
struct Row {
    case: &'static str,
    region: &'static str,
    cluster: &'static str,
    rounds: &'static [Round],
}

/// A cluster holds its signer plus at most one successor
/// (`MAX_CERTIFICATE_AUTHORITIES_PER_CLUSTER`), so a round appends ONE successor and
/// deletes it before the next round appends another.
const ROWS: &[Row] = &[
    Row {
        case: "two rotations of one cluster, the first without idempotency tokens",
        region: "us-west-2",
        cluster: "ca-window-rotations",
        rounds: &[
            Round {
                label: "the first rotation of a fresh cluster",
                append_token: None,
                delete_token: None,
            },
            Round {
                label: "a second rotation, on a cluster that already carries two updates",
                append_token: Some("tok-window-append-2"),
                delete_token: None,
            },
        ],
    },
    Row {
        case: "a rotation in another Region, both calls carrying a token",
        region: "eu-central-1",
        cluster: "ca-window-other-region",
        rounds: &[Round {
            label: "the only rotation of this cluster",
            append_token: Some("tok-window-append-eu"),
            delete_token: Some("tok-window-delete-eu"),
        }],
    },
];

#[tokio::test]
async fn every_stage_of_a_certificate_authority_rotation_falls_due_inside_one_window() {
    let (router, engine) = emulator_with_engine();

    for row in ROWS {
        let (case, region, cluster) = (row.case, row.region, row.cluster);

        // STAGE ONE: the cluster's own activation. The create answers the transient
        // status, and the instant the clock owes `ACTIVE` at is recorded with it.
        let created = create_cluster(&router, region, cluster).await;
        assert_eq!(
            created.status, 200,
            "case {case:?}: CreateCluster expected 200, got {created:?}"
        );
        assert_eq!(
            created.body["cluster"]["status"],
            serde_json::json!("CREATING"),
            "case {case:?}: a new cluster is answered CREATING, got {created:?}"
        );
        assert_owed_promptly(
            case,
            "the cluster's CREATING -> ACTIVE move",
            &cluster_activation(&engine, region, cluster),
        );
        let active = read_until(
            case,
            "the cluster to reach ACTIVE",
            || describe_cluster(&router, region, cluster),
            |answer| answer.body["cluster"]["status"] == serde_json::json!("ACTIVE"),
        )
        .await;
        assert_eq!(
            active.body["cluster"]["status"],
            serde_json::json!("ACTIVE"),
            "case {case:?}: the cluster settles ACTIVE by looking again, got {active:?}"
        );
        let signer = str_member(
            case,
            "cluster.certificateAuthority.active.id",
            &active.body["cluster"]["certificateAuthority"]["active"]["id"],
        );

        for round in row.rounds {
            let case = &format!("{case} / {}", round.label);

            // STAGE TWO: the append. One update tracks it, and the appended CA's trust
            // distribution is owed at an instant recorded on the CA itself.
            let appended = append_authority(&router, region, cluster, round.append_token).await;
            assert_eq!(
                appended.status, 200,
                "case {case:?}: CreateCertificateAuthority expected 200, got {appended:?}"
            );
            let successor = str_member(
                case,
                "certificateAuthority.id",
                &appended.body["certificateAuthority"]["id"],
            );
            assert_eq!(
                (
                    appended.body["certificateAuthority"]["signingStatus"].clone(),
                    appended.body["certificateAuthority"]["distributionStatus"].clone(),
                    appended.body["update"]["status"].clone(),
                    appended.body["update"]["type"].clone(),
                ),
                (
                    serde_json::json!("NOT_USED"),
                    serde_json::json!("IN_PROGRESS"),
                    serde_json::json!("InProgress"),
                    serde_json::json!("CertificateAuthorityUpdate"),
                ),
                "case {case:?}: an appended successor starts NOT_USED behind an in-flight \
                 certificate-authority update, got {appended:?}"
            );
            let append_update = str_member(case, "update.id", &appended.body["update"]["id"]);
            assert_owed_promptly(
                case,
                "the append's CertificateAuthorityUpdate",
                &update_completion(&engine, region, cluster, &append_update),
            );
            assert_owed_promptly(
                case,
                "the appended CA's trust distribution",
                &authority_distribution(&engine, region, cluster, &successor),
            );
            let settled = read_until(
                case,
                "the append's update to reach a terminal status",
                || describe_update(&router, region, cluster, &append_update),
                |answer| answer.body["update"]["status"] == serde_json::json!("Successful"),
            )
            .await;
            assert_eq!(
                settled.body["update"]["status"],
                serde_json::json!("Successful"),
                "case {case:?}: the append's update settles Successful, got {settled:?}"
            );
            let distributed = read_until(
                case,
                "the appended CA's trust distribution to complete",
                || describe_authority(&router, region, cluster, &successor),
                |answer| {
                    answer.body["certificateAuthority"]["distributionStatus"]
                        == serde_json::json!("COMPLETE")
                },
            )
            .await;
            assert_eq!(
                (
                    distributed.body["certificateAuthority"]["signingStatus"].clone(),
                    distributed.body["certificateAuthority"]["distributionStatus"].clone(),
                ),
                (
                    serde_json::json!("NOT_USED"),
                    serde_json::json!("COMPLETE"),
                ),
                "case {case:?}: the distribution completes without the successor starting to \
                 sign, got {distributed:?}"
            );

            // STAGE THREE: the delete of that NOT_USED successor. Its own update tracks
            // the removal, and the CA leaves the trust bundle when that update completes.
            let deleted =
                delete_authority(&router, region, cluster, &successor, round.delete_token).await;
            assert_eq!(
                deleted.status, 200,
                "case {case:?}: the NOT_USED successor takes the delete, got {deleted:?}"
            );
            let delete_update = str_member(case, "update.id", &deleted.body["update"]["id"]);
            assert_ne!(
                delete_update, append_update,
                "case {case:?}: the delete starts an update of its own, got {deleted:?}"
            );
            assert_owed_promptly(
                case,
                "the delete's CertificateAuthorityUpdate",
                &update_completion(&engine, region, cluster, &delete_update),
            );
            let completed = read_until(
                case,
                "the delete's update to reach a terminal status",
                || describe_update(&router, region, cluster, &delete_update),
                |answer| answer.body["update"]["status"] == serde_json::json!("Successful"),
            )
            .await;
            assert_eq!(
                completed.body["update"]["status"],
                serde_json::json!("Successful"),
                "case {case:?}: the delete's update settles Successful, got {completed:?}"
            );
            let unlisted = read_until(
                case,
                "the deleted certificate authority to leave the listing",
                || list_authorities_in(&router, region, cluster, ""),
                |answer| !listed_ids(answer).contains(&successor),
            )
            .await;
            assert_eq!(
                listed_ids(&unlisted),
                vec![signer.clone()],
                "case {case:?}: the cluster is left with its signer alone, got {unlisted:?}"
            );
            let gone = describe_authority(&router, region, cluster, &successor).await;
            assert_eq!(
                (gone.status, error_code(&gone).as_str()),
                (404, "ResourceNotFoundException"),
                "case {case:?}: a read of the deleted CA answers the not-found class, got \
                 {gone:?}"
            );
            // The cluster is handed back to ACTIVE by the same update, so the next round
            // starts where this one did.
            let back = read_until(
                case,
                "the cluster to be handed back to ACTIVE",
                || describe_cluster(&router, region, cluster),
                |answer| answer.body["cluster"]["status"] == serde_json::json!("ACTIVE"),
            )
            .await;
            assert_eq!(
                back.body["cluster"]["certificateAuthority"]["active"]["id"],
                serde_json::json!(signer.clone()),
                "case {case:?}: the signer the rotation never activated still signs, got \
                 {back:?}"
            );
        }
    }
}
