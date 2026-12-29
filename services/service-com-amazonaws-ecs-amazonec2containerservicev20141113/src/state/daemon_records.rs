// SPDX-License-Identifier: CC0-1.0

//! The DAEMON a `CreateDaemon` created, and what a read of it reports.
//!
//! One file of [`super`]'s records: a daemon is its own resource of a cluster, built on the
//! daemon task definition it runs and the capacity providers it deploys onto, so the record
//! and the projection that reports it live together here.

use super::*;

/// A DAEMON, as `CreateDaemon` created it.
///
/// "A daemon deploys cross-cutting software agents such as security monitoring,
/// telemetry, and logging independently across your Amazon ECS infrastructure": it is a
/// resource of its own cluster, built on the daemon task definition it runs and the
/// capacity providers whose container instances it runs on — which is why those two are
/// stored as what the create RESOLVED them to rather than as the references it carried.
#[derive(Debug, Clone)]
pub struct DaemonRecord {
    pub name: String,
    pub arn: String,
    pub cluster_name: String,
    pub cluster_arn: String,
    /// `DaemonStatus`: [`DAEMON_ACTIVE`] for a daemon that was created and not deleted.
    pub status: String,
    /// The daemon task-definition REVISION this daemon runs, as its ARN — the revision
    /// the create resolved, so a later registration in the same family does not move it.
    pub daemon_task_definition_arn: String,
    /// The capacity providers the daemon deploys onto, by NAME (the key
    /// `capacity_providers` holds them under), in the order the request named them.
    pub capacity_provider_names: Vec<String>,
    /// `deploymentConfiguration`: "Optional deployment parameters that control how the
    /// daemon rolls out updates". `None` when the create named none, which is what the
    /// member being optional means.
    pub deployment_configuration: Option<DaemonDeploymentConfiguration>,
    /// `propagateTags`, one of the `DaemonPropagateTags` values. "If you don't specify a
    /// value, the tags aren't propagated" — the same `NONE` [`PROPAGATE_TAGS_NONE`]
    /// spells for the service-level member.
    pub propagate_tags: String,
    pub enable_ecs_managed_tags: bool,
    pub enable_execute_command: bool,
    /// `critical`: "If the critical parameter of a daemon is true, and the daemon task
    /// fails, stops, or becomes unhealthy, Amazon ECS drains the container instance",
    /// defaulted at creation ([`DAEMON_CRITICAL_DEFAULT`]) so every read reports it.
    pub critical: bool,
    /// How the Fargate task size of the daemon's tasks is settled, which every revision
    /// of the daemon is captured with and every read of such a revision reports
    /// ([`DAEMON_FARGATE_TASK_SIZE_STRATEGY`]).
    pub fargate_task_size_strategy: String,
    pub tags: Vec<Tag>,
    /// The `clientToken` the create carried, so a repeat of the SAME create is answered
    /// with the stored daemon instead of a second one.
    pub client_token: Option<String>,
    /// `CreateDaemonResponse$deploymentArn`: "The Amazon Resource Name (ARN) of the
    /// initial daemon deployment" — the rollout the daemon's CREATION started, which is a
    /// property of the daemon fixed at that instant: every answer to a create of this
    /// daemon reports it, however many rollouts have followed
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::start_daemon_deployment`],
    /// which fills it in with the first rollout and leaves it alone afterwards).
    pub initial_deployment_arn: String,
    /// The MOST RECENT daemon deployment of this daemon, which is what
    /// `DaemonDetail$deploymentArn` reports ("the most recent daemon deployment") — the
    /// initial one until a rollout replaces it.
    pub deployment_arn: String,
    /// The daemon REVISION the daemon is deploying now: the snapshot the latest rollout
    /// captured ([`DaemonRevisionRecord`]). `None` only for a daemon no rollout has been
    /// started for.
    pub current_revision_arn: Option<String>,
    /// When the daemon RECORD itself is gone, for a daemon whose delete has been asked for
    /// — and `None` for every other daemon. Stored and compared, never slept on
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::advance_daemon_deployments`]).
    pub removal_due_at: Option<SystemTime>,
    pub created_at: DateTime,
    /// `DaemonSummary$updatedAt`: "when the daemon was last updated" — the creation
    /// instant until something updates the daemon.
    pub updated_at: DateTime,
}

impl DaemonRecord {
    /// The `DaemonSummary` a listing reports for this daemon — "A summary of a daemon",
    /// built from the stored record so a listing cannot drift from what was created.
    pub fn summary(&self) -> DaemonSummary {
        DaemonSummary {
            daemon_arn: Some(self.arn.clone()),
            status: Some(self.status.clone()),
            created_at: Some(self.created_at),
            updated_at: Some(self.updated_at),
        }
    }
}
