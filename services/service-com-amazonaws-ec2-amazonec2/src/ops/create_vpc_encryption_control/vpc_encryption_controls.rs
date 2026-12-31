// SPDX-License-Identifier: CC0-1.0

//! The account's PER-VPC VPC Encryption Control configurations: what the store holds, the
//! words the API reports one with, and the clock-owed moves a create, a modify and a delete
//! start.
//!
//! `CreateVpcEncryptionControl` mints one, `ModifyVpcEncryptionControl` writes it,
//! `DeleteVpcEncryptionControl` retires it and `DescribeVpcEncryptionControls` reports it, so
//! all four answer the ONE projection here ([`VpcEncryptionControlRecord::view_at`]) and no
//! two of them can report one configuration differently.
//!
//! ## One configuration per VPC
//!
//! "Creates a VPC Encryption Control configuration for a specified VPC"
//! (`CreateVpcEncryptionControl`) and "the ID of the VPC associated with the encryption
//! control configuration" (`VpcEncryptionControl$VpcId`): a configuration belongs to exactly
//! one VPC, and a VPC that already has one is already associated — so a second create for it
//! is refused ([`vpc_already_has_a_configuration`]) rather than minting a second
//! configuration of the same VPC that two readers could disagree about.
//!
//! ## Where it is stored
//!
//! In the shared engine's own typed state slot, reached through
//! [`require_vpc_encryption_controls`] from the engine every operation of this service is
//! constructed with — never from an engine a handler builds, which would drop what a request
//! wrote. It is a slot of its own rather than another field of
//! [`crate::state::ComAmazonawsEc2Amazonec2State`] because `src/state.rs`, the module that
//! declares that struct, is far past the per-file length ceiling a change to this crate is
//! held to and so cannot take another field. It is still the ONE store of these
//! configurations — nothing else in this crate holds one — so there is no second copy to
//! drift from. The slot is never locked while the service's main store is: each handler
//! finishes with one before it takes the other, so the two have no lock order to invert.
//!
//! ## Transient states are derived, never written by a read
//!
//! A create and a modify record the INSTANT the move each starts falls due; the state words a
//! reader sees are derived from that instant ([`VpcEncryptionControlRecord::state_at`],
//! [`Exclusion::state_at`]), so reporting a configuration writes nothing at all and two
//! reports at one instant answer the same words. Every word reported is a `&'static str` out
//! of a modelled catalog, so a request's own text is never stored or echoed back as a state.
//! A DELETE is the one move with no transient record behind it: it takes the configuration out
//! of the store and answers it [`STATE_DELETING`], after which its id names no configuration
//! at all.

use std::collections::BTreeMap;
use std::time::Instant;

use crate::ops::describe_account_vpc_encryption_control::account_configuration::{
    EXCLUDABLE_RESOURCES, EXCLUSION_DISABLED, ExcludableResource, Exclusion, exclusion_state_input,
};
use crate::ops::types::{
    Tag, VPC_ENCRYPTION_CONTROL_MODE_VALUES, Vpc, VpcEncryptionControl,
    VpcEncryptionControlConfiguration, VpcEncryptionControlExclusion,
    VpcEncryptionControlExclusions,
};
use crate::scaffolded::Scaffolded;
use crate::state::{
    MAX_STORED_RECORDS_PER_STORE, TRANSITION_DELAY, exclusions_refusal_message, id_not_found,
    invalid_parameter_value, require_well_formed_id,
};

/// The id prefix a VPC Encryption Control configuration is minted under.
///
/// `VpcEncryptionControlId` publishes no pattern
/// (`smithy_query(query="shape",shape="VpcEncryptionControlId")`), so the id takes the
/// `<prefix>-<hex>` form every EC2 resource id takes and
/// [`crate::state::ComAmazonawsEc2Amazonec2State::next_id`] mints it, under the prefix EC2
/// names this resource's ids by.
pub const VPC_ENCRYPTION_CONTROL_ID_PREFIX: &str = "vec";

/// The one `ResourceType` a `CreateVpcEncryptionControl` tag specification may name: "the tags
/// to apply to the VPC Encryption Control resource"
/// (`CreateVpcEncryptionControlRequest$TagSpecifications`), spelled as the modelled
/// `ResourceType` enum spells it (`smithy_query(query="shape",shape="ResourceType")`).
pub const VPC_ENCRYPTION_CONTROL_TAGGABLE_RESOURCE: &str = "vpc-encryption-control";

/// The `VpcEncryptionControlState` a configuration is in while the create that minted it is
/// still being made: the enum's `creating` member
/// (`smithy_query(query="shape",shape="VpcEncryptionControlState")`).
pub const STATE_CREATING: &str = "creating";

/// The same enum's `available` member: the configuration is in force, every move asked of it
/// having been made. The one terminal state short of deletion.
pub const STATE_AVAILABLE: &str = "available";

/// The same enum's `enforce-in-progress` member: the move to [`MODE_ENFORCE`] is still being
/// made.
pub const STATE_ENFORCE_IN_PROGRESS: &str = "enforce-in-progress";

