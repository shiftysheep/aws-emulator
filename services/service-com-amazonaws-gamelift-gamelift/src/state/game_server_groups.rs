// SPDX-License-Identifier: CC0-1.0

//! The GAME SERVER GROUPS this service manages for FleetIQ game hosting, and the Amazon EC2
//! Auto Scaling group each one is LINKED to.
//!
//! `CreateGameServerGroup`'s own doc states what the resource is: "[t]his operation creates
//! the game server group, creates an Auto Scaling group in your Amazon Web Services account,
//! and establishes a link between the two groups". So a group this service reports is backed
//! by two records — the group itself, held here, and an Auto Scaling group held by the service
//! that OWNS Auto Scaling groups, created through that service's own
//! `CreateAutoScalingGroup` over the in-process callback ([`provision_auto_scaling_group`])
//! and never copied into a store of this service's own. The identifier the group reports for
//! it is the ARN that service minted and answered, read back from its own
//! `DescribeAutoScalingGroups`.
//!
//! The link is by NAME: `CreateGameServerGroupInput$GameServerGroupName` is "used to generate
//! unique ARN identifiers for the Amazon EC2 Auto Scaling group and the Amazon GameLift
//! Servers FleetIQ game server group", so the Auto Scaling group carries the name the game
//! server group was created under, and a client that reads one can address the other.
//!
//! LOCK ORDER: [`provision_auto_scaling_group`] reaches another service's store (through the
//! callback, which routes the request there), so it must be called with NO guard of this
//! service's store held — the same discipline as this service's other reaches into another
//! store ([`crate::state::provision_build_upload_bucket`]).

use std::collections::HashMap;
use std::time::{Duration, SystemTime};

use crate::ops::types::{
    GameServerGroup, GameServerGroupAutoScalingPolicy, InstanceDefinition,
    LaunchTemplateSpecification, Tag,
};
use crate::state::{gamelift_arn, to_date_time, ComAmazonawsGameliftGameliftState};

/// `GameServerGroupStatus` values this slice uses (`smithy_query
/// shape=GameServerGroupStatus`), as `GameServerGroup$Status` documents them: "`NEW` --
/// Amazon GameLift Servers FleetIQ has validated the `CreateGameServerGroup()` request."
pub const GAME_SERVER_GROUP_STATUS_NEW: &str = "NEW";
/// "`ACTIVE` - The game server group has been successfully created."
pub const GAME_SERVER_GROUP_STATUS_ACTIVE: &str = "ACTIVE";
/// "`ERROR` - The asynchronous processes of activating or deleting a game server group has
/// failed, resulting in an error state."
pub const GAME_SERVER_GROUP_STATUS_ERROR: &str = "ERROR";
/// "`DELETE_SCHEDULED` - A request to delete the game server group has been received."
pub const GAME_SERVER_GROUP_STATUS_DELETE_SCHEDULED: &str = "DELETE_SCHEDULED";
/// "`DELETING` - Amazon GameLift Servers FleetIQ has received a valid
/// `DeleteGameServerGroup()` request and is processing it. Amazon GameLift Servers FleetIQ must
/// first complete and release hosts before it deletes the Auto Scaling group and the game
/// server group."
pub const GAME_SERVER_GROUP_STATUS_DELETING: &str = "DELETING";

/// The delete a request that states no `DeleteOption` performs.
///
/// `DeleteGameServerGroupInput$DeleteOption`: "`SAFE_DELETE` – (default) Terminates the game
/// server group and Amazon EC2 Auto Scaling group only when it has no game servers that are in
/// `UTILIZED` status."
pub const DEFAULT_DELETE_OPTION: &str = "SAFE_DELETE";

/// The delete option that keeps the Auto Scaling group the group is linked to.
///
/// `DeleteGameServerGroupInput$DeleteOption`: "`RETAIN` – Does a safe delete of the game server
/// group but retains the Amazon EC2 Auto Scaling group as is."
pub const DELETE_OPTION_RETAIN: &str = "RETAIN";

/// The statuses a game server group may be deleted FROM.
///
/// `DeleteGameServerGroup`'s own doc: "Game server groups can only be deleted if they are in
/// `ACTIVE` or `ERROR` status."
pub const DELETABLE_GAME_SERVER_GROUP_STATUSES: [&str; 2] = [
    GAME_SERVER_GROUP_STATUS_ACTIVE,
    GAME_SERVER_GROUP_STATUS_ERROR,
];

/// The balancing strategy a group that names none is created with.
///
/// `BalancingStrategy`'s own doc marks it: "`SPOT_PREFERRED` - (default value) Spot Instances
/// are used whenever available in the game server group."
pub const DEFAULT_BALANCING_STRATEGY: &str = "SPOT_PREFERRED";

/// The protection policy a group that names none is created with.
///
/// `GameServerProtectionPolicy`'s own doc: "This property is set to `NO_PROTECTION` by
/// default."
pub const DEFAULT_GAME_SERVER_PROTECTION_POLICY: &str = "NO_PROTECTION";

/// The capacity weight an instance definition that states none carries.
///
/// `InstanceDefinitions`' own doc: "You can optionally specify capacity weighting for each
/// instance type. If no weight value is specified for an instance type, it is set to the
/// default value `"1"`." So the weight is a value the SERVICE decided, and every read of the
/// group reports it.
pub const DEFAULT_INSTANCE_WEIGHT: &str = "1";

/// The most game server groups this store holds for the account.
///
/// Each group lives until it is deleted and carries an Auto Scaling group with it, so the
/// quota is what keeps the store bounded as well as what makes the modelled
/// `LimitExceededException` reachable. Amazon GameLift Servers publishes no figure for it, so
/// this is the bound this store keeps — the same one its other account-wide collections keep
/// ([`crate::state::MAX_FLEETS_PER_ACCOUNT`]).
pub const MAX_GAME_SERVER_GROUPS_PER_ACCOUNT: usize = 100;

