// SPDX-License-Identifier: CC0-1.0

//! What a refresh's `Strategy` requires of the DESIRED CONFIGURATION it runs against.
//!
//! The strategy says HOW an instance refresh replaces the group's instances, and one of the
//! two ways it may do that replaces the root volume of an instance that goes on running
//! rather than launching a new instance in its place. That way needs an image to replace the
//! volume ONTO for every instance type the refresh could place, so the model states the rule
//! on the member that carries the image: "For `ReplaceRootVolume` operations: all overrides
//! in the `MixedInstancesPolicy` must specify an ImageId"
//! (`smithy_query(query="doc",shape="LaunchTemplateOverrides",member="ImageId")`).
//!
//! A request whose desired configuration breaks it is refused before any refresh is
//! recorded, so the group's refresh history holds nothing for a refresh that never started
//! — the rule is about the request's own members, so nothing is resolved to decide it.

use crate::ops::types::MixedInstancesPolicy;
use crate::scaffolded::Scaffolded;

/// `RefreshStrategy`'s member that replaces an instance's ROOT VOLUME instead of the
/// instance (`smithy_query(query="shape",shape="RefreshStrategy")`, whose other member is
/// [`super::DEFAULT_REFRESH_STRATEGY`]). The wire spellings of the whole enumeration are
/// `crate::ops::types::REFRESH_STRATEGY_VALUES`.
pub const REPLACE_ROOT_VOLUME_STRATEGY: &str = "ReplaceRootVolume";

/// Whether a refresh running under `strategy` replaces its members' ROOT VOLUMES rather than
/// the members themselves.
///
/// The two strategies are two ways of updating the same group, and this one is named for what
/// it replaces: the image goes onto the volume the instance boots from, so the instance stays
/// where it is ([`super::root_volume_refresh`]). THE ONE reading of that question, so the
/// rule about the images a request must carry and the work the refresh then does cannot
/// disagree about which strategy they are about.
#[must_use]
pub fn replaces_root_volumes(strategy: &str) -> bool {
    strategy == REPLACE_ROOT_VOLUME_STRATEGY
}

/// What Amazon EC2 Auto Scaling answers a root-volume refresh whose desired configuration
/// carries an override with no image to replace onto.
///
/// Fixed text: the sentence states the rule over the whole list of overrides and the way
/// back to it, and carries nothing of the request — neither the override that was missing an
/// image nor the instance type it named — so one wording serves every such configuration,
/// exactly as [`super::refresh_preferences::AUTO_ROLLBACK_WITHOUT_DESIRED_CONFIGURATION_MESSAGE`]
/// does for the other request-shape rule this operation answers. That sentence opens with the
/// typographic apostrophe and this one with the plain one: each is worded as the service
/// words that error class, so neither is spelled from the other.
pub const OVERRIDE_WITHOUT_IMAGE_MESSAGE: &str =
    "The request isn't valid. All overrides in the mixed instances policy specified in the \
     desired configuration must contain an image ID. Specify image IDs for each override and \
     try again.";

/// Whether an override states an image to launch or replace onto: a member left out, or
/// stated empty, states none — the same reading this service gives every other optional
/// string an override carries.
fn states_image(image_id: Option<&str>) -> bool {
    image_id.is_some_and(|image_id| !image_id.trim().is_empty())
}

/// The refusal for a refresh that would replace root volumes against a desired configuration
/// whose mixed instances policy does not give EVERY override an image, and `None` for every
/// other request.
///
/// A root-volume replacement puts an AMI's content onto the volume of an instance that keeps
/// running, so each instance type the policy may place needs the image it would be replaced
/// onto: an override that names none leaves the refresh with nothing to replace that type's
/// volume with, which is why the model states that all of them must specify one. The rule is
/// about the SET of overrides, so an override is weighed whether it names an instance type or
/// states instance requirements, and a policy carrying no overrides at all breaks nothing.
///
/// Decided from the request's own members — the strategy it asks for and the images its
/// overrides state — before anything is resolved or stored, so the refusal leaves the group's
/// refresh history untouched. The other strategy launches a replacement instance from the
/// configuration's own launch source, which carries its own image, so no override of a
/// rolling refresh has to state one.
pub fn override_image_error<E>(
    strategy: &str,
    mixed_instances_policy: Option<&MixedInstancesPolicy>,
) -> Option<Scaffolded<E>> {
    if strategy != REPLACE_ROOT_VOLUME_STRATEGY {
        return None;
    }
    let overrides = mixed_instances_policy?
        .launch_template
        .as_ref()?
        .overrides
        .as_ref()?;
    overrides
        .iter()
        .any(|entry| !states_image(entry.image_id.as_deref()))
        .then(|| Scaffolded::validation_error(OVERRIDE_WITHOUT_IMAGE_MESSAGE))
}