/// The same enum's `monitor-in-progress` member: the move to [`MODE_MONITOR`] is still being
/// made.
pub const STATE_MONITOR_IN_PROGRESS: &str = "monitor-in-progress";

/// The same enum's `deleting` member: the delete has been asked for, and this is the last
/// state the configuration it retired is ever reported in.
///
/// The enum's remaining members name a configuration whose move did not succeed
/// (`enforce-failed`, `monitor-failed`, `delete-failed`) or one already gone (`deleted`).
/// None of the four is ever reported: nothing here can fail a move, every move being a change
/// of this store, and a delete takes the configuration OUT of the store, so the id it retired
/// names no configuration from that instant on rather than naming one in `deleted`.
pub const STATE_DELETING: &str = "deleting";

/// What a configuration whose last move has been MADE says about that move: "a message
/// providing additional information about the encryption control state"
/// (`VpcEncryptionControl$StateMessage`), which states how that move went.
///
/// FIXED text: it names neither the move nor anything the request carried.
pub const STATE_MESSAGE_SUCCEEDED: &str = "succeeded";

/// The `VpcEncryptionControl$StateMessage` reported beside `state`.
///
/// The message states how the configuration's last move went: [`STATE_MESSAGE_SUCCEEDED`] once
/// that move has been made — [`STATE_AVAILABLE`] being the state every move of this store ends
/// in — and the move still being made otherwise, which is the word the state itself carries. So
/// a client waiting for a configuration to settle always has a message to read, and it never
/// reads `succeeded` while something is still owed.
pub fn state_message(state: &str) -> &str {
    if state == STATE_AVAILABLE {
        STATE_MESSAGE_SUCCEEDED
    } else {
        state
    }
}

/// The `VpcEncryptionControlMode` a configuration nothing has modified is in: the enum's
/// `monitor` member (`smithy_query(query="shape",shape="VpcEncryptionControlMode")`).
///
/// `CreateVpcEncryptionControl` takes no `Mode`, and the catalog holds only `monitor` and
/// `enforce` — it has no member for "no mode at all", the way the account-level
/// `AccountVpcEncryptionControlMode` has `unmanaged` — so a configuration is in one of the two
/// from the moment it exists. A create that asks for neither gets the one that refuses no
/// traffic: enforcement is what `ModifyVpcEncryptionControl$Mode` is for ("the encryption mode
/// for the VPC Encryption Control configuration").
pub const MODE_MONITOR: &str = "monitor";

/// The same enum's `enforce` member: encryption in transit is enforced for the VPC rather than
/// only reported on.
pub const MODE_ENFORCE: &str = "enforce";

/// The sentence EC2 refuses a request that asks for a resource type to be EXCLUDED while the
/// configuration is in [`MODE_MONITOR`] with.
///
/// FIXED text end to end: an exclusion takes a resource type OUT of what encryption in transit
/// is enforced for, and a configuration in monitor mode enforces nothing to be taken out of — so
/// what is wrong is the pairing of the mode with the exclusion rather than any value the caller
/// chose, and the sentence names neither the resource type nor the configuration. Named here so
/// the refusal and the suites that assert it cannot drift apart.
pub const EXCLUSIONS_NOT_ENABLED_IN_MONITOR_MODE: &str =
    "Exclusions cannot be enabled in monitor mode.";

/// EC2's code for a VPC Encryption Control configuration id that names no configuration of
/// the account, in the `Invalid<Kind>.NotFound` form EC2's error-code list gives every
/// unresolvable resource id.
pub const INVALID_VPC_ENCRYPTION_CONTROL_ID_NOT_FOUND: &str =
    "InvalidVpcEncryptionControlId.NotFound";

/// EC2's code for something that is not a VPC Encryption Control configuration id at all, so
/// there is nothing to look up — asked BEFORE the lookup, so a caller can tell "not an id of
/// this kind" from "no such configuration".
pub const INVALID_VPC_ENCRYPTION_CONTROL_ID_MALFORMED: &str =
    "InvalidVpcEncryptionControlId.Malformed";

/// EC2's quota code for one VPC Encryption Control configuration too many, in the
/// `<Resource>LimitExceeded` form EC2 answers every per-resource ceiling with
/// (`InternetGatewayLimitExceeded`, `VolumeLimitExceeded`, `LaunchTemplateLimitExceeded`).
pub const VPC_ENCRYPTION_CONTROL_LIMIT_EXCEEDED: &str = "VpcEncryptionControlLimitExceeded";

/// Refuse a request that named a configuration id this account holds no configuration for:
/// HTTP 400 [`INVALID_VPC_ENCRYPTION_CONTROL_ID_NOT_FOUND`], worded by the one place this
/// crate words a missing resource id ([`id_not_found`]) and naming the id the REQUEST named.
pub fn invalid_vpc_encryption_control_id_not_found<E>(id: &str) -> Scaffolded<E> {
    id_not_found(
        INVALID_VPC_ENCRYPTION_CONTROL_ID_NOT_FOUND,
        "vpc-encryption-control ID",
        id,
    )
}