/// The ARN segment a game server group's ARN carries, from the modelled pattern
/// `^arn:.*:gameservergroup\/[a-zA-Z0-9-\.]*$` (`smithy_query shape=GameServerGroupArn`).
pub const GAME_SERVER_GROUP_ARN_KIND: &str = "gameservergroup";

/// A game server group, as `CreateGameServerGroup` persisted it.
#[derive(Debug, Clone)]
pub struct GameServerGroupRecord {
    pub game_server_group_name: String,
    pub game_server_group_arn: String,
    pub role_arn: String,
    pub instance_definitions: Vec<InstanceDefinition>,
    pub balancing_strategy: String,
    pub game_server_protection_policy: String,
    /// The Amazon EC2 launch template the linked Auto Scaling group launches its instances
    /// from, as the create named it. Held because the FleetIQ properties an update changes —
    /// the instance definitions and the balancing strategy — are carried on that group's MIXED
    /// INSTANCES POLICY, which names the launch template beside them
    /// ([`update_auto_scaling_group_capacity_mix`]).
    pub launch_template: LaunchTemplateSpecification,
    /// The ARN of the Auto Scaling group this group is linked to, as the service that owns
    /// that group answered it — `None` until that group has been created.
    pub auto_scaling_group_arn: Option<String>,
    pub status: String,
    pub status_reason: Option<String>,
    /// The activities currently suspended for this group, or `None` for a group neither
    /// `SuspendGameServerGroup` nor `ResumeGameServerGroup` has been called on: that group has no
    /// list of suspended activities yet, while one either of them has left behind HAS a list,
    /// empty where it suspends nothing.
    ///
    /// `GameServerGroup$SuspendedActions` tells the two apart itself — "[i]f this property is
    /// empty, all activities are occurring" can only be read off a list that REACHES the caller
    /// — and the recorded answers of this service carry the member as a present but empty array
    /// for a group that currently suspends nothing, past the `@length(1..1)` the list shape
    /// declares.
    pub suspended_actions: Option<Vec<String>>,
    /// The size bounds the group was created with, which are the Auto Scaling group's own.
    pub min_size: i32,
    pub max_size: i32,
    pub tags: Vec<Tag>,
    pub region: String,
    pub creation_time: SystemTime,
    pub last_updated_time: SystemTime,
    /// When the activation this group is in the middle of comes due, or `None` for a group
    /// whose status has settled ([`settle_due_activations`]).
    pub active_at: Option<SystemTime>,
    /// Why the activation failed, for a group whose Auto Scaling group could not be created:
    /// what it settles into `ERROR` with.
    pub activation_failure: Option<String>,
    /// When the deletion this group is in the middle of begins releasing its hosts, or `None`
    /// for a group with no deletion scheduled ([`settle_due_deletions`]).
    pub deleting_at: Option<SystemTime>,
    /// When the record a deletion "permanently deletes" leaves this store, or `None` for a
    /// group that is not being deleted.
    pub deleted_at: Option<SystemTime>,
    /// Why one of the delete operations failed, for a group whose Auto Scaling group could not
    /// be released: what it settles into `ERROR` with instead of being deleted.
    pub deletion_failure: Option<String>,
}

impl GameServerGroupRecord {
    /// The group as the model reports it, so every operation that answers one answers the
    /// same projection of the stored record.
    pub fn to_modelled(&self) -> GameServerGroup {
        GameServerGroup {
            game_server_group_name: Some(self.game_server_group_name.clone()),
            game_server_group_arn: Some(self.game_server_group_arn.clone()),
            role_arn: Some(self.role_arn.clone()),
            instance_definitions: Some(self.instance_definitions.clone()),
            balancing_strategy: Some(self.balancing_strategy.clone()),
            game_server_protection_policy: Some(self.game_server_protection_policy.clone()),
            // `CreateGameServerGroupOutput$GameServerGroup`: "The Amazon EC2 Auto Scaling
            // group ARN is initially null, since the group has not yet been created. This
            // value is added once the game server group status reaches ACTIVE."
            // A group that has not reached `ACTIVE` yet reports none; one that has keeps
            // reporting the identifier its linked group was created under, the deletion that
            // group is being released by included.
            auto_scaling_group_arn: match self.status.as_str() {
                GAME_SERVER_GROUP_STATUS_NEW => None,
                _ => self.auto_scaling_group_arn.clone(),
            },
            status: Some(self.status.clone()),
            status_reason: self.status_reason.clone(),
            // "A list of activities that are currently suspended for this game server group.
            // If this property is empty, all activities are occurring" — so the list a group HAS
            // is reported whether or not it is empty (the recorded answers carry the empty one as
            // a present array, past the `@length(1..1)` the list shape declares), and the group
            // that has no list at all is the one whose activities have never been suspended or
            // resumed.
            suspended_actions: self.suspended_actions.clone(),
            creation_time: Some(to_date_time(self.creation_time)),
            last_updated_time: Some(to_date_time(self.last_updated_time)),
        }
    }

    /// SUSPEND `actions` on this group: every activity the request names is listed among the
    /// group's suspended activities from now on, and the group counts as updated.
    ///
    /// `SuspendGameServerGroup`'s own doc: "To suspend activity, specify a game server group ARN
    /// and the type of activity to be suspended. If successful, a `GameServerGroup` object is
    /// returned showing that the activity is listed in `SuspendedActions`." An activity already
    /// suspended is not listed twice — the list reports WHICH activities are suspended, not how
    /// often each was asked for — and a group that had no list at all has one from here on,
    /// since the answer has to SHOW the activity listed in it.
    pub fn suspend_actions(&mut self, actions: &[String], now: SystemTime) {
        let suspended = self.suspended_actions.get_or_insert_with(Vec::new);
        for action in actions {
            if !suspended.iter().any(|held| held == action) {
                suspended.push(action.clone());
            }
        }
        self.last_updated_time = now;
    }

