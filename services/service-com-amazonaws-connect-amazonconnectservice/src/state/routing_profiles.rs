// SPDX-License-Identifier: CC0-1.0

//! The routing profiles of an instance: the record `CreateRoutingProfile` writes, the
//! projection `DescribeRoutingProfile` reports, and the rule a channel's concurrency is held
//! to.
//!
//! One concern, so one file. The store hangs off the instance the routing profiles belong to,
//! the same way every other resource inside an instance is kept, so an instance's delete drops
//! its routing profiles with it.
//!
//! A routing profile names the queues its agents take contacts from and the channels they may
//! take them on. Each channel entry carries a concurrency the model documents a valid range
//! for per channel
//! (`smithy_query(query="doc",shape="MediaConcurrency",member="Concurrency")` -> "Valid Range
//! for VOICE: Minimum value of 1. Maximum value of 1. Valid Range for CHAT: Minimum value of
//! 1. Maximum value of 10. Valid Range for TASK: Minimum value of 1. Maximum value of 10."),
//! so a value outside the range of the channel it is given for describes a channel no agent
//! can work and is refused rather than stored — see [`concurrency_outside_channel_range`].

use std::collections::BTreeMap;
use std::time::SystemTime;

use crate::ops::types::{
    MediaConcurrency, RoutingProfile, RoutingProfileManualAssignmentQueueConfig,
    RoutingProfileQueueConfig, RoutingProfileQueueReference, RoutingProfileSummary,
};

use super::{tags_out, to_date_time, InstanceRecord};

/// How many routing profiles one instance holds before `CreateRoutingProfile` refuses with
/// the modelled `LimitExceededException`. The emulator's own bound on the store, for the
/// reason [`super::INSTANCE_QUOTA`] gives; released by deleting the instance.
pub const ROUTING_PROFILES_PER_INSTANCE_QUOTA: usize = 1_000;

/// The segment a routing profile's ARN adds to its instance's own: AWS publishes a routing
/// profile as `arn:…:instance/<InstanceId>/routing-profile/<RoutingProfileId>`.
pub const ROUTING_PROFILE_SEGMENT: &str = "routing-profile";

/// The page size `ListRoutingProfiles` uses when the caller sends no `MaxResults`: the value
/// its own page-size member documents
/// (`smithy_query(query="doc",shape="ListRoutingProfilesRequest",member="MaxResults")` -> "The
/// maximum number of results to return per page. The default MaxResult size is 100.").
pub const LIST_ROUTING_PROFILES_DEFAULT_PAGE_SIZE: usize = 100;

/// The name of the routing profile every new Connect instance is born with: AWS provisions a
/// new instance with one default routing profile, documented as `Basic Routing Profile`, so a
/// listing of an instance nobody has created a profile in is non-empty and the account always
/// holds a profile a user can be created under. As with the default queue and flows, the
/// requirement is the non-empty provisioned set, not this identifier.
pub const DEFAULT_ROUTING_PROFILE_NAME: &str = "Basic Routing Profile";

/// What the default routing profile reports as its `Description`.
pub const DEFAULT_ROUTING_PROFILE_DESCRIPTION: &str =
    "The default routing profile created with the Amazon Connect instance.";

/// The channel the default routing profile works, and the queue configuration's order and
/// wait: the instance's default queue is a `STANDARD` (voice) queue, so the provisioned
/// profile takes that queue's contacts on `VOICE` at the only concurrency the model admits
/// for that channel ([`CHANNEL_CONCURRENCY_RANGES`] -> VOICE 1..1), at the first position of
/// `Priority`'s own modelled range and with no added wait.
pub const DEFAULT_ROUTING_PROFILE_CHANNEL: &str = "VOICE";
/// See [`DEFAULT_ROUTING_PROFILE_CHANNEL`].
pub const DEFAULT_ROUTING_PROFILE_CONCURRENCY: i32 = 1;
/// See [`DEFAULT_ROUTING_PROFILE_CHANNEL`].
pub const DEFAULT_ROUTING_PROFILE_PRIORITY: i32 = 1;
/// See [`DEFAULT_ROUTING_PROFILE_CHANNEL`].
pub const DEFAULT_ROUTING_PROFILE_DELAY: i32 = 0;

