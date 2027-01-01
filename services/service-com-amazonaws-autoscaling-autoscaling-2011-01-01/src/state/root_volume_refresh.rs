// SPDX-License-Identifier: CC0-1.0

//! Replacing the ROOT VOLUME of a group's member, which is what an instance refresh under the
//! `ReplaceRootVolume` strategy does instead of replacing the member.
//!
//! The strategy says HOW a refresh updates the group: `Rolling` launches a replacement
//! instance and takes the old one out, while `ReplaceRootVolume` leaves the instance where it
//! is and puts the configuration's image onto the volume it boots from — which is why the
//! member that strategy needs is an image for every instance type the configuration could
//! place ("for `ReplaceRootVolume` operations: all overrides in the `MixedInstancesPolicy`
//! must specify an ImageId",
//! `smithy_query(query="doc",shape="LaunchTemplateOverrides",member="ImageId")`, the rule
//! [`super::refresh_strategy`] holds a request to). The instance keeps its id, keeps running,
//! and reports the image its root device now holds.
//!
//! The replacement itself is Amazon EC2's work and is made WHERE IT LIVES: the account's own
//! root volume replacement is a task of that service
//! ([`ec2::ReplaceRootVolumeTaskRecord`], what `CreateReplaceRootVolumeTask` starts and
//! `DescribeReplaceRootVolumeTasks` reports), so this module starts one per member rather
//! than writing a volume of its own — the swap is then carried out on Amazon EC2's clock by
//! that service's own writer, exactly as it is for a client that asks for one. A member whose
//! replacement that service would not carry out — an instance it no longer holds, one that is
//! not running, an image whose architecture the instance's type does not run — gets none, and
//! the refresh fails rather than reporting a replacement nothing made.
//!
//! LOCKING. Amazon EC2's store is taken and given back inside each call here, and this
//! service's own store is NOT held by them: the refresh driver calls them while holding its
//! own, which is the order the launches beside them take ([`super::ec2_instances`], whose
//! header states it).

use ::std::time::SystemTime;

use ::service_com_amazonaws_ec2_amazonec2::ops::types::ReplaceRootVolumeTask;
use ::service_com_amazonaws_ec2_amazonec2::state as ec2;

use crate::ops::types::{LaunchTemplateSpecification, MixedInstancesPolicy};

/// Whether the ORIGINAL root volume goes away once the replacement is attached.
///
/// "Indicates whether the original root volume is to be deleted after the root volume
/// replacement task completes" (`CreateReplaceRootVolumeTaskRequest$DeleteReplacedRootVolume`):
/// the volume a group's member booted from is the group's own, created by the launch that
/// placed that member and nothing a client asked for, so the refresh does not leave it behind
/// for the account to pay for — exactly as the termination of a member takes its root volume
/// with it.
const DELETE_REPLACED_ROOT_VOLUME: bool = true;

/// The AMI a member of `instance_type` is refreshed ONTO, read off the configuration the
/// refresh is moving the group to.
///
/// An override states the image for the instance type it names ("the ID of the Amazon Machine
/// Image (AMI) to use for instances launched with this override",
/// `LaunchTemplateOverrides$ImageId`), so the image a member is replaced onto is the one the
/// override for ITS type carries; a configuration whose overrides name no such type, and one
/// with no overrides at all, states its image on the launch-template version itself, which is
/// read from the account's own Amazon EC2 store the way every other reader of a version reads
/// it ([`super::ec2_instances::launch_template_data`]).
///
/// `None` where the configuration names no image at all, which leaves the replacement
/// restoring the instance's own launch state — the form a task that names no image takes.
pub fn refreshed_image<Eng: Send + Sync + 'static>(
    engine: &Eng,
    launch_template: Option<&LaunchTemplateSpecification>,
    mixed_instances_policy: Option<&MixedInstancesPolicy>,
    instance_type: Option<&str>,
) -> Option<String> {
    let policy_template = mixed_instances_policy.and_then(|policy| policy.launch_template.as_ref());
    let overrides = policy_template.and_then(|template| template.overrides.as_ref());
    let stated = |image_id: Option<&String>| {
        image_id
            .map(|image_id| image_id.trim().to_string())
            .filter(|image_id| !image_id.is_empty())
    };
    if let Some(overrides) = overrides {
        // The override for this member's own instance type, and otherwise the first one that
        // states an image: a member whose type no override names is still a member the
        // configuration has an image for, since every override of a root-volume refresh
        // carries one.
        let matching = overrides
            .iter()
            .find(|entry| {
                entry.instance_type.as_deref().map(str::trim) == instance_type.map(str::trim)
                    && instance_type.is_some()
            })
            .or_else(|| {
                overrides
                    .iter()
                    .find(|entry| stated(entry.image_id.as_ref()).is_some())
            });
        if let Some(image_id) = matching.and_then(|entry| stated(entry.image_id.as_ref())) {
            return Some(image_id);
        }
    }
    let specification = launch_template.or_else(|| {
        policy_template.and_then(|template| template.launch_template_specification.as_ref())
    })?;
    let data = super::ec2_instances::launch_template_data(engine, specification)?;
    stated(data.image_id.as_ref())
}