    /// RESUME `actions` on this group: every activity the request names stops being listed, and
    /// the group counts as updated.
    ///
    /// `ResumeGameServerGroup`'s own doc: "To resume activity, specify a game server group ARN
    /// and the type of activity to be resumed. If successful, a `GameServerGroup` object is
    /// returned showing that the resumed activity is no longer listed in `SuspendedActions`."
    /// An activity that was not suspended is simply not listed either way — and the group's list
    /// is there to be read from here on, empty where it suspends nothing, since that is what
    /// shows the activity is no longer in it.
    pub fn resume_actions(&mut self, actions: &[String], now: SystemTime) {
        self.suspended_actions
            .get_or_insert_with(Vec::new)
            .retain(|held| !actions.iter().any(|action| action == held));
        self.last_updated_time = now;
    }
}

/// The ARN of the game server group `name`:
/// `arn:aws:gamelift:<region>:<account>:gameservergroup/<name>`, the form the modelled
/// `GameServerGroupArn` pattern states.
pub fn game_server_group_arn(region: &str, name: &str) -> String {
    gamelift_arn(region, &format!("{GAME_SERVER_GROUP_ARN_KIND}/{name}"))
}

/// The NAME the `GameServerGroupNameOrArn` `name_or_arn` selects: an ARN's resource id "matches
/// the `GameServerGroupName` value", so either form names the same group.
pub fn game_server_group_name_of(name_or_arn: &str) -> &str {
    match name_or_arn.starts_with("arn:") {
        true => name_or_arn.rsplit('/').next().unwrap_or(name_or_arn),
        false => name_or_arn,
    }
}

/// What the service answers when this store holds no group under the `GameServerGroupNameOrArn`
/// an operation was asked to act on — the message of the modelled `NotFoundException` ("The
/// resource was either not created yet or deleted").
///
/// The one variable part is the group's own ARN, rendered in the Region the request was served
/// in ([`game_server_group_arn`]) however the caller selected the group: `GameServerGroupNameOrArn`
/// is "[a] unique identifier for the game server group[; u]se either the name or ARN value", and
/// both forms name the same group, so the refusal reports the one identifier a client can address
/// the missing group by rather than echoing the form the request happened to use.
pub fn game_server_group_not_found_message(region: &str, name_or_arn: &str) -> String {
    format!(
        "Game server group {} does not exists on account",
        game_server_group_arn(region, game_server_group_name_of(name_or_arn))
    )
}

/// What the service answers when a group is asked to be deleted from a status it cannot be
/// deleted from — the message of the modelled `InvalidRequestException` ("[o]ne or more
/// parameter values in the request are invalid").
///
/// The fixed part is the rule `DeleteGameServerGroup` states, "Game server groups can only be
/// deleted if they are in ACTIVE or ERROR status"; the variable parts are the identifier the
/// CALLER supplied and the status the stored group is really in.
pub fn game_server_group_not_deletable_message(name_or_arn: &str, status: &str) -> String {
    format!(
        "Game server group {name_or_arn} is in {status} status and cannot be deleted. Game \
         server groups can only be deleted if they are in ACTIVE or ERROR status."
    )
}

/// What the service answers when an `InstanceDefinitions` list names one instance type more
/// than once — the message of the modelled `InvalidRequestException` ("[o]ne or more parameter
/// values in the request are invalid").
///
/// The fixed part is the rule `InstanceDefinitions` states, "[t]he instance definitions must
/// specify at least two different instance types"; the one variable part is the type the
/// request repeated. Shared by every operation that takes a definitions list, so the create and
/// the update of a group cannot word the same refusal two ways.
pub fn repeated_instance_type_message(instance_type: &str) -> String {
    format!(
        "InstanceDefinitions names the instance type {instance_type} more than once; the \
         definitions must specify at least two different instance types."
    )
}

/// The instance type an `InstanceDefinitions` list names more than once, or `None` when every
/// type in it is distinct.
///
/// `InstanceDefinitions`' own doc: "The instance definitions must specify at least two
/// different instance types", so a list naming one type twice does not define two.
pub fn repeated_instance_type(definitions: &[InstanceDefinition]) -> Option<&str> {
    definitions
        .iter()
        .enumerate()
        .find(|(index, definition)| {
            definitions[..*index]
                .iter()
                .any(|earlier| earlier.instance_type == definition.instance_type)
        })
        .map(|(_, definition)| definition.instance_type.as_str())
}

/// The instance definitions as the group STORES them: every definition the request carried,
/// each with the capacity weight it stated or the default weight the service applies to one
/// that stated none ([`DEFAULT_INSTANCE_WEIGHT`]).
pub fn stored_instance_definitions(definitions: &[InstanceDefinition]) -> Vec<InstanceDefinition> {
    definitions
        .iter()
        .map(|definition| InstanceDefinition {
            instance_type: definition.instance_type.clone(),
            weighted_capacity: Some(
                definition
                    .weighted_capacity
                    .clone()
                    .unwrap_or_else(|| DEFAULT_INSTANCE_WEIGHT.to_string()),
            ),
        })
        .collect()
}

/// Settle every group whose activation the clock has already made due: one whose Auto Scaling
/// group was created reaches `ACTIVE`, one whose activation failed reaches `ERROR` with the
/// reason it failed.
///
/// Called from [`crate::state::ComAmazonawsGameliftGameliftState::tick`], so every handler
/// reads the state the service would be in at that instant whether or not anybody called in
/// between.
pub fn settle_due_activations(
    groups: &mut HashMap<String, GameServerGroupRecord>,
    now: SystemTime,
) {
    for group in groups.values_mut() {
        let Some(due) = group.active_at.filter(|due| now >= *due) else {
            continue;
        };
        match group.activation_failure.take() {
            Some(reason) => {
                group.status = GAME_SERVER_GROUP_STATUS_ERROR.to_string();
                group.status_reason = Some(reason);
            }
            None => group.status = GAME_SERVER_GROUP_STATUS_ACTIVE.to_string(),
        }
        group.active_at = None;
        // The status change is a change TO the group, and it came due at `due` rather than at
        // the instant a caller happened to look.
        group.last_updated_time = due;
    }
}