/// Refuse a create for a VPC that already has a configuration: HTTP 400
/// `InvalidParameterValue`, the code EC2 answers a `VpcId` it will not create a second
/// configuration for.
///
/// The sentence is fixed: it states the rule the request broke — one configuration per VPC —
/// and names neither the VPC nor the configuration already in force, because "this VPC" is
/// the one the request itself named.
pub fn vpc_already_has_a_configuration<E>() -> Scaffolded<E> {
    invalid_parameter_value("Vpc Encryption Control resource already exists for this VPC.")
}

/// Refuse a report whose `VpcEncryptionControlIds` names a configuration the account does not
/// hold: HTTP 400 [`INVALID_VPC_ENCRYPTION_CONTROL_ID_NOT_FOUND`].
///
/// A list member's refusal speaks about the LIST rather than about one entry — EC2 states
/// "one or more of the … provided do not exist" for an id list, naming no single id, which is
/// why this sentence carries no part of the request at all.
pub fn vpc_encryption_control_ids_not_found<E>() -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_VPC_ENCRYPTION_CONTROL_ID_NOT_FOUND,
        400,
        "One or more of the VpcEncryptionControlIds provided do not exist",
    )
}

/// Is `allowed` the `VpcEncryptionControlMode` catalog — the value set the model declares for
/// the `Mode` a per-VPC configuration is in?
///
/// The boundary's constraint walk reports a refused enum value as the value set it failed
/// rather than as the shape that declared it, so the catalog IS how that type is recognised: a
/// model fact, the same one codegen wrote into [`VPC_ENCRYPTION_CONTROL_MODE_VALUES`]. The
/// comparison is on the SET and not on the order, because the walk reports the members in the
/// order the model declares them while codegen sorts them. Read by [`crate::service`] so a
/// `Mode` outside the catalog is refused with EC2's own code for it rather than with the
/// framework's generic one.
pub fn is_vpc_encryption_control_mode_catalog(allowed: &[String]) -> bool {
    allowed.len() == VPC_ENCRYPTION_CONTROL_MODE_VALUES.len()
        && VPC_ENCRYPTION_CONTROL_MODE_VALUES
            .iter()
            .all(|member| allowed.iter().any(|held| held == member))
}

/// How EC2 states a `Mode` the `VpcEncryptionControlMode` catalog does not hold: the fixed
/// sentence `Mode must be one of: [<members>]`, whose one variable part is the catalog itself.
///
/// ONE sentence for both paths that can refuse it — the boundary walk, through
/// [`crate::service`], and `ModifyVpcEncryptionControl`'s own backstop — so the two cannot
/// word one refusal differently. The members are read off the catalog itself, so a member the
/// model adds later is offered too rather than silently left out.
pub fn vpc_encryption_control_mode_refusal_message() -> String {
    format!(
        "Mode must be one of: [{members}]",
        members = VPC_ENCRYPTION_CONTROL_MODE_VALUES.join(", "),
    )
}

/// Refuse a create the store has no room for: HTTP 400
/// [`VPC_ENCRYPTION_CONTROL_LIMIT_EXCEEDED`].
pub fn vpc_encryption_control_limit_exceeded<E>(message: impl Into<String>) -> Scaffolded<E> {
    Scaffolded::service_error(VPC_ENCRYPTION_CONTROL_LIMIT_EXCEEDED, 400, message)
}

/// Refuse a configuration id that is not one at all: HTTP 400
/// [`INVALID_VPC_ENCRYPTION_CONTROL_ID_MALFORMED`], asked before any lookup through the one
/// place this crate asks that question ([`require_well_formed_id`]).
pub fn require_well_formed_configuration_id<E>(id: &str) -> Result<(), Scaffolded<E>> {
    require_well_formed_id(
        VPC_ENCRYPTION_CONTROL_ID_PREFIX,
        id,
        INVALID_VPC_ENCRYPTION_CONTROL_ID_MALFORMED,
    )
}

/// The modelled `VpcEncryptionControlMode` member `requested` names, or `None` when it names
/// none.
///
/// The catalog is the generated [`VPC_ENCRYPTION_CONTROL_MODE_VALUES`], so this crate holds no
/// second copy of it; answering a `&'static str` out of that catalog is what keeps request
/// text out of the store.
pub fn vpc_encryption_control_mode(requested: &str) -> Option<&'static str> {
    VPC_ENCRYPTION_CONTROL_MODE_VALUES
        .iter()
        .copied()
        .find(|mode| *mode == requested)
}

/// What ONE `VpcEncryptionControlConfiguration` asks for: the mode the configuration it
/// describes is in, and per resource type whether that resource's traffic is excluded from
/// enforcement.
///
/// "Specifies the encryption control configuration to apply to the VPC during creation"
/// (`CreateVpcRequest$VpcEncryptionControl`) — the whole configuration in one member, so
/// unlike a modify's patch every member of it is answered: a resource type the configuration
/// says nothing about is not excluded.
///
/// The mode is a `&'static str` out of the modelled `VpcEncryptionControlMode` catalog
/// ([`vpc_encryption_control_mode`]), so a request's own text never reaches the store.
#[derive(Debug, Clone)]
pub struct ControlConfiguration {
    /// The `VpcEncryptionControlMode` the configuration names, out of the modelled catalog.
    mode: &'static str,
    /// Per [`EXCLUDABLE_RESOURCES`] member, whether that resource type is excluded.
    exclusions: [bool; EXCLUDABLE_RESOURCES.len()],
}

