// SPDX-License-Identifier: CC0-1.0

//! The job memberships this store holds: what `AssociateMemberToJob` writes, what
//! `DisassociateMemberFromJob` takes away, and what `ListJobMembers` reports.
//!
//! A membership is reached only through its own job, exactly as the model's paths nest it
//! (`/2023-10-12/farms/{farmId}/queues/{queueId}/jobs/{jobId}/members/{principalId}`), so it
//! hangs off the job the way a session does and the membership of another job is not found
//! through this one. The principal is the identity, so a job holds at most one membership
//! per principal and the association is a PUT: it is `@idempotent` in the model and
//! assigning a level to a principal that already holds one re-assigns that one principal's
//! level rather than adding a second record.

use std::time::SystemTime;

use super::ComAmazonawsDeadlineDeadlineState;

/// How many memberships one job holds at once. See [`super::MAX_FARMS`] for why each level
/// of this store carries a bound of its own.
pub const MAX_MEMBERS_PER_JOB: usize = 500;

/// A persisted job membership, as `AssociateMemberToJob` stored it under its job.
///
/// `principal_id` is the record's key under the job as well as a field of it, because
/// `ListJobMembers` reports it on every member it answers with.
#[derive(Debug, Clone)]
pub struct JobMembership {
    pub principal_id: String,
    pub principal_type: String,
    pub identity_store_id: String,
    pub membership_level: String,
    /// The region of the identity store the principal comes from, which the association
    /// optionally carries. `JobMember` has no member for it
    /// (`smithy_query(query="shape", shape="JobMember")`), so no read reports it; it is
    /// held because it is part of what the caller said about this membership.
    pub identity_center_region: Option<String>,
    /// When the membership was first assigned. Kept across a re-assignment of the same
    /// principal's level, so the order `ListJobMembers` pages over does not move when a
    /// level changes.
    pub created_at: SystemTime,
}

impl JobMembership {
    /// This membership as the modelled `JobMember` a read reports.
    ///
    /// The three ids come from the job the membership hangs off, and everything else from
    /// the stored record, so a read answers what was stored and not what a request carried.
    pub fn detail(
        &self,
        farm_id: &str,
        queue_id: &str,
        job_id: &str,
    ) -> crate::ops::types::JobMember {
        crate::ops::types::JobMember {
            farm_id: farm_id.to_string(),
            queue_id: queue_id.to_string(),
            job_id: job_id.to_string(),
            principal_id: self.principal_id.clone(),
            principal_type: self.principal_type.clone(),
            identity_store_id: self.identity_store_id.clone(),
            membership_level: self.membership_level.clone(),
        }
    }
}

impl ComAmazonawsDeadlineDeadlineState {
    /// The membership `principal_id` holds UNDER `farm_id`/`queue_id`/`job_id`: a membership
    /// of another job is not found here, because the model reaches one only through its own
    /// job's path.
    pub fn job_member(
        &self,
        farm_id: &str,
        queue_id: &str,
        job_id: &str,
        principal_id: &str,
    ) -> Option<&JobMembership> {
        self.job(farm_id, queue_id, job_id)?.members.get(principal_id)
    }

    /// Every membership of `farm_id`/`queue_id`/`job_id` in the one order every read of them
    /// reports: oldest first, with the principal id breaking a tie, so a pagination token
    /// names one place in the list however often it is walked.
    pub fn ordered_job_members(&self, farm_id: &str, queue_id: &str, job_id: &str) -> Vec<String> {
        let Some(job) = self.job(farm_id, queue_id, job_id) else {
            return Vec::new();
        };
        let mut ordered: Vec<(SystemTime, String)> = job
            .members
            .values()
            .map(|member| (member.created_at, member.principal_id.clone()))
            .collect();
        ordered.sort();
        ordered
            .into_iter()
            .map(|(_, principal_id)| principal_id)
            .collect()
    }
}
