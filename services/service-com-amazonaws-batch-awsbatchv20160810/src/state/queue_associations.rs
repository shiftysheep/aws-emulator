// SPDX-License-Identifier: CC0-1.0

//! Which job queues still ASSOCIATE a resource, and so still hold its removal back.
//!
//! # The rule this module implements
//!
//! `DeleteComputeEnvironment` states the precondition in its own words: "before you can delete
//! a compute environment, you must set its state to `DISABLED` with the
//! `UpdateComputeEnvironment` API operation and disassociate it from any job queues with the
//! `UpdateJobQueue` API operation", and `DeleteServiceEnvironment` states the same for a
//! service environment. So the refusal is about an ASSOCIATION that is still there to be
//! disassociated — a queue the caller can still submit to, still update and still read back.
//!
//! A queue whose OWN `DeleteJobQueue` has already been accepted is not one of those. That call
//! answered success and moved the queue to `DELETING`, after which the queue stops existing
//! when the clock makes that removal due
//! ([`ComAmazonawsBatchAwsbatchv20160810State::materialize_due`]): nothing is submitted to it
//! any more, every job it held is ended with it, and the record only lingers until that one
//! transition falls due. Holding it against a later delete would refuse a caller for a resource
//! it has ALREADY deleted, so the only way out would be to wait for a record the API no longer
//! describes as anything but `DELETING` — which is what a client tearing an estate down in the
//! order the documentation gives (the queue, then the environment behind it) would wait for
//! forever.
//!
//! So: a resource whose own removal this service has already accepted holds nothing back. The
//! predicate is [`JobQueue::still_associates`], and every relationship refusal of this service
//! is decided through it — the two environment deletes here, and the scheduling-policy delete
//! that refuses a policy a queue still names.

use super::*;

impl JobQueue {
    /// Whether this queue still ASSOCIATES the resources its orders and its policy name.
    ///
    /// `false` for a queue whose own deletion has been accepted (`DELETING`, its removal owed
    /// by the clock): such a queue is on its way out, so the resources it named are free to be
    /// deleted — see this module's header.
    pub fn still_associates(&self) -> bool {
        self.status != STATUS_DELETING
    }
}

impl ComAmazonawsBatchAwsbatchv20160810State {
    /// The names of the job queues whose `computeEnvironmentOrder` still names the
    /// compute environment `arn`.
    ///
    /// `DeleteComputeEnvironment`'s own doc requires the environment to be disassociated
    /// "from any job queues with the UpdateJobQueue API operation" before it can be
    /// deleted, so the delete answers the modelled refusal while this is non-empty — counting
    /// only the queues that still associate it ([`JobQueue::still_associates`]).
    pub fn queues_using_compute_environment(&self, arn: &str) -> Vec<String> {
        let mut names: Vec<String> = self
            .job_queues
            .values()
            .filter(|queue| queue.still_associates())
            .filter(|queue| {
                queue
                    .compute_environment_order
                    .iter()
                    .any(|entry| entry.compute_environment == arn)
            })
            .map(|queue| queue.name.clone())
            .collect();
        names.sort();
        names
    }

    /// The names of the job queues whose `serviceEnvironmentOrder` still names the service
    /// environment `arn`.
    ///
    /// `DeleteServiceEnvironment`'s own doc requires the environment to be disassociated
    /// "from any job queues with the UpdateJobQueue API operation" before it can be
    /// deleted, so the delete answers the modelled refusal while this is non-empty — the
    /// compute-environment rule above, on the other order a queue carries.
    pub fn queues_using_service_environment(&self, arn: &str) -> Vec<String> {
        let mut names: Vec<String> = self
            .job_queues
            .values()
            .filter(|queue| queue.still_associates())
            .filter(|queue| {
                queue
                    .service_environment_order
                    .as_deref()
                    .unwrap_or_default()
                    .iter()
                    .any(|entry| entry.service_environment == arn)
            })
            .map(|queue| queue.name.clone())
            .collect();
        names.sort();
        names
    }

    /// Whether any job queue that still associates its resources names the scheduling policy
    /// `arn` — the question `DeleteSchedulingPolicy` refuses on.
    pub fn queues_using_scheduling_policy(&self, arn: &str) -> bool {
        self.job_queues.values().any(|queue| {
            queue.still_associates() && queue.scheduling_policy_arn.as_deref() == Some(arn)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A queue record in `status` whose orders name `environment` and whose policy is
    /// `policy`.
    fn queue(name: &str, status: &str, environment: &str, policy: &str) -> JobQueue {
        JobQueue {
            name: name.to_string(),
            arn: format!("arn:aws:batch:us-east-1:000000000000:job-queue/{name}"),
            state: STATE_ENABLED.to_string(),
            status: status.to_string(),
            status_reason: None,
            status_due_at: None,
            priority: 1,
            compute_environment_order: vec![ComputeEnvironmentOrder {
                order: 1,
                compute_environment: environment.to_string(),
            }],
            service_environment_order: Some(vec![ServiceEnvironmentOrder {
                order: 1,
                service_environment: environment.to_string(),
            }]),
            job_queue_type: None,
            scheduling_policy_arn: Some(policy.to_string()),
            job_state_time_limit_actions: None,
            tags: None,
        }
    }

    /// RULE: a queue whose own deletion has been accepted associates nothing any more, so the
    /// resources it named are free to be deleted; every other status still holds them.
    #[test]
    fn a_queue_being_deleted_holds_nothing_back() {
        // One row per `JQStatus` the model declares
        // (`crate::ops::types::J_Q_STATUS_VALUES`), plus a value it does not, with what each
        // one is expected to hold back. The rows differ along the status alone, which is what
        // the rule generalises over.
        let rows: &[(&str, bool)] = &[
            ("CREATING", true),
            ("UPDATING", true),
            ("VALID", true),
            ("INVALID", true),
            ("DELETING", false),
            ("DELETED", true),
            ("NOT_A_MODELLED_STATUS", true),
        ];
        // The table covers the model's whole set: a value added to `JQStatus` later has to be
        // given its own row here before this passes again.
        for status in crate::ops::types::J_Q_STATUS_VALUES {
            assert!(
                rows.iter().any(|(named, _)| named == status),
                "case {status:?}: every JQStatus value needs a row, got {rows:?}"
            );
        }
        const ENVIRONMENT: &str = "arn:aws:batch:us-east-1:000000000000:compute-environment/ce";
        const POLICY: &str = "arn:aws:batch:us-east-1:000000000000:scheduling-policy/sp";
        for (status, holds) in rows {
            let mut state = ComAmazonawsBatchAwsbatchv20160810State::default();
            state
                .job_queues
                .insert("q".to_string(), queue("q", status, ENVIRONMENT, POLICY));
            let compute = state.queues_using_compute_environment(ENVIRONMENT);
            let service = state.queues_using_service_environment(ENVIRONMENT);
            let policy = state.queues_using_scheduling_policy(POLICY);
            assert_eq!(
                !compute.is_empty(),
                *holds,
                "case {status:?}: expected the compute environment to be held back {holds}, got \
                 {compute:?}"
            );
            assert_eq!(
                !service.is_empty(),
                *holds,
                "case {status:?}: expected the service environment to be held back {holds}, got \
                 {service:?}"
            );
            assert_eq!(
                policy, *holds,
                "case {status:?}: expected the scheduling policy to be held back {holds}, got \
                 {policy}"
            );
        }
    }
}
