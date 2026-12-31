// SPDX-License-Identifier: CC0-1.0

//! How many job queues one SERVICE ENVIRONMENT serves: as many as order it, but only ONE of
//! them may MANAGE its capacity.
//!
//! # The rule
//!
//! A service environment is a capacity pool several job queues can draw on —
//! `ServiceEnvironmentOrder`'s own doc states the sharing outright: "the order of the service
//! environment. Job queues with a higher priority are evaluated first when associated with
//! the SAME service environment" — so ordering an environment another queue already orders is
//! ordinary, and the queues are simply evaluated in priority order.
//!
//! What is exclusive is MANAGING that pool. A queue whose scheduling policy carries a
//! `quotaSharePolicy` divides the capacity it draws on into named quota shares, each "a
//! virtual queue with a configured compute capacity" (`CreateQuotaShare`) — it is the
//! environment's quota-management queue. Two queues dividing one pool into shares would each
//! allocate the whole of it, so an environment already attached to such a queue takes no
//! second one, and the create or update that would attach it is refused before anything is
//! written, naming the environment and the queue already managing it. Recorded behaviour: the
//! second `CreateJobQueue` over a managed environment answers the modelled `ClientException`
//! (HTTP 400) and no queue is created, while a second queue over an environment nothing
//! manages is created and settles.

use super::*;

/// How AWS Batch states that the service environment a request orders is already managed by
/// another quota-management job queue: the environment's ARN and the ARN of the queue holding
/// it, both as this service holds them.
pub fn service_environment_already_attached_message(
    service_environment_arn: &str,
    job_queue_arn: &str,
) -> String {
    format!(
        "Service environment {service_environment_arn} is already attached to another quota \
         management job queue {job_queue_arn}."
    )
}

impl ComAmazonawsBatchAwsbatchv20160810State {
    /// The detail a request ordering these service environments is refused with, and `None`
    /// when no entry names an environment another QUOTA-MANAGEMENT queue already holds.
    ///
    /// `order` is the RESOLVED order — each entry already normalised to the ARN of the
    /// environment it names ([`Self::resolve_service_environment_order`]) — and
    /// `reconfigured` is the queue the request reconfigures, whose own attachment is not a
    /// second one (a create reconfigures none). The entries are read in request order, so
    /// the refusal names the first environment that is already managed.
    ///
    /// Only a queue that divides the capacity it draws on into quota shares
    /// ([`Self::queue_divides_capacity_by_quota_share`]) holds an environment exclusively; a
    /// queue that merely draws on the pool leaves it open to every other queue that orders it.
    pub fn service_environment_attached_elsewhere(
        &self,
        order: &[ServiceEnvironmentOrder],
        reconfigured: Option<&str>,
    ) -> Option<String> {
        for entry in order {
            let attached = self.job_queues.values().find(|queue| {
                Some(queue.name.as_str()) != reconfigured
                    && self.queue_divides_capacity_by_quota_share(&queue.arn)
                    && queue
                        .service_environment_order
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .any(|held| held.service_environment == entry.service_environment)
            });
            if let Some(queue) = attached {
                return Some(service_environment_already_attached_message(
                    &entry.service_environment,
                    &queue.arn,
                ));
            }
        }
        None
    }
}