impl ControlConfiguration {
    /// The `VpcEncryptionControlMode` this configuration is in.
    pub fn mode(&self) -> &'static str {
        self.mode
    }

    /// Refuse a configuration that asks for a resource type to be EXCLUDED while it only
    /// monitors: an exclusion takes a resource type out of what encryption in transit is
    /// ENFORCED for, and a configuration in monitor mode enforces nothing to take out of — the
    /// same rule, in the same words, a modify of a stored configuration is held to
    /// ([`EXCLUSIONS_NOT_ENABLED_IN_MONITOR_MODE`]).
    ///
    /// Asked where the configuration is APPLIED rather than where the request is read: the
    /// rule is about what the configuration would do, so a `DryRun` probe of a request that
    /// breaks it is told the request would have succeeded, exactly as EC2 answers one.
    pub fn require_exclusions_may_be_enabled<E>(&self) -> Result<(), Scaffolded<E>> {
        if self.mode == MODE_MONITOR && self.exclusions.contains(&true) {
            return Err(invalid_parameter_value(
                EXCLUSIONS_NOT_ENABLED_IN_MONITOR_MODE,
            ));
        }
        Ok(())
    }
}

/// The `VpcEncryptionControlExclusionStateInput` `requested` states about `resource`, or
/// `None` where it states nothing.
///
/// One reading of the configuration's ten exclusion members, so no caller of it can take one
/// member for another.
fn configuration_exclusion(
    requested: &VpcEncryptionControlConfiguration,
    resource: ExcludableResource,
) -> Option<&str> {
    match resource {
        ExcludableResource::InternetGateway => requested.internet_gateway_exclusion.as_deref(),
        ExcludableResource::EgressOnlyInternetGateway => {
            requested.egress_only_internet_gateway_exclusion.as_deref()
        }
        ExcludableResource::NatGateway => requested.nat_gateway_exclusion.as_deref(),
        ExcludableResource::VirtualPrivateGateway => {
            requested.virtual_private_gateway_exclusion.as_deref()
        }
        ExcludableResource::VpcPeering => requested.vpc_peering_exclusion.as_deref(),
        ExcludableResource::Lambda => requested.lambda_exclusion.as_deref(),
        ExcludableResource::VpcLattice => requested.vpc_lattice_exclusion.as_deref(),
        ExcludableResource::ElasticFileSystem => requested.elastic_file_system_exclusion.as_deref(),
        ExcludableResource::GlobalAccelerator => requested.global_accelerator_exclusion.as_deref(),
        ExcludableResource::ApiGatewayV2 => requested.api_gateway_v2_exclusion.as_deref(),
    }
}

/// Read the configuration a request carries, refusing every value EC2 refuses — before
/// anything at all is written.
///
/// Each enumerated member is resolved against its own modelled catalog, so the words stored
/// are the catalog's own and never the request's text; the framework's boundary validator
/// already refuses a value no catalog holds before a handler runs, so the two refusals here
/// are the backstop for a member whose catalog the model stops declaring.
///
/// The PAIRING of monitor mode with an exclusion is not asked here: it is a rule about what
/// the configuration would do rather than about a value the request stated, so EC2 answers it
/// where the configuration is applied, AFTER a `DryRun` probe has been told the request would
/// have succeeded ([`ControlConfiguration::require_exclusions_may_be_enabled`]).
pub fn requested_configuration<E>(
    requested: &VpcEncryptionControlConfiguration,
) -> Result<ControlConfiguration, Scaffolded<E>> {
    // "The encryption mode for the VPC Encryption Control configuration"
    // (`VpcEncryptionControlConfiguration$Mode`, required).
    let Some(mode) = vpc_encryption_control_mode(&requested.mode) else {
        return Err(invalid_parameter_value(
            vpc_encryption_control_mode_refusal_message(),
        ));
    };
    let mut exclusions = [false; EXCLUDABLE_RESOURCES.len()];
    for resource in EXCLUDABLE_RESOURCES {
        let Some(state) = configuration_exclusion(requested, resource) else {
            continue;
        };
        let Some(excluded) = exclusion_state_input(state) else {
            return Err(invalid_parameter_value(exclusions_refusal_message()));
        };
        exclusions[resource.index()] = excluded;
    }
    Ok(ControlConfiguration { mode, exclusions })
}

