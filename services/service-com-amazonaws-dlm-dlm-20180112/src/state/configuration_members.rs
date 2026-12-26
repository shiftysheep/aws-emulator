// SPDX-License-Identifier: CC0-1.0

//! The configuration ONE request states for the policy it writes, and which of
//! its members a documented "[... only]" sentence admits.
//!
//! `PolicyDetails` declares the members of every kind of policy at once, and the
//! documentation is what says which policies take each one — "[Custom snapshot
//! policies that target instances only]", "[Custom AMI policies only]",
//! "[Event-based policies only]". Each such sentence names ONE fact about the
//! policy that decides it, and each fact is one DIMENSION judged as a table of
//! [`RestrictedMember`]: the resource type the policy targets
//! ([`WrittenConfiguration::target_resource_type_violation`], in
//! [`super::target_resource_type`]) and the type it manages
//! ([`WrittenConfiguration::policy_type_violation`], in
//! [`super::policy_type`]). The two are composed, in the order they are asked
//! in, by [`WrittenConfiguration::violation`] — the one entry point both write
//! paths judge a configuration through, so the order is a property of these
//! rules and not of a handler.
//!
//! The configuration itself, the predicate that says WHETHER a request states
//! each member, the walk that collects the refused ones and the wording of the
//! refusal live here once, so a member is read out of a request in one place
//! however many dimensions judge it — a schedule's `ArchiveRule` is "[Custom
//! snapshot policies that target volumes only]", which is one member of two
//! tables — and the two refusals read the same way.
//!
//! A sentence is attached either to a MEMBER or to one documented VALUE of a
//! member, and both narrow the same fact in the same way: where a member's own
//! documentation gives one of its values a bracket of its own — a value bullet
//! reading "[Custom snapshot policies only]" under a member the bracket above it
//! admits more widely — the sentence admits THAT VALUE for the policies it names
//! and the member for the wider set, so a request stating the value for a policy
//! outside the narrower set states a configuration the service cannot apply just
//! as one stating the member itself does. A [`RestrictedMember`] whose
//! [`stated`](RestrictedMember::stated) predicate reads one value of a member is
//! how such a sentence is judged: the entry carries the admitted values of that
//! bullet and names the MEMBER, which is the parameter the caller has to correct.
//!
//! A refused member is NAMED as this refusal names a parameter: the model's own
//! member name and nothing else — no structure that carries it and no position
//! of the collection it was stated in — so a schedule's creation rule stating
//! `Scripts` is refused for `Scripts`, and a member several places of one
//! request state is one parameter to correct, named once. A member judged by a
//! member-level entry AND by a value-level one is the same one parameter, so it
//! too is named once.

use super::*;
use crate::ops::types::{CreateRule, CrossRegionCopyRule, Parameters, Schedule};

/// The wire name of the `PolicyDetails` member that carries a custom policy's
/// optional parameters, which is both the container of the members nested in it
/// and a member a table judges in its own right.
pub(super) const PARAMETERS_MEMBER: &str = "Parameters";

