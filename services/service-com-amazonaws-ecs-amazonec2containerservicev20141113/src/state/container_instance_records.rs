// SPDX-License-Identifier: CC0-1.0

//! The CONTAINER INSTANCE record: what one registration of a machine into a cluster holds,
//! and the field set a read of it is gated by.
//!
//! A container instance is the capacity one machine gives one cluster — "the EC2 or external
//! instance that runs the ECS agent" — so this record holds what the registration reported
//! about that machine and what this service has since recorded of it, and
//! [`ContainerInstanceRecord::view`] is the ONE projection every operation that reports an
//! instance goes through ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::container_instance_view`],
//! which hands it the values derived from the rest of the store). Split out of the state root
//! so this resource's record lives with the field set its reads name rather than beside every
//! other record of the service.

use super::*;

/// A container instance, as `RegisterContainerInstance` left it: the EC2 or external
/// instance that runs the ECS agent and offers the cluster its capacity.
#[derive(Debug, Clone)]
pub struct ContainerInstanceRecord {
    pub arn: String,
    /// The container-instance id: the last ARN segment, and what a caller may name
    /// instead of the ARN.
    pub instance_id: String,
    pub cluster_name: String,
    pub ec2_instance_id: String,
    /// The Auto Scaling group the MACHINE this registration is of belongs to, as the account's
    /// Amazon EC2 records hold it on that instance — `None` for a machine no group launched,
    /// which is every instance a caller launched itself.
    ///
    /// Held because it is what the capacity provider this instance belongs to is resolved
    /// from ([`auto_scaling_groups::capacity_provider_of_group`]): a provider is the named
    /// binding onto one group, so the group an instance came up in decides the provider it
    /// reports. Not a member of `ContainerInstance` itself; the group membership is Amazon EC2
    /// Auto Scaling's own record, read here rather than reported.
    pub auto_scaling_group_name: Option<String>,
    /// The PRIVATE IPv4 ADDRESS of the machine this registration is of, as the instance
    /// identity document the agent presented names it — and `None` where the registration
    /// presented none.
    ///
    /// Held because it is the address a task that shares the host's network is reached at:
    /// a task in the `bridge` or `host` network mode holds no interface of its own, so what
    /// a service registry publishes for it is this address and the host port its container
    /// was bound to
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::cloud_map_registrations`]).
    /// Not a member of `ContainerInstance`: nothing renders it back, and the machine itself
    /// is Amazon EC2's record.
    pub private_ipv4_address: Option<String>,
    pub status: String,
    pub status_reason: Option<String>,
    pub agent_connected: bool,
    pub version_info: Option<VersionInfo>,
    /// `ContainerInstance$agentUpdateStatus`: "The status of the most recent agent update.
    /// If an update wasn't ever requested, this value is `NULL`" — so it stays `None`
    /// until an `UpdateContainerAgent` asks for one.
    pub agent_update_status: Option<String>,
    /// When the accepted agent update falls due, and `None` once the clock has
    /// materialised it. The update is owed by the CLOCK from the instant
    /// `UpdateContainerAgent` accepted it, not by whoever reads the instance next.
    pub agent_update_due_at: Option<SystemTime>,
    /// When this instance's AGENT CONNECTION falls due to time out, and `None` while the
    /// agent is reporting in: the connection is the agent's own and outlives the instant the
    /// machine under it stopped running, so a read taken straight after that still reports
    /// the agent connected and only a read past this instant reports it gone
    /// ([`ec2_capacity::AGENT_CONNECTION_TIMEOUT`]).
    pub agent_connection_lost_due_at: Option<SystemTime>,
    /// Whether the stop the tasks of this registration were owed when its MACHINE went has
    /// already been taken ([`ec2_capacity::apply_departures`]).
    ///
    /// A machine that is no longer running is running none of the containers placed on it, so
    /// the tasks placed on this registration stop when that machine goes — once, at the
    /// instant that stop fell due, whatever status the registration itself is in. This is what
    /// says it has been taken, so a later pass does not look for those tasks again. Cleared
    /// when the agent reports in again, because a machine that is running again can be
    /// placed on again and owes a stop of its own when it next goes.
    pub host_departure_applied: bool,
    /// `totalResources`, as the agent reported it at registration —
    /// `ContainerInstance$registeredResources` is "the amount of each resource that was
    /// available on the container instance when the container agent registered it".
    pub registered_resources: Vec<Resource>,
    pub attributes: Vec<Attribute>,
    /// The GPU and Neuron devices the agent reported. Recorded because registration is
    /// what reports them; `ContainerInstance` models no member for them, so nothing
    /// renders them back.
    pub platform_devices: Vec<PlatformDevice>,
    pub tags: Vec<Tag>,
    pub registered_at: DateTime,
    pub version: i64,
}

impl ContainerInstanceRecord {
    /// The `ContainerInstance` every container-instance operation reports, built from
    /// what is stored and from `hosted`, the RUNNING/PENDING split of the tasks placed on
    /// this instance — which is why the one projection every operation goes through is
    /// [`ComAmazonawsEcsAmazonec2containerservicev20141113State::container_instance_view`],
    /// the reader that counts them.
    ///
    /// `remainingResources` is "the remaining CPU and memory that wasn't already
    /// allocated to tasks": the registered set less what the tasks placed on this
    /// instance reserve, which the store reads off those tasks and hands in
    /// ([`ComAmazonawsEcsAmazonec2containerservicev20141113State::remaining_instance_resources`]),
    /// so the remainder cannot drift from the task records that exist.
    ///
    /// `healthStatus` is carried where the request SELECTED it ([`ContainerInstanceFields`]),
    /// read off what the agent on this machine reports ([`Self::health`]).
    /// `agentUpdateStatus` is reported only once an update was
    /// requested ("If an update wasn't ever requested, this value is NULL").
    pub(super) fn view(
        &self,
        fields: ContainerInstanceFields,
        hosted: ServiceTally,
        remaining: Vec<Resource>,
        capacity_provider_name: Option<String>,
    ) -> ContainerInstance {
        ContainerInstance {
            container_instance_arn: Some(self.arn.clone()),
            ec2_instance_id: Some(self.ec2_instance_id.clone()),
            // "The capacity provider that's associated with the container instance": the
            // provider whose Auto Scaling group launched this machine, which the one
            // projection's reader resolves for it
            // ([`auto_scaling_groups::capacity_provider_of_group`]).
            capacity_provider_name,
            version: self.version,
            version_info: self.version_info.clone(),
            remaining_resources: Some(remaining),
            registered_resources: Some(self.registered_resources.clone()),
            status: Some(self.status.clone()),
            status_reason: self.status_reason.clone(),
            agent_connected: self.agent_connected,
            // "The number of tasks on the container instance that are in the RUNNING
            // status" and the same for `PENDING`: read off the tasks placed on this
            // instance, so a counter cannot drift from the task records that exist.
            running_tasks_count: hosted.running,
            pending_tasks_count: hosted.pending,
            agent_update_status: self.agent_update_status.clone(),
            attributes: Some(self.attributes.clone()),
            registered_at: Some(self.registered_at),
            // Attachments are created for a trunk elastic network interface, which this
            // emulator never provisions, so a registered instance has none.
            attachments: Some(Vec::new()),
            // `DescribeContainerInstances$include`: "If `TAGS` is specified, the tags are
            // included in the response. If this field is omitted, tags aren't included" — so
            // the tags an instance carries are reported only to a caller that asked for them.
            // The MEMBER itself is always serialized: the recorded container instances of the
            // real service carry it as an empty list where there are none to report.
            tags: Some(if fields.tags {
                self.tags.clone()
            } else {
                Vec::new()
            }),
            health_status: fields.health.then(|| self.health()),
            // "This field is present only for container instances that support GPU
            // sharing": nothing here shares a GPU between containers, so a registered
            // instance reports no GPU state rather than an empty list.
            gpu_devices: None,
        }
    }

    /// `ContainerInstance$healthStatus`: "an object representing the health status of the
    /// container instance", whose `overallStatus` is "an aggregate status of all container
    /// instance health checks".
    ///
    /// The checks are the AGENT's own: it runs them on the machine it runs on and reports what
    /// they say, so what this service holds about that agent is what the status is read off.
    /// A host whose agent is reporting in is one whose CONTAINER RUNTIME is running the
    /// containers of the tasks placed on it, which is that check's `OK`; a host whose agent is
    /// not reporting — a machine that has stopped, one whose connection has timed out — leaves
    /// every check of it without a reading at all, which is `INSUFFICIENT_DATA` over no details
    /// rather than a verdict nothing produced.
    ///
    /// Only the check this emulator can show is reported: a host it holds no accelerator and no
    /// agent-reported daemon for has no result of those kinds, and naming one would report a
    /// check nothing ran.
    ///
    /// The instants are the ones the reading was established at — the registration this host's
    /// agent made, which is when it began reporting — so two reads at one instant answer
    /// identically and a read moves nothing.
    fn health(&self) -> crate::ops::types::ContainerInstanceHealthStatus {
        if !self.agent_connected {
            return crate::ops::types::ContainerInstanceHealthStatus {
                overall_status: Some(INSTANCE_HEALTH_INSUFFICIENT_DATA.to_string()),
                details: Some(Vec::new()),
            };
        }
        crate::ops::types::ContainerInstanceHealthStatus {
            overall_status: Some(INSTANCE_HEALTH_OK.to_string()),
            details: Some(vec![crate::ops::types::InstanceHealthCheckResult {
                r#type: Some(INSTANCE_HEALTH_CHECK_CONTAINER_RUNTIME.to_string()),
                status: Some(INSTANCE_HEALTH_OK.to_string()),
                // "The reason for the container instance health status": a check that is `OK`
                // reports no reason, since there is nothing about it to explain.
                status_reason: None,
                last_updated: Some(self.registered_at),
                last_status_change: Some(self.registered_at),
            }]),
        }
    }

    /// Whether this instance counts towards the cluster's registered capacity.
    /// `Cluster$registeredContainerInstancesCount`: "This includes container instances
    /// in both ACTIVE and DRAINING status."
    pub fn is_registered(&self) -> bool {
        self.status == CONTAINER_INSTANCE_ACTIVE || self.status == CONTAINER_INSTANCE_DRAINING
    }

    /// Whether a task may be placed on this instance now. "Only instances connected to an
    /// agent can accept task placement requests", and a `DRAINING` instance is one Amazon
    /// ECS is taking out of service ("prevents new tasks from being scheduled for
    /// placement on the container instance"), so neither is capacity a placement can use.
    pub fn accepts_task_placement(&self) -> bool {
        self.status == CONTAINER_INSTANCE_ACTIVE && self.agent_connected
    }

    /// The agent version this instance reported when it registered, if it reported one at
    /// all. A blank version names none: `MissingVersionException` is exactly the condition
    /// "Amazon ECS can't determine the current version of the ... container agent".
    pub fn reported_agent_version(&self) -> Option<&str> {
        self.version_info
            .as_ref()
            .and_then(|info| info.agent_version.as_deref())
            .map(str::trim)
            .filter(|version| !version.is_empty())
    }

    /// Whether an agent update accepted for this instance has not finished yet
    /// ([`AGENT_UPDATE_IN_FLIGHT`]).
    pub fn agent_update_in_flight(&self) -> bool {
        self.agent_update_status
            .as_deref()
            .is_some_and(|status| AGENT_UPDATE_IN_FLIGHT.contains(&status))
    }
}

impl ComAmazonawsEcsAmazonec2containerservicev20141113State {
    /// Make room for ONE more container-instance registration, answering whether the store has
    /// room for it now.
    ///
    /// How many registrations this store holds at once is this EMULATOR's own ceiling
    /// ([`MAX_CONTAINER_INSTANCES`]), and a ceiling bounds what the store HOLDS rather than
    /// deciding which machine gets to be capacity — the reading [`super::container_runtime`]'s
    /// own ceiling is held to. A registration is the agent on a machine that is really there
    /// reporting in ("registers an EC2 instance into the specified cluster"), and a cluster
    /// reports the capacity its machines give it, so the room for it is RECLAIMED from the
    /// registrations of hosts that are GONE: a registration left `INACTIVE` is one whose machine
    /// was terminated, or which a caller deregistered — "the instance then transitions to an
    /// `INACTIVE` status" — so it is no capacity of any cluster and nothing is placed on it. The
    /// oldest such record goes first (the ids are minted in order), and only ever one that is
    /// gone: a LIVE registration is capacity a client still holds and is never taken to make
    /// room, so a store holding the ceiling's worth of live hosts still answers a further
    /// registration the way it always did.
    ///
    /// Without that reclaim a cluster whose group really has brought a machine up reports no
    /// capacity at all once the store has accumulated that many records, with nothing refused
    /// anywhere: a client polling `ListContainerInstances` for the host its capacity provider
    /// launched would wait for a registration that is never written.
    pub fn room_for_one_more_container_instance(&mut self) -> bool {
        if self.container_instances.len() < MAX_CONTAINER_INSTANCES {
            return true;
        }
        let departed = self
            .container_instances
            .values()
            .filter(|held| held.status == CONTAINER_INSTANCE_INACTIVE)
            .min_by(|left, right| left.instance_id.cmp(&right.instance_id))
            .map(|held| held.arn.clone());
        match departed {
            Some(arn) => {
                self.container_instances.remove(&arn);
                true
            }
            None => false,
        }
    }
}

/// The `ContainerInstanceField` value that selects the instance's tags.
const FIELD_TAGS: &str = "TAGS";

/// The `ContainerInstanceField` value that selects its health status.
const FIELD_CONTAINER_INSTANCE_HEALTH: &str = "CONTAINER_INSTANCE_HEALTH";

/// `InstanceHealthCheckType$CONTAINER_RUNTIME`: the container runtime check the agent on a
/// host reports.
const INSTANCE_HEALTH_CHECK_CONTAINER_RUNTIME: &str = "CONTAINER_RUNTIME";

/// `InstanceHealthCheckState$OK` and `$INSUFFICIENT_DATA`: a check that reported, and a check
/// nothing has reported for.
const INSTANCE_HEALTH_OK: &str = "OK";
const INSTANCE_HEALTH_INSUFFICIENT_DATA: &str = "INSUFFICIENT_DATA";

/// Which optional container-instance fields a response carries, as
/// `DescribeContainerInstances$include` (the `ContainerInstanceField` enum: `TAGS`,
/// `CONTAINER_INSTANCE_HEALTH`) selects them.
#[derive(Debug, Clone, Copy, Default)]
pub struct ContainerInstanceFields {
    pub tags: bool,
    /// Whether `ContainerInstance$healthStatus` is carried, which
    /// `CONTAINER_INSTANCE_HEALTH` is what selects.
    pub health: bool,
}

impl ContainerInstanceFields {
    /// The optional fields the CALLER of a registration supplied — its tags — which the
    /// operation that registered the instance returns, since `RegisterContainerInstance` has
    /// no `include` member to narrow them with.
    ///
    /// The health status is not among them: it is no value a caller supplies but what the
    /// agent reports about the host afterwards, which `include` is what asks for ("if this
    /// field is omitted, tags and container instance health status aren't included in the
    /// response").
    pub fn all() -> Self {
        Self {
            tags: true,
            health: false,
        }
    }

    /// The fields the `include` list of a describe request asks for. Unknown entries
    /// cannot reach here: `include` targets the closed `ContainerInstanceField` enum.
    pub fn from_include(include: Option<&Vec<String>>) -> Self {
        let mut fields = Self::default();
        for field in include.into_iter().flatten() {
            match field.as_str() {
                FIELD_TAGS => fields.tags = true,
                FIELD_CONTAINER_INSTANCE_HEALTH => fields.health = true,
                _ => {}
            }
        }
        fields
    }
}
