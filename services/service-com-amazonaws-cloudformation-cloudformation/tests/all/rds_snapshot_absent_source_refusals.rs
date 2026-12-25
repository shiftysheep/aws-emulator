// SPDX-License-Identifier: CC0-1.0

//! The Amazon RDS SNAPSHOT resource types declared over a source the owning service does not
//! hold.
//!
//! RULE under test: **a deployment whose declared resource the OWNING service refuses still
//! reaches a TERMINAL stack status — the refused resource takes `CREATE_FAILED` with that
//! service's own refusal quoted as its `ResourceStatusReason`, the create is rolled back to
//! `ROLLBACK_COMPLETE`, and that service holds nothing under the identifier the declaration
//! asked for.** A stack a create was accepted for never rests in an `*_IN_PROGRESS` status: a
//! client waiting on one has to be given something to branch on, and "the resource was refused"
//! is an outcome, not a reason to keep a deployment open.
//!
//! The success half of the same rule — a snapshot of a DB instance, and one of a DB cluster,
//! each declared beside the resource it is taken OF, reaching `CREATE_COMPLETE` with Amazon RDS
//! really holding the snapshot `available` — is
//! [`crate::rds_snapshot_and_endpoint_resource_types`]. This suite is the other half, which no
//! suite covered: what a deployment of these types does when the call the provisioner makes is
//! REFUSED.
//!
//! The rows differ along what the rule generalises over: WHICH snapshot type is declared, and
//! therefore which resource the snapshot is taken of, which call the deployment makes
//! (`CreateDBSnapshot` / `CreateDBClusterSnapshot`) and which of that call's modelled faults a
//! source nothing holds is refused with (`DBInstanceNotFoundFault` /
//! `DBClusterNotFoundFault` — `smithy_query(query="operation",
//! operation="CreateDBSnapshot,CreateDBClusterSnapshot")`). What SENTENCE each fault carries is
//! the owning service's own; this suite asserts the sentence reached the stack's event stream
//! whole, because that reason is all a client has to tell WHY the deployment failed.
//!
//! Every wait here is the shared waiter's: it looks again until the stack reports a status no
//! operation is still in flight in, so nothing in the outcome depends on how fast the host runs.

use service_com_amazonaws_cloudformation_cloudformation::state::{resource_status, status};
use smithy_server_runtime::MultiServiceRouter;

use crate::stack_lifecycle::{
    create_stack, rds, resource_event_reason, router, settled_stack, xml_text, xml_texts,
};

/// The logical id every template below declares its snapshot under.
const SNAPSHOT: &str = "Snapshot";

/// One stack declaring a snapshot of a source Amazon RDS does not hold.
struct Row {
    case: &'static str,
    stack: &'static str,
    template: &'static str,
    /// The identifier the declaration asks the snapshot to be taken under, which Amazon RDS
    /// must hold nothing under once the deployment has failed.
    snapshot: &'static str,
    /// The sentence Amazon RDS refuses the create with, which the resource's own reason has to
    /// carry: the fixed text of that service's fault, with the source the declaration named.
    refusal: &'static str,
    /// How the snapshots Amazon RDS holds are read back: the action that reports them, and the
    /// member each one is identified by.
    describe: &'static str,
    identifier_member: &'static str,
}

const ROWS: &[Row] = &[
    Row {
        case: "a DB snapshot of an instance Amazon RDS does not hold",
        stack: "rds-absent-source-db-snapshot",
        template: concat!(
            "Resources:\n",
            "  Snapshot:\n",
            "    Type: AWS::RDS::DBSnapshot\n",
            "    Properties:\n",
            "      DBInstanceIdentifier: rds-absent-source-instance\n",
            "      DBSnapshotIdentifier: rds-absent-source-db-snapshot-taken\n",
        ),
        snapshot: "rds-absent-source-db-snapshot-taken",
        // `DBInstanceNotFoundFault` as `CreateDBSnapshot` words it for the instance the request
        // named (`crate::state::...` of the Amazon RDS crate: `DBInstance not found: <named>`).
        refusal: "DBInstance not found: rds-absent-source-instance",
        describe: "DescribeDBSnapshots",
        identifier_member: "DBSnapshotIdentifier",
    },
    Row {
        case: "a cluster snapshot of a DB cluster Amazon RDS does not hold",
        stack: "rds-absent-source-cluster-snapshot",
        template: concat!(
            "Resources:\n",
            "  Snapshot:\n",
            "    Type: AWS::RDS::ClusterSnapshot\n",
            "    Properties:\n",
            "      DBClusterIdentifier: rds-absent-source-cluster\n",
            "      DBClusterSnapshotIdentifier: rds-absent-source-cluster-snapshot-taken\n",
        ),
        snapshot: "rds-absent-source-cluster-snapshot-taken",
        // `DBClusterNotFoundFault` as `CreateDBClusterSnapshot` words it, the `<resource> not
        // found: <named>` form its DB instance sibling uses.
        refusal: "DBCluster not found: rds-absent-source-cluster",
        describe: "DescribeDBClusterSnapshots",
        identifier_member: "DBClusterSnapshotIdentifier",
    },
];

/// Every snapshot identifier Amazon RDS holds of the row's KIND, read through that service's own
/// wire with no filter — so a snapshot taken under any name is reported, and a row asserting
/// that its own name is absent cannot pass because the read addressed the wrong one.
async fn snapshots_held(router: &MultiServiceRouter, case: &str, row: &Row) -> Vec<String> {
    let (code, body) = rds(router, row.describe, &[]).await;
    assert_eq!(
        code, 200,
        "case {case:?}: {} must answer 200, got {code} {body}",
        row.describe
    );
    xml_texts(&body, row.identifier_member)
}

#[tokio::test]
async fn a_snapshot_whose_source_is_absent_fails_its_resource_and_rolls_the_stack_back() {
    for row in ROWS {
        let case = row.case;
        let router = router();
        let (code, created) = create_stack(&router, row.stack, row.template, &[]).await;
        assert_eq!(
            code, 200,
            "case {case:?}: CreateStack must answer 200, got {code} {created}"
        );

        // ---- the deployment reaches a TERMINAL status, and it is the rolled-back one ----
        let described = settled_stack(&router, case, row.stack).await;
        let reported = xml_text(&described, "StackStatus").unwrap_or_default();
        assert_eq!(
            reported,
            status::ROLLBACK_COMPLETE,
            "case {case:?}: expected the refused create to settle at {}, got {reported:?} in \
             {described}",
            status::ROLLBACK_COMPLETE
        );

        // ---- carrying the refusing service's own sentence on the resource that failed ----
        let reason =
            resource_event_reason(&router, row.stack, SNAPSHOT, resource_status::CREATE_FAILED)
                .await;
        assert!(
            reason.contains(row.refusal),
            "case {case:?}: expected {SNAPSHOT}'s {} reason to carry Amazon RDS's own refusal \
             {:?}, got {reason:?}",
            resource_status::CREATE_FAILED,
            row.refusal
        );

        // ---- and nothing was left in the service that refused it ----
        let held = snapshots_held(&router, case, row).await;
        assert!(
            !held.iter().any(|identifier| identifier == row.snapshot),
            "case {case:?}: expected Amazon RDS to hold no snapshot named {:?} after the refused \
             create, got {held:?}",
            row.snapshot
        );
    }
}