/// One request's whole statement of the configuration a policy is written with,
/// beside the facts about that policy the dimensions are judged against.
///
/// A request states its configuration in two places, and which one carries a
/// member depends on the kind of policy: a custom policy's configuration is the
/// `PolicyDetails` structure alone, while a default policy's `[Default policies
/// only]` members may be stated in the request body instead. Both places are
/// read here, so one member is judged wherever the request stated it. One
/// request may not state a member in both
/// ([`super::DefaultPolicyOnlyRequest::violation`], which runs first).
pub struct WrittenConfiguration<'request> {
    /// The kind of DEFAULT policy the request writes — which decides both what
    /// such a policy targets and what it manages — already resolved from the
    /// member that named it ([`super::default_policy_kind`]) for a create, and
    /// the kind the addressed policy holds, which an update cannot change, for
    /// an update.
    ///
    /// `None` for a request writing a CUSTOM policy, whose `PolicyDetails`
    /// states those facts itself.
    pub default_policy_resource_type: Option<&'request str>,
    /// Whether the policy this request writes carries the MultiAvailabilityZone
    /// class, which is the OTHER kind of policy that holds a
    /// `PolicyDetails$ResourceType` of its own — "[MultiAvailabilityZone
    /// policies only] For MultiAvailabilityZone policies, this value is always
    /// `VOLUME`" — rather than stating what it targets as `ResourceTypes`
    /// ([`Self::held_resource_type`]). The class says what such a policy TARGETS
    /// and nothing about the type it manages, so only that dimension reads it.
    ///
    /// The write path states it, because only it knows the class: a create reads
    /// it off the request's `PolicyClass` and an update off the policy it
    /// addresses, whose class it cannot change (`UpdateLifecyclePolicyRequest`
    /// declares no `PolicyClass` member).
    pub multi_availability_zone: bool,
    /// `Exclusions` as the request BODY states it.
    pub body_exclusions: Option<&'request Exclusions>,
    /// The configuration structure the request states, if any.
    pub details: Option<&'request PolicyDetails>,
    /// The configuration the policy this request writes ALREADY holds, for a
    /// request that updates an existing policy.
    ///
    /// The facts the dimensions are judged on are the policy's OWN — what it
    /// targets and what it manages, neither of which an update may change — so
    /// a request stating no replacement structure is judged against the
    /// configuration the policy keeps, exactly as the stored policy's own reads
    /// read it ([`super::LifecyclePolicyRecord::target_resource_types`],
    /// [`super::LifecyclePolicyRecord::policy_type`]). `None` for a create,
    /// which writes a policy that holds no configuration yet.
    ///
    /// It states those facts only: WHERE this request states a member is read
    /// from [`Self::details`] and [`Self::body_exclusions`] alone, so a member
    /// the stored configuration carries is never refused as one this request
    /// stated.
    pub stored_details: Option<&'request PolicyDetails>,
}

/// One configuration member whose documentation admits some values of the member
/// that decides a dimension.
pub(super) struct RestrictedMember {
    /// The member's own wire name: how another entry of its table names it as
    /// that entry's [`container`](Self::container), and the parameter name a
    /// refusal reports it by.
    pub(super) name: &'static str,
    /// The values its documentation admits, of the member the dimension's table
    /// is judged on — a resource type, a policy type.
    pub(super) admitted: &'static [&'static str],
    /// The configuration member this one is stated INSIDE, for a member nested
    /// in one that the same table also judges: the container's own admission
    /// decides whether this member is judged at all, so a member inside a
    /// refused container is not named a second time. `None` for a member no
    /// entry of its table contains.
    pub(super) container: Option<&'static str>,
    /// Whether a request states it ANYWHERE the configuration carries it: one
    /// occurrence is enough to refuse the member, and several are still the one
    /// parameter the refusal names, so the places are read as a predicate rather
    /// than collected.
    ///
    /// For an entry judging one documented VALUE of a member rather than the
    /// member itself, this reads whether the request states THAT value, so the
    /// entry's [`admitted`](Self::admitted) set is the one that value's own
    /// bullet names and the member is judged against it only where the request
    /// really states it.
    pub(super) stated: fn(&WrittenConfiguration<'_>) -> bool,
}

impl RestrictedMember {
    /// Whether a policy the dimension's member states as `stated` may state this
    /// one: EVERY value it states has to be one this member's documentation
    /// admits, so a configuration is judged on everything it really is rather
    /// than on one of several values it names.
    fn admits(&self, stated: &[&str]) -> bool {
        stated.iter().all(|value| self.admitted.contains(value))
    }
}