/// Carry every deletion the clock has already made due one step further: a group whose hosts
/// are being released reaches `DELETING`, a group whose Auto Scaling group could not be
/// released reaches `ERROR` with the reason instead, and a group whose deletion has completed
/// leaves the store.
///
/// `DeleteGameServerGroup` "[t]erminates a game server group and permanently deletes the game
/// server group record": "[i]f the delete request is successful, a series of operations are
/// kicked off. The game server group status is changed to `DELETE_SCHEDULED` [...] Once all
/// game servers in the game server group are deregistered, Amazon GameLift Servers FleetIQ can
/// begin deleting resources. If any of the delete operations fail, the game server group is
/// placed in `ERROR` status."
///
/// Called from [`crate::state::ComAmazonawsGameliftGameliftState::tick`], so every handler
/// reads the state the service would be in at that instant whether or not anybody called in
/// between.
pub fn settle_due_deletions(groups: &mut HashMap<String, GameServerGroupRecord>, now: SystemTime) {
    groups.retain(|_, group| {
        if let Some(due) = group.deleting_at.filter(|due| now >= *due) {
            group.deleting_at = None;
            group.last_updated_time = due;
            match group.deletion_failure.take() {
                // "If any of the delete operations fail, the game server group is placed in
                // ERROR status" — so the record stays, in that status, rather than going.
                Some(reason) => {
                    group.status = GAME_SERVER_GROUP_STATUS_ERROR.to_string();
                    group.status_reason = Some(reason);
                    group.deleted_at = None;
                }
                None => group.status = GAME_SERVER_GROUP_STATUS_DELETING.to_string(),
            }
        }
        // "DELETED - The game server group has been successfully deleted": the record this
        // operation "permanently deletes" is gone from that instant on, so the group is no
        // longer a group any read of this store answers.
        !group.deleted_at.is_some_and(|due| now >= due)
    });
}

impl ComAmazonawsGameliftGameliftState {
    /// Every stored game server group, oldest first, so a paginated walk over them is stable
    /// across calls.
    ///
    /// `ListGameServerGroups` documents no order for the groups it reports ("Lists game server
    /// groups"), so any total order serves it; a stable one is what lets a `NextToken` resume
    /// where the previous page ended instead of skipping or repeating a group. A group's name
    /// is the key this store holds it under and so is unique, which breaks a tie between two
    /// groups created at the same instant.
    pub fn game_server_groups_in_order(&self) -> Vec<&GameServerGroupRecord> {
        let mut groups: Vec<&GameServerGroupRecord> = self.game_server_groups.values().collect();
        groups.sort_by(|left, right| {
            left.creation_time.cmp(&right.creation_time).then_with(|| {
                left.game_server_group_name
                    .cmp(&right.game_server_group_name)
            })
        });
        groups
    }
}

/// What the Auto Scaling group a game server group is linked to is created WITH: the group's
/// own name and size bounds, the launch template its instances come up from, the instance
/// types its capacity may be spread over, and where those instances are placed.
#[derive(Debug)]
pub struct AutoScalingGroupSpec<'request> {
    /// The name BOTH groups carry (see this module's own documentation).
    pub group_name: &'request str,
    /// The Region the create was served in, which is the Region both groups live in.
    pub region: &'request str,
    pub min_size: i32,
    pub max_size: i32,
    pub launch_template: &'request LaunchTemplateSpecification,
    pub instance_definitions: &'request [InstanceDefinition],
    pub balancing_strategy: &'request str,
    /// `VpcSubnets`: "A list of virtual private cloud (VPC) subnets to use with instances in
    /// the game server group. By default, all Amazon GameLift Servers FleetIQ-supported
    /// Availability Zones are used."
    pub vpc_subnets: Option<&'request [String]>,
    /// The target-tracking policy the group's capacity is scaled by, for a request that asked
    /// for one.
    pub auto_scaling_policy: Option<&'request GameServerGroupAutoScalingPolicy>,
}

/// The metric namespace the FleetIQ scaling policy tracks its metric in: the namespace Amazon
/// GameLift Servers publishes its own metrics under, which is the service's own ARN namespace
/// under the `AWS/` prefix every AWS namespace carries.
const FLEET_IQ_METRIC_NAMESPACE: &str = "AWS/GameLift";

/// The metric the scaling policy tracks, named by `AutoScalingPolicy`'s own doc: "The scaling
/// policy uses the metric `"PercentUtilizedGameServers"` to maintain a buffer of idle game
/// servers that can immediately accommodate new games and players."
const PERCENT_UTILIZED_GAME_SERVERS: &str = "PercentUtilizedGameServers";

/// The statistic the tracked metric is aggregated by: a percentage held at a target value is
/// tracked on its average over the period, the statistic a utilisation metric is read with.
const METRIC_STATISTIC_AVERAGE: &str = "Average";

/// The dimension the tracked metric is published per: the group the utilisation is measured
/// for, which is what makes the policy track THIS group's own series.
const GAME_SERVER_GROUP_DIMENSION: &str = "GameServerGroupName";

/// The longest reason a failed activation reports, from the modelled
/// `GameServerGroup$StatusReason` (`NonZeroAndMaxString`, len 1..1024).
const MAX_STATUS_REASON_LENGTH: usize = 1024;