/// The `AgentAvailabilityTimer` a routing profile created without one carries, from
/// `com.amazonaws.connect#AgentAvailabilityTimer`
/// (`smithy_query(query="shape",shape="AgentAvailabilityTimer")` -> TIME_SINCE_LAST_ACTIVITY,
/// TIME_SINCE_LAST_INBOUND): the longest-idle-time order, which is how Connect orders agents
/// unless the profile asks for the other.
pub const DEFAULT_AGENT_AVAILABILITY_TIMER: &str = "TIME_SINCE_LAST_ACTIVITY";

/// The number of contacts a channel may be configured for, per channel, as the model
/// documents it on `MediaConcurrency$Concurrency` (see this module's header): the channel, its
/// documented minimum and its documented maximum.
///
/// `EMAIL` is absent deliberately — the model documents no range of its own for it, so that
/// channel is held to its member's own modelled `@range` (`Concurrency`, 0..10), which the
/// request boundary applies.
pub const CHANNEL_CONCURRENCY_RANGES: [(&str, i32, i32); 3] =
    [("VOICE", 1, 1), ("CHAT", 1, 10), ("TASK", 1, 10)];

/// The channel of `media_concurrencies` whose `Concurrency` falls outside the range the model
/// documents for that channel ([`CHANNEL_CONCURRENCY_RANGES`]), or `None` when every entry is
/// inside its own range.
///
/// An entry carrying no `Concurrency` at all is read as the member's own modelled default of
/// `0` (`smithy_query(query="shape",shape="MediaConcurrency")` -> Concurrency default 0), so
/// it is judged by the same rule rather than slipping past it.
#[must_use]
pub fn concurrency_outside_channel_range(media_concurrencies: &[MediaConcurrency]) -> Option<&str> {
    media_concurrencies.iter().find_map(|entry| {
        let (_, minimum, maximum) = CHANNEL_CONCURRENCY_RANGES
            .iter()
            .find(|(channel, _, _)| *channel == entry.channel)?;
        let concurrency = entry.concurrency.unwrap_or_default();
        (concurrency < *minimum || concurrency > *maximum).then_some(entry.channel.as_str())
    })
}

/// One stored routing profile, inside its instance.
#[derive(Debug, Clone)]
pub struct RoutingProfileRecord {
    /// `RoutingProfileId`: this routing profile's identifier, and this record's key in the
    /// instance.
    pub id: String,
    /// `RoutingProfileArn`: the instance's own ARN plus the routing-profile segment and this
    /// identifier.
    pub arn: String,
    /// `Name`: unique within the instance, which is what makes a same-name create a
    /// duplicate.
    pub name: String,
    pub description: String,
    /// The queue a contact this profile's agents place goes out on.
    pub default_outbound_queue_id: String,
    /// The channels this profile's agents may work, and how many contacts each of them takes
    /// at once.
    pub media_concurrencies: Vec<MediaConcurrency>,
    /// The inbound queues this profile's agents take contacts from, as created. Empty for a
    /// profile created without any, whose agents can make only outbound calls.
    pub queue_configs: Vec<RoutingProfileQueueConfig>,
    /// The queues this profile's agents and supervisors may pick contacts from themselves, as
    /// created.
    pub manual_assignment_queue_configs: Vec<RoutingProfileManualAssignmentQueueConfig>,
    /// `AgentAvailabilityTimer`: the order agents of this profile are offered contacts in,
    /// [`DEFAULT_AGENT_AVAILABILITY_TIMER`] for a profile created without one.
    pub agent_availability_timer: String,
    pub tags: BTreeMap<String, String>,
    pub last_modified_time: SystemTime,
    pub last_modified_region: String,
    /// `IsDefault`: true only for the profile `CreateInstance` provisioned the instance with.
    /// A profile a caller minted is never the instance's default one.
    pub is_default: bool,
}