impl WrittenConfiguration<'_> {
    /// Why Amazon Data Lifecycle Manager refuses the configuration this request
    /// states for the policy it writes, or `None` when every member it states is
    /// one that policy admits.
    ///
    /// The family's two dimensions are composed HERE, beside the tables they are
    /// judged as: `Parameters` says "the set of valid parameters depends on the
    /// combination of policy type and target resource type", so a configuration
    /// is judged on what the policy TARGETS
    /// ([`WrittenConfiguration::target_resource_type_violation`], in
    /// [`super::target_resource_type`]) and then on the type it MANAGES
    /// ([`WrittenConfiguration::policy_type_violation`], in
    /// [`super::policy_type`]). The target is asked first, since it is the
    /// narrower fact of the two, and the first dimension to refuse answers — so a
    /// member both of them refuse is refused for the target, naming that fact and
    /// the members refused for it alone.
    ///
    /// Both write paths judge their configuration through this one composition,
    /// each stating only the facts about the policy it writes (a create reads
    /// them off the request, an update off the policy it addresses) and lifting
    /// the refusal into its own modeled error, so a create and an update cannot
    /// come to refuse different dimensions of the same request.
    pub fn violation(&self) -> Option<InvalidRequestException> {
        self.target_resource_type_violation()
            .or_else(|| self.policy_type_violation())
    }

    /// The configuration the FACTS a dimension is judged on are read from: the
    /// replacement structure this request states, else the one the policy it
    /// writes already holds ([`Self::stored_details`]).
    ///
    /// A replacement is "the configuration of the lifecycle policy" and so
    /// restates those facts itself (a custom policy's replacement is refused
    /// without `ResourceTypes` — [`super::omitted_configuration_members`] — and
    /// carries the policy's type by then —
    /// [`super::carry_over_policy_type`]); a request stating none asks for no
    /// change of configuration, so the policy's stored one states them.
    ///
    /// Never read to decide WHERE a request states a member: that is the
    /// request's own statement ([`Self::details`]).
    pub(super) fn judged_details(&self) -> Option<&PolicyDetails> {
        self.details.or(self.stored_details)
    }

    /// The `PolicyDetails$ResourceType` the policy this request writes HOLDS, or
    /// `None` for a kind of policy that holds none and states what it targets as
    /// `ResourceTypes` instead.
    ///
    /// Read through the crate's one derivation of the member
    /// ([`super::resource_type_held`]), from the two facts about the kind of
    /// policy this request writes that decide it — the kind of DEFAULT policy it
    /// is ([`Self::default_policy_resource_type`]) and whether it carries the
    /// MultiAvailabilityZone class ([`Self::multi_availability_zone`]) — so a
    /// dimension judged against what a policy targets reads that member exactly
    /// as the stored policy's own reads report it
    /// ([`super::LifecyclePolicyRecord::resource_type`]). A request writing a
    /// DEFAULT policy is exactly one that resolved WHICH kind of default policy
    /// it writes, so that member says both whether the policy is a default one
    /// and what it then holds.
    pub(super) fn held_resource_type(&self) -> Option<&str> {
        super::resource_type_held(
            self.default_policy_resource_type.is_some(),
            self.default_policy_resource_type,
            self.multi_availability_zone,
        )
    }

    /// The members of `table` this request states that a policy whose deciding
    /// member is `stated` does not admit, in the order the table declares them —
    /// empty when every member it states is one that policy admits.
    ///
    /// Each one is named by its own modeled member name alone, which is how this
    /// refusal names a parameter: the member is what the caller has to drop,
    /// whichever structure of the configuration carries it and whichever element
    /// of a list that structure is, so a member several places state is named
    /// ONCE and no containing structure and no index is spelled into the name.
    ///
    /// A member several ENTRIES refuse — the member itself by one sentence and
    /// one of its values by that value's own bullet — is the same one parameter,
    /// so it is named once here as well.
    pub(super) fn refused(&self, table: &[RestrictedMember], stated: &[&str]) -> Vec<String> {
        let mut refused: Vec<String> = Vec::new();
        for member in table.iter().filter(|member| {
            (member.stated)(self) && self.judged(table, member, stated) && !member.admits(stated)
        }) {
            if !refused.iter().any(|named| named == member.name) {
                refused.push(member.name.to_string());
            }
        }
        refused
    }

    /// Whether `member` is judged at all: a member nested in a container the
    /// same table refuses is reported through that container alone.
    fn judged(&self, table: &[RestrictedMember], member: &RestrictedMember, stated: &[&str]) -> bool {
        member.container.is_none_or(|container| {
            table
                .iter()
                .find(|entry| entry.name == container)
                .is_none_or(|entry| entry.admits(stated))
        })
    }

    /// The schedules this request's configuration carries, in the order it
    /// states them — empty for a request that states no `Schedules`.
    fn schedules(&self) -> impl Iterator<Item = &Schedule> {
        self.details
            .into_iter()
            .flat_map(|details| details.schedules.iter().flatten())
    }

    /// Whether this request states a member of the configuration structure
    /// itself, as `stated` reads it out of that structure.
    fn in_details(&self, stated: impl Fn(&PolicyDetails) -> bool) -> bool {
        self.details.is_some_and(stated)
    }

    /// Whether ANY element of `Schedules` this request states carries the member.
    fn in_schedules(&self, stated: impl Fn(&Schedule) -> bool) -> bool {
        self.schedules().any(stated)
    }

    /// Whether any schedule's CREATION RULE carries the member.
    fn in_create_rules(&self, stated: impl Fn(&CreateRule) -> bool) -> bool {
        self.schedules()
            .filter_map(|schedule| schedule.create_rule.as_ref())
            .any(stated)
    }

    /// Whether any CROSS-REGION COPY rule of any schedule carries the member.
    fn in_copy_rules(&self, stated: impl Fn(&CrossRegionCopyRule) -> bool) -> bool {
        self.schedules()
            .flat_map(|schedule| schedule.cross_region_copy_rules.iter().flatten())
            .any(stated)
    }

    /// Whether the configuration's optional `Parameters` carries the member.
    fn in_parameters(&self, stated: impl Fn(&Parameters) -> bool) -> bool {
        self.parameters().is_some_and(stated)
    }

    /// Whether the `Exclusions` this request states carries the member, in
    /// whichever of the two places it stated that structure: the member is the
    /// same parameter either way.
    fn in_exclusions(&self, stated: impl Fn(&Exclusions) -> bool) -> bool {
        self.exclusions().is_some_and(stated)
    }

    /// The optional parameters this request's configuration carries.
    fn parameters(&self) -> Option<&Parameters> {
        self.details.and_then(|details| details.parameters.as_ref())
    }

    /// The exclusion parameters this request states, from whichever of the two
    /// places it stated them in: the request BODY member, else the one nested in
    /// the configuration structure. A request stating them in both places is
    /// refused before this rule runs
    /// ([`super::DefaultPolicyOnlyRequest::violation`]).
    fn exclusions(&self) -> Option<&Exclusions> {
        self.body_exclusions.or_else(|| {
            self.details
                .and_then(|details| details.exclusions.as_ref())
        })
    }
}