/// How long this service waits for ONE call into the service that owns Auto Scaling groups to
/// answer, before it treats that call as unanswered.
///
/// The call is served in-process, so an answer that is coming at all arrives in milliseconds:
/// this bound is generous for every one of them, and is here so that a peer which does not
/// answer settles the group in `ERROR` with a reason instead of holding the caller's own call
/// open for as long as it takes. The chosen span is this service's, not a duration either model
/// states. The SDK client cannot be given the bound itself — its timeout layer needs an async
/// sleep implementation this in-process client is not configured with — so each call is bounded
/// where it is awaited.
const PEER_CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// What a call into that service reports when it does not answer within [`PEER_CALL_TIMEOUT`].
fn unanswered_peer_detail() -> String {
    format!(
        "Amazon EC2 Auto Scaling did not answer within {} seconds",
        PEER_CALL_TIMEOUT.as_secs()
    )
}

/// CREATE the Auto Scaling group this game server group is linked to, and answer the ARN the
/// service that owns it minted — or the reason it could not be created, which is what the
/// group settles into `ERROR` with.
///
/// The group is a resource of the service that OWNS Auto Scaling groups, so it is created by
/// calling that service's own `CreateAutoScalingGroup` over the in-process callback: the
/// instances it launches, the launch template it resolves and the quotas it keeps are then
/// that service's, and a client reading the group reads the one it really holds. Nothing about
/// the group is written into a store of this service's own, and the ARN is READ BACK from that
/// service's own `DescribeAutoScalingGroups` rather than derived here.
///
/// Called with NO guard of this service's store held (see this module's own documentation).
pub async fn provision_auto_scaling_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    spec: &AutoScalingGroupSpec<'_>,
) -> Result<String, String> {
    let Some(endpoint) = peer_endpoint(spec.region) else {
        return Err(failure_reason(&format!(
            "{} is not a Region Amazon EC2 Auto Scaling is reachable in",
            spec.region
        )));
    };
    let autoscaling = autoscaling_client(ctx, &endpoint, spec.region);

    let mut created = autoscaling
        .create_auto_scaling_group()
        .auto_scaling_group_name(spec.group_name)
        .min_size(spec.min_size)
        .max_size(spec.max_size)
        // The game server group's instance definitions are the types its capacity is spread
        // over, so the Auto Scaling group launches through a MIXED INSTANCES POLICY: that is
        // where a group states several types, their capacity weights and how it buys Spot and
        // On-Demand capacity.
        .mixed_instances_policy(mixed_instances_policy(
            spec.launch_template,
            spec.instance_definitions,
            spec.balancing_strategy,
        ));
    created = match spec.vpc_subnets {
        // "A list of virtual private cloud (VPC) subnets to use with instances in the game
        // server group": the subnets are where the Auto Scaling group places its instances.
        Some(subnets) if !subnets.is_empty() => created.vpc_zone_identifier(subnets.join(",")),
        // "By default, all Amazon GameLift Servers FleetIQ-supported Availability Zones are
        // used" — the Region's own zones, named the one way this emulator names them
        // (`service_common::aws_availability_zones`).
        _ => created.set_availability_zones(Some(
            ::service_common::aws_availability_zones::availability_zones(spec.region),
        )),
    };
    let answered = ::tokio::time::timeout(PEER_CALL_TIMEOUT, created.send()).await;
    match answered {
        Ok(Err(error)) => {
            return Err(failure_reason(&format!(
                "the Auto Scaling group {} could not be created: {}",
                spec.group_name,
                service_error_detail(&error)
            )))
        }
        Err(_unanswered) => {
            return Err(failure_reason(&format!(
                "the Auto Scaling group {} could not be created: {}",
                spec.group_name,
                unanswered_peer_detail()
            )))
        }
        Ok(Ok(_)) => {}
    }

    // "These settings are used to add an Auto Scaling policy when creating the corresponding
    // Auto Scaling group" (`GameServerGroupAutoScalingPolicy`): the policy belongs to the Auto
    // Scaling group, so it is put there through that service's own operation.
    if let Some(policy) = spec.auto_scaling_policy {
        let mut put = autoscaling
            .put_scaling_policy()
            .auto_scaling_group_name(spec.group_name)
            .policy_name(spec.group_name)
            .policy_type(TARGET_TRACKING_POLICY_TYPE)
            .target_tracking_configuration(target_tracking_configuration(spec.group_name, policy));
        if let Some(warmup) = policy.estimated_instance_warmup {
            put = put.estimated_instance_warmup(warmup);
        }
        let answered = ::tokio::time::timeout(PEER_CALL_TIMEOUT, put.send()).await;
        match answered {
            Ok(Err(error)) => {
                return Err(failure_reason(&format!(
                    "the scaling policy of the Auto Scaling group {} could not be created: {}",
                    spec.group_name,
                    service_error_detail(&error)
                )))
            }
            Err(_unanswered) => {
                return Err(failure_reason(&format!(
                    "the scaling policy of the Auto Scaling group {} could not be created: {}",
                    spec.group_name,
                    unanswered_peer_detail()
                )))
            }
            Ok(Ok(_)) => {}
        }
    }

    // The identifier the game server group reports for its Auto Scaling group is the one that
    // service minted, read back from its own report of the group.
    let described = ::tokio::time::timeout(
        PEER_CALL_TIMEOUT,
        autoscaling
            .describe_auto_scaling_groups()
            .auto_scaling_group_names(spec.group_name)
            .send(),
    )
    .await
    .map_err(|_unanswered| {
        failure_reason(&format!(
            "the Auto Scaling group {} could not be read back: {}",
            spec.group_name,
            unanswered_peer_detail()
        ))
    })?
    .map_err(|error| {
        failure_reason(&format!(
            "the Auto Scaling group {} could not be read back: {}",
            spec.group_name,
            service_error_detail(&error)
        ))
    })?;
    described
        .auto_scaling_groups
        .into_iter()
        .flatten()
        .find(|group| group.auto_scaling_group_name() == Some(spec.group_name))
        .and_then(|group| group.auto_scaling_group_arn)
        .ok_or_else(|| {
            failure_reason(&format!(
                "Amazon EC2 Auto Scaling reported no group named {}",
                spec.group_name
            ))
        })
}