/// Where one configuration is in its lifecycle, and when the move it is making falls due.
///
/// Only a move AWS reports a resource mid-way through is modelled here: a create and a change
/// of mode each answer a transient `VpcEncryptionControlState` and settle one
/// [`TRANSITION_DELAY`] later, the span every clock-owed move of this crate is given. A change
/// of an exclusion is NOT one of them — an exclusion carries its own transient state
/// ([`Exclusion::state_at`]) and the configuration stays in the state it was in. Neither is a
/// DELETE: it takes the configuration out of the store, so there is no record left to report a
/// state for.
#[derive(Debug, Clone, Copy)]
enum Lifecycle {
    /// [`STATE_AVAILABLE`] from the create that minted it, nothing being owed: where a
    /// configuration created as PART OF ITS VPC sits, the VPC create answering it in force.
    InForce,
    /// [`STATE_CREATING`] until the instant the create recorded, [`STATE_AVAILABLE`] from it.
    ///
    /// There is no settled variant beside these two: a configuration whose last move has
    /// fallen due is [`STATE_AVAILABLE`] because that instant has passed, so "in force" is
    /// derived from the clock rather than written by anything.
    Creating { settles_at: Instant },
    /// The transient state of a mode change until the instant the modify recorded,
    /// [`STATE_AVAILABLE`] from it.
    ModeChanging {
        in_progress: &'static str,
        settles_at: Instant,
    },
}

/// ONE stored VPC Encryption Control configuration: the facts a request chose, and the
/// instants the moves it started fall due on.
///
/// The mode is a `&'static str` out of the modelled `VpcEncryptionControlMode` catalog
/// ([`vpc_encryption_control_mode`]), so a request's own text can never be stored here.
#[derive(Debug, Clone)]
pub struct VpcEncryptionControlRecord {
    /// "The ID of the VPC associated with the encryption control configuration"
    /// (`VpcEncryptionControl$VpcId`) — the VPC the create named, which never changes.
    vpc_id: String,
    /// "The ID of the VPC Encryption Control configuration"
    /// (`VpcEncryptionControl$VpcEncryptionControlId`), as this service minted it.
    id: String,
    /// This configuration's `VpcEncryptionControlMode`.
    mode: &'static str,
    /// One entry per [`EXCLUDABLE_RESOURCES`] member, found by [`ExcludableResource::index`].
    exclusions: [Exclusion; EXCLUDABLE_RESOURCES.len()],
    /// Where this configuration is in its lifecycle.
    lifecycle: Lifecycle,
    /// "The tags assigned to the VPC Encryption Control configuration"
    /// (`VpcEncryptionControl$Tags`), as the create's `TagSpecifications` asked for.
    tags: Vec<Tag>,
}

/// What ONE `ModifyVpcEncryptionControl` request asks for: the mode it names, and per resource
/// type whether it asks for that resource to be excluded.
///
/// A member the request leaves out is `None` and leaves what the configuration holds alone —
/// "modifies the VPC Encryption Control configuration" changes what the request speaks about
/// and nothing else.
#[derive(Debug, Clone, Default)]
pub struct ConfigurationPatch {
    /// The `VpcEncryptionControlMode` the request names, out of the modelled catalog.
    pub mode: Option<&'static str>,
    /// Per [`EXCLUDABLE_RESOURCES`] member, whether the request asks to exclude it (`enable`)
    /// or to stop excluding it (`disable`).
    pub exclusions: [Option<bool>; EXCLUDABLE_RESOURCES.len()],
}

impl VpcEncryptionControlRecord {
    /// The `VpcEncryptionControlId` this configuration was minted under.
    pub fn id(&self) -> &str {
        &self.id
    }

