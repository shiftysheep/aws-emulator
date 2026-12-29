// SPDX-License-Identifier: CC0-1.0

//! The tags a LAUNCH asks for on the resources it creates, read per resource type.
//!
//! ## The rule
//!
//! "The tags to apply to the resources that are created during instance launch"
//! (`RunInstancesRequest$TagSpecifications`, and the same member on
//! `RequestLaunchTemplateData`): each specification tags the resources of ITS OWN
//! `ResourceType`, so one reading answers "what does this launch tag the resources of this
//! type with" for every type a launch creates a resource of — the instance, the EBS volume
//! and the network interfaces it creates. A launch therefore applies a specification's tags
//! to the resources it creates of that type and to nothing else: an `instance` entry never
//! reaches the volume, and a `volume` entry never reaches the instance.
//!
//! One walk for both shapes a launch carries its specifications in, so a launch made
//! directly, a launch made from a launch-template version and a launch another service makes
//! on the account's behalf cannot disagree about which tags land on which resource. A tag
//! with no key names nothing, so it is dropped; one with no value carries the empty value,
//! the way every tag of this service does; and a key given twice for one type keeps the last
//! value, there being no defined winner otherwise.

use std::collections::BTreeMap;

use crate::ops::types::{
    LaunchTemplateTagSpecificationRequest, RequestLaunchTemplateData, SpotFleetTagSpecification,
    Tag, TagSpecification,
};
use crate::state::{
    tag_bytes, tag_limit_exceeded_message, tag_size_problem, LAUNCH_TEMPLATE_ID_TAG,
    LAUNCH_TEMPLATE_VERSION_TAG, MAX_TAGS_PER_RESOURCE, RESOURCE_TYPE_INSTANCE,
    RESOURCE_TYPE_NETWORK_INTERFACE, RESOURCE_TYPE_VOLUME,
};

/// The tags ONE launch applies to the resources it creates, read per resource type.
///
/// The same reading as the functions below, carried as one value so a launch made from a
/// launch source reaches EVERY resource it creates with the tags that source named: the
/// `instance` entries on the instance, the `volume` entries on the EBS volumes its block
/// device mapping creates, and the `network-interface` entries on its interfaces. A launch a
/// FLEET places from a launch-template version is such a launch, so it carries this value from
/// the version it resolved down to the placement that creates those resources — which is what
/// makes the tags on a fleet-launched instance the ones a `RunInstances` naming the same
/// version would apply.
///
/// A `spot-instances-request` entry — the fourth type a launch template may name — tags no
/// resource a launch CREATES: the Spot Instance request is what asks for the launch, and the
/// one a fleet places is the fleet's own, so it is read by neither this nor the launch path.
#[derive(Debug, Clone, Default)]
pub struct LaunchTags {
    /// The tags of the `instance` entries: the launched instance's own.
    pub instance: BTreeMap<String, String>,
    /// The tags of the `volume` entries: those of the EBS volumes the launch creates.
    pub volume: BTreeMap<String, String>,
    /// The tags of the `network-interface` entries: those of the interfaces it creates.
    pub network_interface: BTreeMap<String, String>,
}

impl LaunchTags {
    /// What one launch-template VERSION applies to the resources a launch from it creates,
    /// read per type through [`launch_template_resource_tags`].
    pub fn of_launch_template(data: &RequestLaunchTemplateData) -> Self {
        Self {
            instance: launch_template_resource_tags(data, RESOURCE_TYPE_INSTANCE),
            volume: launch_template_resource_tags(data, RESOURCE_TYPE_VOLUME),
            network_interface: launch_template_resource_tags(
                data,
                RESOURCE_TYPE_NETWORK_INTERFACE,
            ),
        }
    }

    /// What a Spot Fleet's own launch specification applies to the instances its pool
    /// launches: "the type of resource. Currently, the only resource type that is supported is
    /// `instance`" (`SpotFleetTagSpecification$ResourceType`), so a specification names the
    /// instance's tags and nothing else — an entry naming another type names a resource this
    /// launch source cannot tag.
    pub fn of_spot_fleet_launch_specification(
        specifications: &[SpotFleetTagSpecification],
    ) -> Self {
        Self {
            instance: tags_of_resource_type(
                specifications.iter().map(|specification| {
                    (specification.resource_type.as_deref(), &specification.tags)
                }),
                RESOURCE_TYPE_INSTANCE,
            ),
            ..Self::default()
        }
    }

    /// These tags with the instance tags a NEARER source names written over them.
    ///
    /// A fleet reads two sources for the instances one pool launches — the launch-template
    /// version the pool was resolved from, and the `instance` tag specifications the fleet's
    /// own request carried — and the request is the nearer of the two, so a key both spell
    /// takes the value the request gave it. The same precedence a launch another service makes
    /// from a template applies between the version's tags and that service's own.
    pub fn with_instance_tags(mut self, tags: &BTreeMap<String, String>) -> Self {
        self.instance.extend(
            tags.iter()
                .map(|(key, value)| (key.clone(), value.clone())),
        );
        self
    }

    /// These tags with the system tags a launch FROM A LAUNCH TEMPLATE VERSION adds to the
    /// instance it creates, stamped on the instance's own set through the one writer of that
    /// pair ([`apply_launch_template_system_tags`]).
    ///
    /// Applied AFTER [`Self::validate`]: the pair is the SERVICE's own, so it is neither part
    /// of what a caller may ask a resource to carry nor something a request can overwrite.
    pub fn with_launch_template_system_tags(
        mut self,
        launch_template_id: &str,
        version: i64,
    ) -> Self {
        apply_launch_template_system_tags(&mut self.instance, launch_template_id, version);
        self
    }