/// RELEASE the Auto Scaling group this game server group is linked to, in the service that owns
/// it — or answer the reason it could not be released, which is what the group settles into
/// `ERROR` with.
///
/// `DeleteGameServerGroup` deletes "[t]he corresponding Auto Scaling group" along with the game
/// server group and "[a]ll game servers that are currently running in the group", and
/// `GameServerGroup$Status` states the order it does it in: FleetIQ "must first complete and
/// release hosts before it deletes the Auto Scaling group and the game server group". The group
/// is a resource of the service that OWNS Auto Scaling groups, so it is deleted by calling that
/// service's own `DeleteAutoScalingGroup` over the in-process callback — and with the hosts
/// already released, which is that operation's own `ForceDelete` ("the group is to be deleted
/// along with all instances associated with the group"): a game server group's instances are
/// ended by the delete rather than left for the caller to scale in first.
///
/// Called with NO guard of this service's store held (see this module's own documentation).
pub async fn release_auto_scaling_group(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    group_name: &str,
) -> Result<(), String> {
    let Some(endpoint) = peer_endpoint(region) else {
        return Err(failure_reason(&format!(
            "{region} is not a Region Amazon EC2 Auto Scaling is reachable in"
        )));
    };
    ::tokio::time::timeout(
        PEER_CALL_TIMEOUT,
        autoscaling_client(ctx, &endpoint, region)
            .delete_auto_scaling_group()
            .auto_scaling_group_name(group_name)
            .force_delete(true)
            .send(),
    )
    .await
    .map_err(|_unanswered| {
        failure_reason(&format!(
            "the Auto Scaling group {group_name} could not be deleted: {}",
            unanswered_peer_detail()
        ))
    })?
    .map(|_| ())
    .map_err(|error| {
        failure_reason(&format!(
            "the Auto Scaling group {group_name} could not be deleted: {}",
            service_error_detail(&error)
        ))
    })
}

/// What an update of a game server group's FleetIQ properties restates on the Auto Scaling group
/// it is linked to: the types its capacity may be spread over, their weights, and how it buys
/// Spot and On-Demand capacity — all three carried on that group's MIXED INSTANCES POLICY, which
/// names the launch template the group launches from beside them.
#[derive(Debug)]
pub struct LinkedCapacityMix<'request> {
    /// The name BOTH groups carry (see this module's own documentation).
    pub group_name: &'request str,
    /// The Region both groups live in.
    pub region: &'request str,
    pub launch_template: &'request LaunchTemplateSpecification,
    pub instance_definitions: &'request [InstanceDefinition],
    pub balancing_strategy: &'request str,
}

/// RESTATE the capacity mix of the Auto Scaling group a game server group is linked to, in the
/// service that owns it — or answer the reason it could not be restated.
///
/// `UpdateGameServerGroup`'s `InstanceDefinitions` is "[a]n updated list of Amazon EC2 instance
/// types to use in the Auto Scaling group", and `BalancingStrategy` states how that group buys
/// Spot and On-Demand capacity, so an update of either has to reach the group that launches the
/// instances: it is a resource of the service that OWNS Auto Scaling groups, reached through that
/// service's own `UpdateAutoScalingGroup` over the in-process callback, exactly as
/// [`provision_auto_scaling_group`] created it.
///
/// Called with NO guard of this service's store held (see this module's own documentation).
pub async fn update_auto_scaling_group_capacity_mix(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    mix: &LinkedCapacityMix<'_>,
) -> Result<(), String> {
    let Some(endpoint) = peer_endpoint(mix.region) else {
        return Err(failure_reason(&format!(
            "{} is not a Region Amazon EC2 Auto Scaling is reachable in",
            mix.region
        )));
    };
    ::tokio::time::timeout(
        PEER_CALL_TIMEOUT,
        autoscaling_client(ctx, &endpoint, mix.region)
            .update_auto_scaling_group()
            .auto_scaling_group_name(mix.group_name)
            .mixed_instances_policy(mixed_instances_policy(
                mix.launch_template,
                mix.instance_definitions,
                mix.balancing_strategy,
            ))
            .send(),
    )
    .await
    .map_err(|_unanswered| {
        failure_reason(&format!(
            "the Auto Scaling group {} could not be updated: {}",
            mix.group_name,
            unanswered_peer_detail()
        ))
    })?
    .map(|_| ())
    .map_err(|error| {
        failure_reason(&format!(
            "the Auto Scaling group {} could not be updated: {}",
            mix.group_name,
            service_error_detail(&error)
        ))
    })
}

/// `PutScalingPolicyType$PolicyType` for the target-tracking policy FleetIQ puts on the group:
/// "`TargetTrackingScaling`", the type whose configuration is a tracked metric and a target
/// value for it.
const TARGET_TRACKING_POLICY_TYPE: &str = "TargetTrackingScaling";

/// The MIXED INSTANCES POLICY the Auto Scaling group launches through: the game server group's
/// own launch template, overridden with each instance type the group may launch and the
/// capacity weight that type carries, and the distribution its balancing strategy states.
fn mixed_instances_policy(
    launch_template: &LaunchTemplateSpecification,
    instance_definitions: &[InstanceDefinition],
    balancing_strategy: &str,
) -> ::aws_sdk_autoscaling::types::MixedInstancesPolicy {
    let mut template = ::aws_sdk_autoscaling::types::LaunchTemplate::builder()
        .launch_template_specification(launch_template_specification(launch_template));
    for definition in instance_definitions {
        let mut over = ::aws_sdk_autoscaling::types::LaunchTemplateOverrides::builder()
            .instance_type(&definition.instance_type);
        if let Some(weight) = definition.weighted_capacity.as_deref() {
            over = over.weighted_capacity(weight);
        }
        template = template.overrides(over.build());
    }
    ::aws_sdk_autoscaling::types::MixedInstancesPolicy::builder()
        .launch_template(template.build())
        .instances_distribution(instances_distribution(balancing_strategy))
        .build()
}