    /// The `VpcEncryptionControlMode` this configuration is in, out of the modelled catalog.
    ///
    /// Read by the modify, which decides against the mode the configuration will be IN whether
    /// an exclusion may be enabled at all ([`crate::ops::modify_vpc_encryption_control`]).
    pub fn mode(&self) -> &'static str {
        self.mode
    }

    /// The VPC this configuration belongs to.
    pub fn vpc_id(&self) -> &str {
        &self.vpc_id
    }

    /// The `VpcEncryptionControlState` as of `now`.
    ///
    /// Pure: the transient words come from the due instants the last writer recorded, so
    /// nothing is written and two reports at one instant are identical.
    pub fn state_at(&self, now: Instant) -> &'static str {
        match self.lifecycle {
            Lifecycle::Creating { settles_at } if now < settles_at => STATE_CREATING,
            Lifecycle::ModeChanging {
                in_progress,
                settles_at,
            } if now < settles_at => in_progress,
            Lifecycle::InForce
            | Lifecycle::Creating { .. }
            | Lifecycle::ModeChanging { .. } => STATE_AVAILABLE,
        }
    }

    /// This configuration as of `now`: the one projection every operation that reports it
    /// answers from.
    pub fn view_at(&self, now: Instant) -> VpcEncryptionControl {
        self.view_in_state(self.state_at(now), now)
    }

    /// The same projection with the `VpcEncryptionControlState` stated rather than derived,
    /// for the one report of a configuration the store no longer holds: what a delete answers
    /// about the configuration it just took out ([`STATE_DELETING`]).
    fn view_in_state(&self, state: &str, now: Instant) -> VpcEncryptionControl {
        VpcEncryptionControl {
            vpc_id: Some(self.vpc_id.clone()),
            vpc_encryption_control_id: Some(self.id.clone()),
            mode: Some(self.mode.to_string()),
            state: Some(state.to_string()),
            // "A message providing additional information about the encryption control state"
            // (`VpcEncryptionControl$StateMessage`): how the configuration's last move went,
            // through the one reading of that pairing ([`state_message`]).
            state_message: Some(state_message(state).to_string()),
            resource_exclusions: self.resource_exclusions_at(now),
            tags: Some(self.tags.clone()),
        }
    }

    /// "The resource exclusions for the VPC Encryption Control configuration"
    /// (`VpcEncryptionControl$ResourceExclusions`), or `None` for a configuration that excludes
    /// nothing.
    ///
    /// An exclusion is what has been taken OUT of what encryption in transit is enforced for, so
    /// what this reports is what has been taken out: a resource type the configuration excludes,
    /// or whose move into or out of being excluded is still owed, carries its own member, and one
    /// that is simply inside enforcement — where every resource type of a fresh configuration
    /// sits — carries none. A configuration with nothing taken out therefore reports the member
    /// absent rather than ten entries saying nothing is excluded, which is what tells a caller
    /// testing for the member that no exclusion is configured.
    fn resource_exclusions_at(&self, now: Instant) -> Option<VpcEncryptionControlExclusions> {
        let mut reported = VpcEncryptionControlExclusions::default();
        let mut excludes_anything = false;
        for resource in EXCLUDABLE_RESOURCES {
            let Some(exclusion) = self.exclusion_at(resource, now) else {
                continue;
            };
            excludes_anything = true;
            match resource {
                ExcludableResource::InternetGateway => reported.internet_gateway = Some(exclusion),
                ExcludableResource::EgressOnlyInternetGateway => {
                    reported.egress_only_internet_gateway = Some(exclusion);
                }
                ExcludableResource::NatGateway => reported.nat_gateway = Some(exclusion),
                ExcludableResource::VirtualPrivateGateway => {
                    reported.virtual_private_gateway = Some(exclusion);
                }
                ExcludableResource::VpcPeering => reported.vpc_peering = Some(exclusion),
                ExcludableResource::Lambda => reported.lambda = Some(exclusion),
                ExcludableResource::VpcLattice => reported.vpc_lattice = Some(exclusion),
                ExcludableResource::ElasticFileSystem => {
                    reported.elastic_file_system = Some(exclusion);
                }
                ExcludableResource::GlobalAccelerator => {
                    reported.global_accelerator = Some(exclusion);
                }
                ExcludableResource::ApiGatewayV2 => reported.api_gateway_v2 = Some(exclusion),
            }
        }
        excludes_anything.then_some(reported)
    }

    /// The modelled exclusion of `resource` as of `now`, through the one reading of the
    /// `VpcEncryptionControlExclusionState` catalog this surface shares
    /// ([`Exclusion::state_at`]) — and `None` for a resource type this configuration has not
    /// taken out of enforcement at all, which has no exclusion to report.
    fn exclusion_at(
        &self,
        resource: ExcludableResource,
        now: Instant,
    ) -> Option<VpcEncryptionControlExclusion> {
        let state = self.exclusions[resource.index()].state_at(now);
        (state != EXCLUSION_DISABLED).then(|| VpcEncryptionControlExclusion {
            state: Some(state.to_string()),
            // The same reading as `VpcEncryptionControl$StateMessage` above: an exclusion
            // reaches only the states of its own move, so there is nothing additional to say.
            state_message: None,
        })
    }

    /// Apply `patch` and answer the configuration as it then stands as of `now`.
    ///
    /// Only what `patch` speaks about is touched, and only a value that DIFFERS from what the
    /// configuration holds is a change: a modify that asks for what is already in force
    /// transitions nothing, so it starts no move — the configuration it answers is the one
    /// that was already there.
    ///
    /// A change of mode starts the move it owes — the configuration goes to that mode's
    /// in-progress state, falling due one [`TRANSITION_DELAY`] out — and a change of an
    /// exclusion starts that exclusion's own. The instants are STORED; nothing sleeps for
    /// them.
    pub fn apply(&mut self, patch: &ConfigurationPatch, now: Instant) -> VpcEncryptionControl {
        if let Some(mode) = patch.mode {
            if self.mode != mode {
                self.mode = mode;
                self.lifecycle = Lifecycle::ModeChanging {
                    in_progress: mode_in_progress_state(mode),
                    settles_at: now + TRANSITION_DELAY,
                };
            }
        }
        for resource in EXCLUDABLE_RESOURCES {
            let Some(excluded) = patch.exclusions[resource.index()] else {
                continue;
            };
            let exclusion = &mut self.exclusions[resource.index()];
            if exclusion.is_excluded() != excluded {
                *exclusion = Exclusion::moving_to(excluded, now + TRANSITION_DELAY);
            }
        }
        self.view_at(now)
    }
}

/// The `VpcEncryptionControlState` a move to `mode` is reported in while it is being made.
///
/// One state per mode, as the catalog pairs them: `enforce-in-progress` for `enforce` and
/// `monitor-in-progress` for `monitor`
/// (`smithy_query(query="shape",shape="VpcEncryptionControlState")`).
fn mode_in_progress_state(mode: &str) -> &'static str {
    if mode == MODE_ENFORCE {
        STATE_ENFORCE_IN_PROGRESS
    } else {
        STATE_MONITOR_IN_PROGRESS
    }
}