/// How Amazon Data Lifecycle Manager states the refusal of parameters that the
/// policy a request writes does not admit: the fixed text below, the member that
/// decided it (`deciding_member`) and the value the request stated for it,
/// wrapped in braces, then the members refused, each by its own modeled member
/// name ([`WrittenConfiguration::refused`]).
///
/// One wording for every dimension, naming the fact the refusal is about:
/// `Parameters` documents the facts together — "the set of valid parameters
/// depends on the combination of policy type and target resource type" — so the
/// two refusals differ only in which of them this request fell outside. The
/// message is built from the request, so it names the members the caller has to
/// correct.
pub(super) fn parameters_invalid_for(
    deciding_member: &str,
    stated: &[&str],
    parameters: &[String],
) -> InvalidRequestException {
    invalid_request(format!(
        "The following parameter(s) are invalid for {deciding_member} {{{}}}: {}",
        stated.join(", "),
        parameters.join(", ")
    ))
}

/// Whether the configuration states `VariableTags`.
///
/// Judged on EVERY element of `Schedules` (`@length(min: 1, max: 4)`), as every
/// other schedule rule is, so a policy is refused when any of its schedules
/// carries the member — and the member is one parameter however many of them do.
/// Every predicate below reads a schedule's members the same way.
///
/// Whether the VALUES those tags carry are the ones the member enumerates is a
/// different sentence of the same member, judged per tag in
/// [`super::variable_tag_value`]: this predicate answers the admission question
/// alone.
pub(super) fn variable_tags_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_schedules(|schedule| schedule.variable_tags.is_some())
}

/// Whether the configuration states the destination of a schedule's creation
/// rule.
pub(super) fn create_rule_location_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_create_rules(|create_rule| create_rule.location.is_some())
}