/// How the Auto Scaling group buys its capacity, from the game server group's own
/// `BalancingStrategy`.
///
/// "`ON_DEMAND_ONLY` - Only On-Demand Instances are used in the game server group. No Spot
/// Instances are used, even when available, while this balancing strategy is in force" — so
/// every unit above the base is On-Demand. The two Spot strategies buy Spot capacity, which is
/// none of it On-Demand; which of them falls back to On-Demand when Spot is unavailable is
/// FleetIQ's own balancing activity over the group ("some Auto Scaling group properties are
/// periodically updated by Amazon GameLift Servers FleetIQ as part of its balancing
/// activities"), not a different distribution stated at creation.
fn instances_distribution(
    balancing_strategy: &str,
) -> ::aws_sdk_autoscaling::types::InstancesDistribution {
    let on_demand_percentage = match balancing_strategy {
        ON_DEMAND_ONLY => 100,
        _ => 0,
    };
    ::aws_sdk_autoscaling::types::InstancesDistribution::builder()
        .on_demand_base_capacity(0)
        .on_demand_percentage_above_base_capacity(on_demand_percentage)
        .build()
}

/// The `BalancingStrategy` that buys no Spot capacity at all (`smithy_query
/// shape=BalancingStrategy`).
const ON_DEMAND_ONLY: &str = "ON_DEMAND_ONLY";

/// The game server group's launch template as the service that launches from it names one:
/// "You can specify the template using either the template name or ID", which are that
/// service's own two members, and the version the request pinned.
fn launch_template_specification(
    launch_template: &LaunchTemplateSpecification,
) -> ::aws_sdk_autoscaling::types::LaunchTemplateSpecification {
    let mut specification = ::aws_sdk_autoscaling::types::LaunchTemplateSpecification::builder();
    if let Some(id) = launch_template.launch_template_id.as_deref() {
        specification = specification.launch_template_id(id);
    }
    if let Some(name) = launch_template.launch_template_name.as_deref() {
        specification = specification.launch_template_name(name);
    }
    if let Some(version) = launch_template.version.as_deref() {
        specification = specification.version(version);
    }
    specification.build()
}

/// The target-tracking configuration the policy holds the group's utilisation at: the FleetIQ
/// metric the policy's own doc names, measured for THIS group, held at the target value the
/// request stated.
fn target_tracking_configuration(
    group_name: &str,
    policy: &GameServerGroupAutoScalingPolicy,
) -> ::aws_sdk_autoscaling::types::TargetTrackingConfiguration {
    let metric = ::aws_sdk_autoscaling::types::CustomizedMetricSpecification::builder()
        .namespace(FLEET_IQ_METRIC_NAMESPACE)
        .metric_name(PERCENT_UTILIZED_GAME_SERVERS)
        .statistic(::aws_sdk_autoscaling::types::MetricStatistic::from(
            METRIC_STATISTIC_AVERAGE,
        ))
        .dimensions(
            ::aws_sdk_autoscaling::types::MetricDimension::builder()
                .name(GAME_SERVER_GROUP_DIMENSION)
                .value(group_name)
                .build(),
        )
        .build();
    ::aws_sdk_autoscaling::types::TargetTrackingConfiguration::builder()
        .customized_metric_specification(metric)
        .target_value(policy.target_tracking_configuration.target_value)
        .build()
}

/// The endpoint the in-process callback reaches Amazon EC2 Auto Scaling in `region` at, or
/// `None` when `region` is not a Region LABEL.
///
/// The Region a request is signed for is CALLER-SUPPLIED text, and here it ends up in an
/// endpoint URL's authority rather than in a response, so it is read as a Region label
/// (`service_common::arn::region_label`) instead of being interpolated as given: a value
/// carrying a host or path delimiter would name an authority the caller chose rather than the
/// peer service this emulator asks.
fn peer_endpoint(region: &str) -> Option<String> {
    let region = ::service_common::arn::region_label(region)?;
    Some(format!("https://autoscaling.{region}.amazonaws.com"))
}