impl RoutingProfileRecord {
    /// The routing profile a new instance is provisioned with: the default profile, working
    /// the instance's default queue `default_outbound_queue_id` on the channel that queue
    /// serves (see [`DEFAULT_ROUTING_PROFILE_CHANNEL`]).
    ///
    /// Stored exactly like a client-created profile — a minted id, the instance-scoped ARN
    /// built from it, `now` as its modification instant — so `DescribeRoutingProfile` and
    /// `ListRoutingProfiles` answer for it out of the store and deleting it (or the instance)
    /// drops it.
    #[must_use]
    pub fn instance_default(
        id: String,
        arn: String,
        default_outbound_queue_id: String,
        now: SystemTime,
        region: String,
    ) -> Self {
        let queue_reference = RoutingProfileQueueReference {
            queue_id: default_outbound_queue_id.clone(),
            channel: DEFAULT_ROUTING_PROFILE_CHANNEL.to_string(),
        };
        Self {
            id,
            arn,
            name: DEFAULT_ROUTING_PROFILE_NAME.to_string(),
            description: DEFAULT_ROUTING_PROFILE_DESCRIPTION.to_string(),
            default_outbound_queue_id,
            media_concurrencies: vec![MediaConcurrency {
                channel: DEFAULT_ROUTING_PROFILE_CHANNEL.to_string(),
                concurrency: Some(DEFAULT_ROUTING_PROFILE_CONCURRENCY),
                cross_channel_behavior: None,
                workload_type_concurrencies: None,
            }],
            queue_configs: vec![RoutingProfileQueueConfig {
                queue_reference,
                priority: DEFAULT_ROUTING_PROFILE_PRIORITY,
                delay: DEFAULT_ROUTING_PROFILE_DELAY,
            }],
            manual_assignment_queue_configs: Vec::new(),
            agent_availability_timer: DEFAULT_AGENT_AVAILABILITY_TIMER.to_string(),
            tags: BTreeMap::new(),
            last_modified_time: now,
            last_modified_region: region,
            is_default: true,
        }
    }

    /// The queues this profile is associated with, each named once and in ascending
    /// identifier order: a queue reached on two channels is ONE associated queue, so the list
    /// is the distinct identifiers its queue configurations name.
    #[must_use]
    pub fn associated_queue_ids(configs: &[RoutingProfileQueueConfig]) -> Vec<String> {
        let unique: std::collections::BTreeSet<&str> = configs
            .iter()
            .map(|config| config.queue_reference.queue_id.as_str())
            .collect();
        unique.into_iter().map(str::to_string).collect()
    }

    /// The same count for the queues a profile's agents pick contacts from themselves.
    #[must_use]
    pub fn associated_manual_assignment_queue_ids(
        configs: &[RoutingProfileManualAssignmentQueueConfig],
    ) -> Vec<String> {
        let unique: std::collections::BTreeSet<&str> = configs
            .iter()
            .map(|config| config.queue_reference.queue_id.as_str())
            .collect();
        unique.into_iter().map(str::to_string).collect()
    }