/// Whether the configuration states `Scripts` on a schedule's creation rule,
/// which is the structure that declares the member.
pub(super) fn scripts_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_create_rules(|create_rule| create_rule.scripts.is_some())
}

/// Whether the configuration states a `FastRestoreRule`.
pub(super) fn fast_restore_rule_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_schedules(|schedule| schedule.fast_restore_rule.is_some())
}

/// Whether the configuration states the snapshot copy `Target` of a cross-Region
/// copy rule.
pub(super) fn copy_rule_target_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_copy_rules(|copy_rule| copy_rule.target.is_some())
}

/// Whether the configuration states `ShareRules`.
pub(super) fn share_rules_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_schedules(|schedule| schedule.share_rules.is_some())
}

/// Whether the configuration states an AMI deprecation rule, for a schedule
/// itself or for one of its cross-Region copies: the two members carry the same
/// name and the same sentence, so one entry judges both and the refusal names
/// that one member.
pub(super) fn deprecate_rule_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_schedules(|schedule| schedule.deprecate_rule.is_some())
        || configuration.in_copy_rules(|copy_rule| copy_rule.deprecate_rule.is_some())
}

/// Whether the configuration states an `ArchiveRule`.
pub(super) fn archive_rule_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_schedules(|schedule| schedule.archive_rule.is_some())
}

/// Whether the configuration states the target resource type of a custom
/// snapshot or AMI policy.
pub(super) fn resource_types_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_details(|details| details.resource_types.is_some())
}

/// Whether the configuration states where the resources it backs up live.
pub(super) fn resource_locations_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_details(|details| details.resource_locations.is_some())
}

/// Whether the configuration says the resources it backs up live in a LOCAL
/// ZONE: the one value of that member whose own bullet carries a bracket of its
/// own, which is judged as this module's documentation describes.
///
/// The list is read for the value it names rather than by position
/// (`ResourceLocationList` is `@length(min: 1, max: 1)`, so a configuration
/// states one), exactly as the pairing beside it reads the same member
/// ([`super::creation_destination`]).
pub(super) fn local_zone_resource_location_stated(
    configuration: &WrittenConfiguration<'_>,
) -> bool {
    configuration.in_details(|details| {
        details
            .resource_locations
            .iter()
            .flatten()
            .any(|location| location == LOCAL_ZONE_RESOURCE_LOCATION)
    })
}

/// Whether the configuration states the tag that identifies its targets.
pub(super) fn target_tags_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_details(|details| details.target_tags.is_some())
}

/// Whether the configuration states schedules of policy-defined actions.
pub(super) fn schedules_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_details(|details| details.schedules.is_some())
}

/// Whether the configuration states the optional parameters structure.
pub(super) fn parameters_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_details(|details| details.parameters.is_some())
}

/// Whether the configuration states the event that activates the policy.
pub(super) fn event_source_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_details(|details| details.event_source.is_some())
}

/// Whether the configuration states the actions performed when it activates.
pub(super) fn actions_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_details(|details| details.actions.is_some())
}

/// Whether the configuration's `Parameters` states `ExcludeBootVolume`.
pub(super) fn exclude_boot_volume_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_parameters(|parameters| parameters.exclude_boot_volume.is_some())
}

/// Whether the configuration's `Parameters` states `NoReboot`.
pub(super) fn no_reboot_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_parameters(|parameters| parameters.no_reboot.is_some())
}

/// Whether the configuration's `Parameters` states `ExcludeDataVolumeTags`.
pub(super) fn exclude_data_volume_tags_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_parameters(|parameters| parameters.exclude_data_volume_tags.is_some())
}

/// Whether the configuration's `Exclusions` states `ExcludeBootVolumes`.
pub(super) fn exclude_boot_volumes_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_exclusions(|exclusions| exclusions.exclude_boot_volumes.is_some())
}

/// Whether the configuration's `Exclusions` states `ExcludeVolumeTypes`.
pub(super) fn exclude_volume_types_stated(configuration: &WrittenConfiguration<'_>) -> bool {
    configuration.in_exclusions(|exclusions| exclusions.exclude_volume_types.is_some())
}