    /// Refuse a launch source that asks a resource to carry more tags than it may, or a tag
    /// whose key or value is longer than EC2 documents.
    ///
    /// "Each resource can have up to 50 tags" ([`MAX_TAGS_PER_RESOURCE`]) and each key and
    /// value has its own documented length ([`tag_size_problem`]) — and a launch's entries are
    /// RETAINED by every resource it creates of their type, so a launch whose source names more
    /// than a resource may hold would retain them on every record it mints. Asked of the launch
    /// source wherever one is resolved, which is the same bound `RunInstances` holds a launch
    /// to for the same version ([`crate::ops::run_instances`] asks it of the merged
    /// specifications before it launches anything), so one version cannot be launched from two
    /// ways.
    pub fn validate<E>(&self) -> Result<(), crate::scaffolded::Scaffolded<E>> {
        self.tag_problem().map_or(Ok(()), |refusal| {
            Err(crate::scaffolded::Scaffolded::ServiceError(refusal))
        })
    }

    /// What is wrong with these tags, as the refusal it earns — the non-generic half of
    /// [`Self::validate`], for the same reason [`tag_size_problem`] is one: the work is one copy
    /// however many error channels ask for it.
    pub fn tag_problem(&self) -> Option<crate::scaffolded::ServiceError> {
        for tags in [&self.instance, &self.volume, &self.network_interface] {
            if tags.len() > MAX_TAGS_PER_RESOURCE {
                return Some(crate::scaffolded::ServiceError::tag_limit_exceeded(
                    tag_limit_exceeded_message(),
                ));
            }
            if let Some(refusal) = tags
                .iter()
                .find_map(|(key, value)| tag_size_problem(key, value))
            {
                return Some(refusal);
            }
        }
        None
    }

    /// The caller-chosen bytes ONE copy of these tags holds.
    ///
    /// The ONE definition of that charge: a launch source's tags are retained by the Spot
    /// Instance request a fleet places ([`crate::state::SpotInstanceRequestRecord::launch_tags`])
    /// and by every resource the launch creates, so each path that retains a copy charges this
    /// for it and each create asks for it before the write — a copy the byte ceiling
    /// ([`MAX_STORED_BYTES`]) has not been told about is a copy it does not bound.
    pub fn payload_bytes(&self) -> usize {
        [&self.instance, &self.volume, &self.network_interface]
            .into_iter()
            .map(tag_bytes)
            .fold(0usize, usize::saturating_add)
    }
}

/// Stamp onto `tags` the system tags Amazon EC2 itself puts on an instance launched FROM a
/// launch template: the template's id and the NUMBER of the version the launch resolved
/// ([`LAUNCH_TEMPLATE_ID_TAG`] and [`LAUNCH_TEMPLATE_VERSION_TAG`]).
///
/// The ONE writer of that pair, so every launch that reads a version leaves the same two tags
/// behind — a caller's own `RunInstances` naming a template, an EC2 Fleet's pool and a Spot
/// Fleet's — and the version named is the one the launch RAN rather than the `$Latest` or
/// `$Default` alias that selected it, which is what makes the instance's own record say which
/// version produced it.
///
/// They are the SERVICE's tags: written over any key of the same name, since a request may not
/// set a tag under the reserved `aws:` prefix, and nothing caller-chosen is stored by them —
/// the keys are fixed and the values are an id this store minted and a version number — so
/// they make no byte charge of their own.
pub fn apply_launch_template_system_tags(
    tags: &mut BTreeMap<String, String>,
    launch_template_id: &str,
    version: i64,
) {
    tags.insert(
        LAUNCH_TEMPLATE_ID_TAG.to_string(),
        launch_template_id.to_string(),
    );
    tags.insert(
        LAUNCH_TEMPLATE_VERSION_TAG.to_string(),
        version.to_string(),
    );
}

/// The tags `specifications` names for the resources of `resource_type`, as the stored tag
/// map, ordered by key.
///
/// Entries of every other type are left for the reading of THEIR type: a launch creates
/// resources of several kinds and each carries only the tags its own entries name.
pub fn launch_resource_tags(
    specifications: &[TagSpecification],
    resource_type: &str,
) -> BTreeMap<String, String> {
    tags_of_resource_type(
        specifications
            .iter()
            .map(|specification| (specification.resource_type.as_deref(), &specification.tags)),
        resource_type,
    )
}

/// The tags one launch-template VERSION names for the resources of `resource_type` a launch
/// from it creates — the same reading over that version's own specifications, so a version's
/// tags reach a resource exactly as a request's do.
pub fn launch_template_resource_tags(
    data: &RequestLaunchTemplateData,
    resource_type: &str,
) -> BTreeMap<String, String> {
    tags_of_resource_type(
        data.tag_specifications
            .iter()
            .flatten()
            .map(|specification: &LaunchTemplateTagSpecificationRequest| {
                (specification.resource_type.as_deref(), &specification.tags)
            }),
        resource_type,
    )
}

/// The ONE walk both readings above make: every `(ResourceType, Tags)` entry of a launch,
/// merged into the tag map of the resources of `resource_type`.
fn tags_of_resource_type<'spec>(
    entries: impl Iterator<Item = (Option<&'spec str>, &'spec Option<Vec<Tag>>)>,
    resource_type: &str,
) -> BTreeMap<String, String> {
    let mut tags = BTreeMap::new();
    for (named, entry_tags) in entries {
        if named != Some(resource_type) {
            continue;
        }
        for tag in entry_tags.iter().flatten() {
            let Some(key) = tag.key.clone() else { continue };
            tags.insert(key, tag.value.clone().unwrap_or_default());
        }
    }
    tags
}