/// The Amazon EC2 Auto Scaling client this service creates the linked group with, over the
/// in-process callback into this same emulator — the framework's documented seam for calling
/// another emulated service.
///
/// The transport is in-process, so there is nothing to retry or watch for a stalled stream, and
/// the credentials the callback hands over are used directly rather than cached. Its timeout
/// layer is left off for the same reason the retry layer is — it would need an async sleep
/// implementation this client is not given — so each call this module makes is bounded where it
/// is awaited instead ([`PEER_CALL_TIMEOUT`]). Those credentials are the emulator's own: the
/// caller's `Authorization` header is never forwarded.
fn autoscaling_client(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    endpoint: &str,
    region: &str,
) -> ::aws_sdk_autoscaling::Client {
    let callback = ctx.callback();
    let config = ::aws_sdk_autoscaling::Config::builder()
        .behavior_version(::aws_sdk_autoscaling::config::BehaviorVersion::latest())
        .http_client(callback.http_client())
        .credentials_provider(callback.aws_credentials_provider())
        .region(::aws_sdk_autoscaling::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(endpoint)
        .retry_config(::aws_sdk_autoscaling::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_autoscaling::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_autoscaling::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_autoscaling::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_autoscaling::Client::from_conf(config)
}

/// What the owning service said about a call it refused, as the one line a failed activation
/// carries: its own error message where it stated one, and the error's own rendering
/// otherwise.
fn service_error_detail<E>(error: &E) -> String
where
    E: ::aws_sdk_autoscaling::error::ProvideErrorMetadata + ::std::fmt::Display,
{
    error
        .message()
        .map_or_else(|| error.to_string(), ToString::to_string)
}

/// A reason a group settles into `ERROR` with, held inside the modelled bound on
/// `StatusReason` ([`MAX_STATUS_REASON_LENGTH`]).
fn failure_reason(detail: &str) -> String {
    match detail.char_indices().nth(MAX_STATUS_REASON_LENGTH) {
        Some((boundary, _)) => detail[..boundary].to_string(),
        None => detail.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stored group to drive the record's own rules over, with the instant every timestamp
    /// starts at.
    fn stored_group(created_at: SystemTime) -> GameServerGroupRecord {
        GameServerGroupRecord {
            game_server_group_name: "fleetiq-record".to_string(),
            game_server_group_arn: game_server_group_arn("us-west-2", "fleetiq-record"),
            role_arn: "arn:aws:iam::000000000000:role/fleetiq".to_string(),
            instance_definitions: Vec::new(),
            balancing_strategy: DEFAULT_BALANCING_STRATEGY.to_string(),
            game_server_protection_policy: DEFAULT_GAME_SERVER_PROTECTION_POLICY.to_string(),
            launch_template: LaunchTemplateSpecification::default(),
            auto_scaling_group_arn: None,
            status: GAME_SERVER_GROUP_STATUS_ACTIVE.to_string(),
            status_reason: None,
            suspended_actions: None,
            min_size: 1,
            max_size: 2,
            tags: Vec::new(),
            region: "us-west-2".to_string(),
            creation_time: created_at,
            last_updated_time: created_at,
            active_at: None,
            activation_failure: None,
            deleting_at: None,
            deleted_at: None,
            deletion_failure: None,
        }
    }

    /// RULE: a suspension lists the activities it names on the group and a resumption strikes
    /// them, each leaving the group a list — empty where it suspends nothing — and stamping the
    /// instant it was served; a group neither has been called on has no list at all.
    #[test]
    fn suspending_and_resuming_write_the_groups_activity_list() {
        let created_at = SystemTime::UNIX_EPOCH + Duration::from_secs(1_765_400_867);
        let replace = vec!["REPLACE_INSTANCE_TYPES".to_string()];
        // (case, the call made, the activities the group must then list)
        let steps: [(&str, bool, &[&str]); 4] = [
            ("the suspension", true, &["REPLACE_INSTANCE_TYPES"]),
            ("the same suspension again", true, &["REPLACE_INSTANCE_TYPES"]),
            ("the resumption", false, &[]),
            ("the resumption again", false, &[]),
        ];

        let mut group = stored_group(created_at);
        assert_eq!(
            group.to_modelled().suspended_actions,
            None,
            "a group neither suspended nor resumed carries no list at all"
        );
        for (index, (case, suspend, listed)) in steps.into_iter().enumerate() {
            // A distinct instant per step, so the stamp the call writes is the one it was served
            // at rather than any earlier one.
            let served_at = created_at + Duration::from_secs(u64::try_from(index + 1).unwrap_or(1));
            match suspend {
                true => group.suspend_actions(&replace, served_at),
                false => group.resume_actions(&replace, served_at),
            }
            let expected: Vec<String> = listed.iter().map(|action| (*action).to_string()).collect();
            assert_eq!(
                group.to_modelled().suspended_actions,
                Some(expected.clone()),
                "case {case:?}: expected the group to list {expected:?}"
            );
            assert_eq!(
                group.last_updated_time, served_at,
                "case {case:?}: expected the call to stamp the instant it was served"
            );
        }
    }

    /// RULE: an instance definition that states no capacity weight is stored with the default
    /// weight the service applies, and one that states a weight keeps it.
    #[test]
    fn a_stored_definition_carries_the_weight_the_service_decided() {
        // The rows differ along what the rule generalises over: a definition with no weight,
        // one with the default weight written out, and one with a weight of its own.
        let cases: &[(Option<&str>, &str)] = &[(None, DEFAULT_INSTANCE_WEIGHT), (Some("1"), "1"), (Some("17"), "17")];
        for (stated, expected) in cases {
            let stored = stored_instance_definitions(&[InstanceDefinition {
                instance_type: "c5.large".to_string(),
                weighted_capacity: stated.map(ToString::to_string),
            }]);
            let weight = stored
                .first()
                .and_then(|definition| definition.weighted_capacity.clone())
                .unwrap_or_default();
            assert_eq!(
                weight, *expected,
                "case {stated:?}: expected the stored weight {expected:?}, got {weight:?}"
            );
        }
    }

    /// RULE: either form of `GameServerGroupNameOrArn` names the same group, since an ARN's
    /// resource id matches the group's name.
    #[test]
    fn either_form_of_the_selector_names_the_same_group() {
        let region = "us-west-2";
        // The rows differ along the form the selector takes: a bare name, the ARN this
        // service mints for it, and an ARN of another partition.
        let cases: &[&str] = &[
            "my.group-1",
            &game_server_group_arn(region, "my.group-1"),
            "arn:aws-us-gov:gamelift:us-gov-west-1:111122223333:gameservergroup/my.group-1",
        ];
        for selector in cases {
            let name = game_server_group_name_of(selector);
            assert_eq!(
                name, "my.group-1",
                "case {selector:?}: expected the group name my.group-1, got {name:?}"
            );
        }
    }

    /// RULE: a definitions list that names one instance type twice does not define two
    /// different types.
    #[test]
    fn a_repeated_instance_type_is_reported() {
        let definition = |instance_type: &str| InstanceDefinition {
            instance_type: instance_type.to_string(),
            weighted_capacity: None,
        };
        // The rows differ along where the repetition is: none, the pair, and a repeat past a
        // distinct type.
        let cases: &[(&[&str], Option<&str>)] = &[
            (&["c5.large", "m5.large"], None),
            (&["c5.large", "c5.large"], Some("c5.large")),
            (&["c5.large", "m5.large", "m5.large"], Some("m5.large")),
        ];
        for (types, expected) in cases {
            let definitions: Vec<InstanceDefinition> =
                types.iter().map(|value| definition(value)).collect();
            let repeated = repeated_instance_type(&definitions);
            assert_eq!(
                repeated, *expected,
                "case {types:?}: expected the repeated type {expected:?}, got {repeated:?}"
            );
        }
    }
}
