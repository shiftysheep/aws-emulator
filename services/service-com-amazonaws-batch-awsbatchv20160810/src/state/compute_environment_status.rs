// SPDX-License-Identifier: CC0-1.0

//! The `statusReason` that accompanies a COMPUTE ENVIRONMENT's `status`.
//!
//! `ComputeEnvironmentDetail$statusReason` is "a short, human-readable string to provide
//! additional details for the current status of the compute environment"
//! (`smithy_query(query="doc", shape="ComputeEnvironmentDetail", member="statusReason")`):
//! the documented COMPANION of `status`, exactly as `JobQueueDetail$statusReason` is the
//! companion of a queue's ([`super::job_queue_status`]). So a reader that reports the status
//! reports the detail the service publishes beside it, and AWS Batch words that detail for the
//! settled, healthy status as [`COMPUTE_ENVIRONMENT_HEALTHY_REASON`] — fixed text for the
//! healthy state, with nothing of any one environment or run in it.
//!
//! An environment the clock still owes a move (the `CREATING` a create leaves, the `UPDATING`
//! an update leaves, the `DELETING` a delete writes) has no such published detail, so none is
//! invented for it: the member is then whatever the record carries, which for an environment
//! nothing has published a reason for is nothing at all.

use super::*;

/// The `statusReason` of a compute environment in the settled, healthy status: the fixed text
/// AWS Batch publishes beside [`STATUS_VALID`], carrying no value of any one environment or
/// run. The twin of [`super::job_queue_status::JOB_QUEUE_HEALTHY_REASON`], worded for this
/// resource.
pub const COMPUTE_ENVIRONMENT_HEALTHY_REASON: &str = "ComputeEnvironment Healthy";

impl ComputeEnvironment {
    /// The `ComputeEnvironmentDetail$statusReason` a reader reports for this environment: the
    /// reason the record carries, else the one the service publishes for the status it is in.
    ///
    /// The stored reason wins, so a detail a later rule writes onto the record (an `INVALID`
    /// environment's own explanation, say) is reported as written rather than overwritten by
    /// the status-derived one.
    pub fn described_status_reason(&self) -> Option<String> {
        self.status_reason
            .clone()
            .or_else(|| compute_environment_status_reason(&self.status).map(str::to_string))
    }
}

/// The `statusReason` AWS Batch publishes for a compute environment whose `CEStatus` is
/// `status`, or `None` for a status it publishes no fixed detail for.
pub fn compute_environment_status_reason(status: &str) -> Option<&'static str> {
    (status == STATUS_VALID).then_some(COMPUTE_ENVIRONMENT_HEALTHY_REASON)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the published detail accompanies the healthy status, and no other.
    #[test]
    fn only_the_settled_healthy_status_publishes_a_fixed_detail() {
        // One hand-written row per value the model's `CEStatus` enum declares
        // (`crate::ops::types::C_E_STATUS_VALUES`), plus a value it does not. The expected
        // answers are spelled out rather than derived, so a change of the rule fails here.
        let rows: &[(&str, Option<&str>)] = &[
            ("CREATING", None),
            ("UPDATING", None),
            ("VALID", Some("ComputeEnvironment Healthy")),
            ("INVALID", None),
            ("DELETING", None),
            ("DELETED", None),
            ("NOT_A_MODELLED_STATUS", None),
        ];
        // The table covers the model's whole set: a value added to `CEStatus` later has to be
        // given its own row here before this passes again.
        for status in crate::ops::types::C_E_STATUS_VALUES {
            assert!(
                rows.iter().any(|(named, _)| named == status),
                "case {status:?}: every CEStatus value needs a row, got {rows:?}"
            );
        }
        for (status, expected) in rows {
            let actual = compute_environment_status_reason(status);
            assert_eq!(
                actual, *expected,
                "case {status:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the reason the record carries is what a reader reports; the published one fills
    /// in only where the record carries none.
    #[test]
    fn a_stored_reason_is_what_the_reader_reports() {
        // Rows differ along what the record carries and which status it is in.
        let rows: &[(&str, &str, Option<&str>, Option<&str>)] = &[
            (
                "a settled environment with no stored reason",
                STATUS_VALID,
                None,
                Some(COMPUTE_ENVIRONMENT_HEALTHY_REASON),
            ),
            (
                "a settled environment whose record carries its own reason",
                STATUS_VALID,
                Some("a reason the record carries"),
                Some("a reason the record carries"),
            ),
            (
                "an environment the clock still owes its create",
                STATUS_CREATING,
                None,
                None,
            ),
            (
                "an environment the clock still owes its update",
                STATUS_UPDATING,
                None,
                None,
            ),
            (
                "an environment whose deletion is owed",
                STATUS_DELETING,
                Some("the delete's own reason"),
                Some("the delete's own reason"),
            ),
        ];
        for (case, status, stored, expected) in rows {
            let environment = ComputeEnvironment {
                name: "ce".to_string(),
                arn: "arn".to_string(),
                ce_type: CE_TYPE_MANAGED.to_string(),
                state: STATE_ENABLED.to_string(),
                status: (*status).to_string(),
                status_reason: stored.map(str::to_string),
                status_due_at: None,
                capacity_ready_at: None,
                capacity_release_due_at: None,
                uuid: "uuid".to_string(),
                ecs_cluster_name: None,
                ecs_cluster_arn: None,
                unmanagedv_cpus: None,
                compute_resources: None,
                update_policy: None,
                service_role: None,
                eks_configuration: None,
                eks_authentication_mode: None,
                eks_access_entry_status: None,
                ecs_settings: None,
                context: None,
                tags: None,
                managed_instances: Vec::new(),
                managed_instances_requested: 0,
                refused_instance_launches: 0,
            };
            let actual = environment.described_status_reason();
            assert_eq!(
                actual.as_deref(),
                *expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