/// The account's VPC Encryption Control configurations, keyed by `VpcEncryptionControlId`.
///
/// A [`BTreeMap`] for the reason every other store of this crate is one: it gives the describe
/// path one stable order and lets a pagination token name the id a page ends at.
#[derive(Debug, Default)]
pub struct VpcEncryptionControls {
    configurations: BTreeMap<String, VpcEncryptionControlRecord>,
}

impl VpcEncryptionControls {
    /// The configuration that GOVERNS `vpc_id`, or `None` when that VPC has none.
    ///
    /// This is what a create asks before minting, and what decides whether a VPC may be given
    /// one. A delete takes its configuration out of the store, so the VPC it belonged to has
    /// none from that instant on.
    pub fn governing(&self, vpc_id: &str) -> Option<&VpcEncryptionControlRecord> {
        self.configurations
            .values()
            .find(|record| record.vpc_id == vpc_id)
    }

    /// The configuration `id` names, or `None` when the account holds none under it.
    pub fn get(&self, id: &str) -> Option<&VpcEncryptionControlRecord> {
        self.configurations.get(id)
    }

    /// The same configuration, to write.
    pub fn get_mut(&mut self, id: &str) -> Option<&mut VpcEncryptionControlRecord> {
        self.configurations.get_mut(id)
    }

    /// Every stored configuration, in `VpcEncryptionControlId` order — the order a describe
    /// pages in, which the store itself establishes.
    pub fn ordered(&self) -> impl Iterator<Item = &VpcEncryptionControlRecord> {
        self.configurations.values()
    }

    /// Whether another configuration fits inside the store's ceiling
    /// ([`MAX_STORED_RECORDS_PER_STORE`], the ceiling every other store of this crate holds):
    /// a create asks first so it can refuse with [`vpc_encryption_control_limit_exceeded`]
    /// instead of overshooting.
    ///
    /// The bytes one record retains are bounded already: everything on it but the tags is
    /// derived by this crate out of ids it minted, and the tags were held to the documented
    /// count and per-tag sizes by [`crate::state::tags_from_specifications`] before the create
    /// got here.
    pub fn has_capacity(&self) -> bool {
        self.configurations.len() < MAX_STORED_RECORDS_PER_STORE
    }

    /// Refuse a create this store has no room for ([`Self::has_capacity`]), in the ONE wording
    /// this crate states that ceiling in — so a configuration created on its own and one
    /// created with its VPC are refused alike. Asked before anything is written.
    pub fn require_capacity<E>(&self) -> Result<(), Scaffolded<E>> {
        if self.has_capacity() {
            return Ok(());
        }
        Err(vpc_encryption_control_limit_exceeded(format!(
            "This emulator holds {MAX_STORED_RECORDS_PER_STORE} VPC Encryption Control \
             configurations, which is as many as it stores",
        )))
    }

    /// Store a configuration of `vpc_id` under `id` carrying `tags`, and answer it as it
    /// stands at `now`.
    ///
    /// The ONE writer of a new configuration, so what a later report answers is always what
    /// this left here. A fresh configuration is in [`MODE_MONITOR`] with every resource type
    /// inside enforcement and nothing excluded, and is reported [`STATE_CREATING`] until the
    /// instant recorded here — one [`TRANSITION_DELAY`] out — from which it is
    /// [`STATE_AVAILABLE`].
    pub fn insert(
        &mut self,
        id: String,
        vpc_id: String,
        tags: Vec<Tag>,
        now: Instant,
    ) -> VpcEncryptionControl {
        let record = VpcEncryptionControlRecord {
            vpc_id,
            id,
            mode: MODE_MONITOR,
            exclusions: [Exclusion::default(); EXCLUDABLE_RESOURCES.len()],
            lifecycle: Lifecycle::Creating {
                settles_at: now + TRANSITION_DELAY,
            },
            tags,
        };
        self.store(record, now)
    }

    /// Store the configuration `requested` describes, of `vpc_id`, under `id` carrying `tags`,
    /// already IN FORCE, and answer it as it stands at `now`.
    ///
    /// What a create of the VPC ITSELF leaves behind: the configuration is provisioned as part
    /// of that VPC, which is why AWS answers it [`STATE_AVAILABLE`] in the create's own
    /// response rather than in a transient state a later reader has to wait out. The mode and
    /// the exclusions are the ones the request asked for, each already settled, so no move is
    /// owed and nothing is slept for.
    pub fn insert_in_force(
        &mut self,
        id: String,
        vpc_id: String,
        requested: &ControlConfiguration,
        tags: Vec<Tag>,
        now: Instant,
    ) -> VpcEncryptionControl {
        let mut exclusions = [Exclusion::default(); EXCLUDABLE_RESOURCES.len()];
        for resource in EXCLUDABLE_RESOURCES {
            if requested.exclusions[resource.index()] {
                // Settled at the instant the configuration exists: the move the create made is
                // the one this answers, so the exclusion is reported in force, not enabling.
                exclusions[resource.index()] = Exclusion::moving_to(true, now);
            }
        }
        self.store(
            VpcEncryptionControlRecord {
                vpc_id,
                id,
                mode: requested.mode,
                exclusions,
                lifecycle: Lifecycle::InForce,
                tags,
            },
            now,
        )
    }