    /// The modelled `RoutingProfileSummary` shape a listing of an instance's routing profiles
    /// reports for this record: the same STORED facts
    /// [`RoutingProfileRecord::to_routing_profile`] answers a read with, narrowed to the
    /// members the summary shape declares
    /// (`smithy_query(query="shape",shape="RoutingProfileSummary")` -> `Id`, `Arn`, `Name`,
    /// `LastModifiedTime`, `LastModifiedRegion`), so a summary can never disagree with the
    /// read of the same identifier.
    #[must_use]
    pub fn to_summary(&self) -> RoutingProfileSummary {
        RoutingProfileSummary {
            id: Some(self.id.clone()),
            arn: Some(self.arn.clone()),
            name: Some(self.name.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
        }
    }

    /// The modelled `RoutingProfile` shape `DescribeRoutingProfile` returns for this record,
    /// inside the `instance` holding it.
    ///
    /// `AssociatedQueueIds` and `AssociatedManualAssignmentQueueIds` are left out: the
    /// operation documents that it "does not populate AssociatedQueueIds in its response"
    /// (`smithy_query(query="operation",operation="DescribeRoutingProfile")`), and names
    /// `SearchRoutingProfiles` as the one that does. The counts beside them ARE reported, and
    /// they are derived from the stored configurations rather than kept beside them, so a read
    /// can never disagree with the configurations the profile holds.
    #[must_use]
    pub fn to_routing_profile(&self, instance: &InstanceRecord) -> RoutingProfile {
        RoutingProfile {
            instance_id: Some(instance.id.clone()),
            name: Some(self.name.clone()),
            routing_profile_arn: Some(self.arn.clone()),
            routing_profile_id: Some(self.id.clone()),
            description: Some(self.description.clone()),
            media_concurrencies: Some(self.media_concurrencies.clone()),
            default_outbound_queue_id: Some(self.default_outbound_queue_id.clone()),
            tags: tags_out(&self.tags),
            number_of_associated_queues: Some(
                Self::associated_queue_ids(&self.queue_configs).len() as i64,
            ),
            number_of_associated_manual_assignment_queues: Some(
                Self::associated_manual_assignment_queue_ids(&self.manual_assignment_queue_configs)
                    .len() as i64,
            ),
            // The users of a routing profile are the users of its instance that take their
            // contacts under it, counted off the instance's own user records rather than kept
            // beside the profile, so the count can never disagree with the users the store
            // holds.
            number_of_associated_users: Some(
                instance.users_of_routing_profile(&self.id) as i64
            ),
            agent_availability_timer: Some(self.agent_availability_timer.clone()),
            last_modified_time: Some(to_date_time(self.last_modified_time)),
            last_modified_region: Some(self.last_modified_region.clone()),
            // Only the profile the instance was provisioned with is its default one; a profile
            // a caller minted never is.
            is_default: self.is_default,
            associated_queue_ids: None,
            associated_manual_assignment_queue_ids: None,
        }
    }
}

impl InstanceRecord {
    /// The id of this instance's routing profile called `name`, if it has one. A routing
    /// profile's name is unique within its instance, which is what makes a same-name create a
    /// duplicate.
    #[must_use]
    pub fn routing_profile_id_named(&self, name: &str) -> Option<&str> {
        self.routing_profiles
            .values()
            .find(|profile| profile.name == name)
            .map(|profile| profile.id.as_str())
    }

    /// The ARN a routing profile of this instance carries: the instance's own ARN plus the
    /// routing-profile segment and the profile's identifier.
    #[must_use]
    pub fn routing_profile_arn(&self, routing_profile_id: &str) -> String {
        format!("{}/{ROUTING_PROFILE_SEGMENT}/{routing_profile_id}", self.arn)
    }

    /// The first queue identifier of `queue_ids` this instance holds no queue for, or `None`
    /// when it holds every one of them.
    ///
    /// A routing profile's queues are the INSTANCE's queues, so a profile may only name ones
    /// that exist: one read, used for the default outbound queue and for every queue
    /// configuration alike, so the create cannot accept a reference one of its readers would
    /// not resolve.
    #[must_use]
    pub fn first_unknown_queue<'ids>(
        &self,
        queue_ids: impl IntoIterator<Item = &'ids str>,
    ) -> Option<&'ids str> {
        queue_ids
            .into_iter()
            .find(|queue_id| !self.queues.contains_key(*queue_id))
    }
}