/// Start the root volume replacement of `instance_id` from `image_id`, answering whether
/// Amazon EC2 took it on.
///
/// `false` says there is no replacement to make: this engine carries no Amazon EC2 store, the
/// instance is not one that service holds, it is not running — "replaces the EBS-backed root
/// volume for a running instance" (`CreateReplaceRootVolumeTask`) — the image's architecture is
/// not one the instance's type runs
/// ([`ec2::ComAmazonawsEc2Amazonec2State::replacement_architecture_mismatch`]), or that store
/// has no room for another task. The caller ends the refresh on it, the way it ends one whose
/// replacement Amazon EC2 could not place.
pub fn start_replacement<Eng: Send + Sync + 'static>(
    engine: &Eng,
    instance_id: &str,
    image_id: Option<&str>,
    started_at: SystemTime,
) -> bool {
    let Some(state) = ec2::service_state(engine) else {
        return false;
    };
    let mut store = state.lock();
    // This call writes, so the moves the clock already owed the instances are applied before
    // the state below is read: whether the instance is running is a question about NOW.
    store.materialize_due_transitions();
    let Some(instance) = store.instances.get(instance_id) else {
        return false;
    };
    if instance.state != ec2::InstanceStateName::Running {
        return false;
    }
    let instance_type = instance.instance_type.clone();
    let restored_image = image_id
        .map(str::to_string)
        .filter(|image_id| !image_id.trim().is_empty());
    if let Some(image_id) = restored_image.as_deref() {
        if store
            .replacement_architecture_mismatch(image_id, &instance_type)
            .is_some()
        {
            return false;
        }
    }
    if !store.has_replace_root_volume_task_capacity() {
        return false;
    }
    // The snapshot the replacement volume is cut from, settled the ONE way that service
    // settles it for a replacement restored from an image
    // ([`ec2::ComAmazonawsEc2Amazonec2State::image_root_snapshot_id_for_restore`]), so a task
    // this refresh starts names the same snapshot a client's own task restoring from that AMI
    // would.
    let snapshot_id = restored_image
        .as_deref()
        .and_then(|image_id| store.image_root_snapshot_id_for_restore(image_id));
    let view = ReplaceRootVolumeTask {
        // Minted by the store at the insert, so an id is never chosen twice.
        replace_root_volume_task_id: None,
        instance_id: Some(instance_id.to_string()),
        // Derived by the record from the clock, not stored on the view.
        task_state: None,
        start_time: Some(ec2::iso8601_utc(started_at)),
        complete_time: None,
        // The task is the refresh's own work rather than a resource a client named, so it
        // carries the tags a request stated: none.
        tags: Some(Vec::new()),
        image_id: restored_image,
        snapshot_id,
        delete_replaced_root_volume: Some(DELETE_REPLACED_ROOT_VOLUME),
    };
    store.insert_replace_root_volume_task(
        ec2::ReplaceRootVolumeTaskRecord::starting_now(view, started_at, None),
        // No `ClientToken`: nothing replays this task, the refresh asks for it once.
        None,
    );
    true
}