    /// Put `record` in the store and answer it as it stands at `now`.
    ///
    /// The ONE place a configuration is written, whichever create minted it, so what a later
    /// report answers is always what a create left here.
    fn store(&mut self, record: VpcEncryptionControlRecord, now: Instant) -> VpcEncryptionControl {
        let view = record.view_at(now);
        self.configurations.insert(record.id.clone(), record);
        view
    }

    /// Take the configuration of `vpc_id` OUT of the store, and answer whether there was one.
    ///
    /// "The ID of the VPC associated with the encryption control configuration"
    /// (`VpcEncryptionControl$VpcId`): a configuration exists for ONE VPC and for nothing else,
    /// so a VPC that has been deleted leaves none behind — the same reading by which deleting a
    /// VPC takes its default security group, network ACL and route table with it ("when you
    /// delete the VPC, it deletes the default security group, network ACL, and route table for
    /// the VPC", `DeleteVpc`). Called by that delete once the VPC is gone, so no reader can
    /// report a configuration of a VPC the account no longer holds.
    pub fn remove_governing(&mut self, vpc_id: &str) -> bool {
        let Some(id) = self
            .governing(vpc_id)
            .map(|record| record.id().to_string())
        else {
            return false;
        };
        self.configurations.remove(&id).is_some()
    }

    /// The configuration `id` names, refusing a request this store cannot resolve: a
    /// malformed id first and an unknown one second — the order EC2 asks the two questions in,
    /// so "not an id of this kind" is never reported as "no such configuration".
    pub fn require<E>(&self, id: &str) -> Result<&VpcEncryptionControlRecord, Scaffolded<E>> {
        require_well_formed_configuration_id(id)?;
        self.get(id)
            .ok_or_else(|| invalid_vpc_encryption_control_id_not_found(id))
    }

    /// The same configuration, to WRITE, refused the same way.
    pub fn require_mut<E>(
        &mut self,
        id: &str,
    ) -> Result<&mut VpcEncryptionControlRecord, Scaffolded<E>> {
        require_well_formed_configuration_id(id)?;
        self.get_mut(id)
            .ok_or_else(|| invalid_vpc_encryption_control_id_not_found(id))
    }

    /// Take the configuration `id` names OUT of the store and answer it in [`STATE_DELETING`]
    /// as of `now`: "information about the deleted VPC Encryption Control configuration"
    /// (`DeleteVpcEncryptionControlResult$VpcEncryptionControl`).
    ///
    /// The ONE retirement of a configuration, refused the same way a modify's lookup is: the
    /// id names no configuration from this instant on, so a second delete of it, and every
    /// later read, is answered the same as an id this service never minted — and the VPC it
    /// belonged to may be given a new configuration at once.
    pub fn delete<E>(
        &mut self,
        id: &str,
        now: Instant,
    ) -> Result<VpcEncryptionControl, Scaffolded<E>> {
        self.require::<E>(id)?;
        let record = self
            .configurations
            .remove(id)
            .ok_or_else(|| invalid_vpc_encryption_control_id_not_found(id))?;
        Ok(record.view_in_state(STATE_DELETING, now))
    }
}

/// This store's slot in the shared engine: call it with a handler's `&*self.engine`.
///
/// Answers the server error every handler answers a service mounted on an engine that holds no
/// state with — never a fresh engine, whose writes nothing else would ever see.
pub fn require_vpc_encryption_controls<Eng: Send + Sync + 'static, E>(
    engine: &Eng,
) -> Result<::engine::ServiceState<VpcEncryptionControls>, Scaffolded<E>> {
    (engine as &dyn ::std::any::Any)
        .downcast_ref::<::engine::InMemoryEngine>()
        .map(::engine::InMemoryEngine::state::<VpcEncryptionControls>)
        .ok_or_else(|| {
            Scaffolded::internal_error("the EC2 emulator is mounted on an engine that holds no state")
        })
}

/// Fill `Vpc$EncryptionControl` on every VPC of `reported` that a configuration governs.
///
/// A VPC is reported with the configuration in force FOR IT, whichever operation reports the
/// VPC: the configuration is a fact of the VPC rather than of the call that created it, so a
/// create's answer and a later describe report the same one through this. A VPC no
/// configuration governs carries no such member, which is the VPC a caller that never asked
/// for encryption control has.
///
/// The state words come from the one projection of a configuration
/// ([`VpcEncryptionControlRecord::view_at`]) as of ONE instant, so the VPCs of a page cannot
/// report two readings of the clock. Call it with the service's main store NOT locked: each
/// handler finishes with one store before it takes the other.
pub fn attach_encryption_controls<Eng: Send + Sync + 'static, E>(
    engine: &Eng,
    reported: &mut [Vpc],
) -> Result<(), Scaffolded<E>> {
    let configurations = require_vpc_encryption_controls(engine)?;
    let configurations = configurations.lock();
    let now = Instant::now();
    for vpc in reported.iter_mut() {
        vpc.encryption_control = vpc
            .vpc_id
            .as_deref()
            .and_then(|vpc_id| configurations.governing(vpc_id))
            .map(|record| record.view_at(now));
    }
    Ok(())
}
