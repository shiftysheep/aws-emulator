// SPDX-License-Identifier: CC0-1.0

//! Carrying out the replacement a root volume replacement task was started for: the original
//! root volume off the instance, and the new one attached in its place.
//!
//! "Replaces the EBS-backed root volume for a running instance with a new volume that is
//! restored to the original root volume's launch state, that is restored to a specific
//! snapshot taken from the original root volume, that is restored from an AMI that has the
//! same key characteristics as that of the instance, or that is replaced by a specified
//! volume" (`CreateReplaceRootVolumeTask`) — so the task is not a record of an intention: it
//! CHANGES which volume the instance boots from, and a client that reads the instance back
//! afterwards sees a different volume at its root device.
//!
//! WHEN it changes is the task's own state: "pending: the replacement volume is being
//! created", "in-progress: the original volume is being detached and the replacement volume is
//! being attached", "succeeded: the replacement volume has been successfully attached"
//! (`ReplaceRootVolumeTask$TaskState`). The replacement volume is therefore created while the
//! task is `pending` and the SWAP is made when the task reaches `in-progress`
//! ([`super::ReplaceRootVolumeTaskRecord::in_progress_at`]), which is the state that work is
//! reported under; it is owed by the CLOCK rather than by any later call, and is applied by
//! the next writer
//! ([`ComAmazonawsEc2Amazonec2State::materialize_due_transitions`]) exactly once per task
//! ([`super::ReplaceRootVolumeTaskRecord::replacement_applied`]) — so a caller that reads
//! straight after the create still sees the original volume and one that waits sees the
//! replacement, whether or not anybody called in between.
//!
//! WHAT the instance then reports is the replacement: the root device names the new volume,
//! and an instance whose root volume was restored FROM AN AMI reports that AMI as its own
//! (`Instance$ImageId`), the image its root device now holds having become the image it runs.
//!
//! WHAT becomes of the original is the request's own: "indicates whether the original root
//! volume is to be deleted after the root volume replacement task completes"
//! (`DeleteReplacedRootVolume`), so a task that asked for the delete leaves the account
//! holding one volume and a task that did not leaves the original behind, detached and
//! `available` — the volume a client rolls back to.

use std::time::{Instant, SystemTime};

use crate::ops::types::AttachVolumeOutput;

use super::{
    ComAmazonawsEc2Amazonec2State, VOLUME_ATTACHMENT_STATE_ATTACHED, VolumeRecord, VolumeSpec,
    system_time_to_date_time, zone_id_for_zone_name,
};

impl ComAmazonawsEc2Amazonec2State {
    /// Carry out every root volume replacement whose task has reached `in-progress`.
    ///
    /// Each one was owed at the instant that state fell due whether or not anybody called, so
    /// a reporting operation may materialise it: the swap changes nothing a later caller would
    /// otherwise have seen. Applied once per task, so a second sweep over a task that is
    /// already past that state cannot swap the root volume again.
    pub fn materialize_due_root_volume_replacements(&mut self, now: Instant) {
        let due: Vec<String> = self
            .replace_root_volume_tasks
            .iter()
            .filter(|(_, record)| !record.replacement_applied && now >= record.in_progress_at)
            .map(|(task_id, _)| task_id.clone())
            .collect();
        for task_id in due {
            self.apply_root_volume_replacement(&task_id, now);
        }
    }

    /// Carry out the replacement the task `task_id` was started for.
    ///
    /// The instance's root device is resolved the ONE way this crate resolves it
    /// ([`Self::launched_root_device`]), the volume it currently holds there is the ORIGINAL,
    /// and the replacement is the volume the request named or a new one restored from the
    /// snapshot the task records ([`super::ReplaceRootVolumeTaskRecord`]'s `SnapshotId`, which
    /// the create settled for every form that restores from one). The replacement takes the
    /// size and type of the device it restores — the AMI's own root device for a task that
    /// names an image, and otherwise the volume being replaced, whose size is what a snapshot
    /// of it carries — and its encryption follows the volume it replaces or the image it
    /// restores, raised by that snapshot's own, through the one reading of that every volume
    /// this store mints goes through ([`Self::insert_volume`]).
    ///
    /// A replacement that cannot be carried out at all — the instance is gone, it has no root
    /// device to replace, the volume the request named is no longer one the account holds, or
    /// the volume store had no room for the replacement — settles the task in `failed`
    /// ([`Self::fail_root_volume_replacement`]) rather than leaving it to report `succeeded`
    /// for a swap nothing made.
    fn apply_root_volume_replacement(&mut self, task_id: &str, now: Instant) {
        let Some(record) = self.replace_root_volume_tasks.get_mut(task_id) else {
            return;
        };
        record.replacement_applied = true;
        let instance_id = record.view.instance_id.clone().unwrap_or_default();
        let delete_replaced = record.view.delete_replaced_root_volume == Some(true);
        let snapshot_id = record.view.snapshot_id.clone();
        let restored_image_id = record.view.image_id.clone();
        let requested_volume_id = record.requested_volume_id.clone();
        // The replacement volume was created while the task was `pending` — "the replacement
        // volume is being created" — so by the instant it is attached it has reached
        // `available`, rather than owing the `creating` span a fresh create owes.
        let created_at = now;

        let Some(instance) = self.instances.get(&instance_id) else {
            self.fail_root_volume_replacement(task_id);
            return;
        };
        let zone_name = instance.placement_az.clone();
        let launch_image_id = instance.image_id.clone();
        let Some((device_name, launch_device)) =
            self.launched_root_device(launch_image_id.as_deref())
        else {
            self.fail_root_volume_replacement(task_id);
            return;
        };
        let original = self
            .instance_attachments_at(&instance_id, now)
            .into_iter()
            .find(|(_, attachment)| attachment.device.as_deref() == Some(device_name.as_str()));
        let original_view = original
            .as_ref()
            .and_then(|(volume_id, _)| self.volumes.get(volume_id))
            .map(|record| record.view.clone());
        // The device the replacement is cut from: the root device of the AMI the task restores
        // from, where it names one, and otherwise the volume it replaces.
        let restore_device = restored_image_id
            .as_deref()
            .and_then(|image_id| self.launched_root_device(Some(image_id)))
            .map(|(_, ebs)| ebs);

        let replacement = match requested_volume_id {
            // "The ID of the volume to use for the replacement root volume": the caller's own
            // volume is attached as it stands rather than copied, so a volume the account no
            // longer holds replaces nothing.
            Some(volume_id) => self.volumes.contains_key(&volume_id).then_some(volume_id),
            None => {
                let spec = VolumeSpec {
                    availability_zone: zone_name.clone(),
                    size: restore_device
                        .as_ref()
                        .and_then(|ebs| ebs.volume_size)
                        .or_else(|| original_view.as_ref().and_then(|view| view.size)),
                    volume_type: restore_device
                        .as_ref()
                        .and_then(|ebs| ebs.volume_type.clone())
                        .or_else(|| original_view.as_ref().and_then(|view| view.volume_type.clone())),
                    // "Restored to the original root volume's launch state": a replacement
                    // that restores no other image is the volume being replaced as it was
                    // launched, so it carries that volume's encryption state and key — a root
                    // volume cannot lose its encryption to being replaced. A replacement
                    // restored from an AMI carries that image's device instead, and either way
                    // the snapshot the volume restores raises both where it is itself
                    // encrypted ([`Self::insert_volume`]).
                    encrypted: restore_device
                        .as_ref()
                        .and_then(|ebs| ebs.encrypted)
                        .or_else(|| original_view.as_ref().and_then(|view| view.encrypted)),
                    kms_key_id: restore_device
                        .as_ref()
                        .and_then(|ebs| ebs.kms_key_id.clone())
                        .or_else(|| original_view.as_ref().and_then(|view| view.kms_key_id.clone())),
                    snapshot_id: snapshot_id.clone(),
                    ..VolumeSpec::default()
                };
                let volume_id = self.insert_volume(spec);
                if let Some(record) = volume_id
                    .as_deref()
                    .and_then(|volume_id| self.volumes.get_mut(volume_id))
                {
                    record.available_at = created_at;
                }
                volume_id
            }
        };
        let Some(replacement) = replacement else {
            self.fail_root_volume_replacement(task_id);
            return;
        };
        // A task whose replacement IS the volume already at the root device has nothing to
        // swap: the instance is left holding exactly the attachment it has.
        if original
            .as_ref()
            .is_some_and(|(volume_id, _)| volume_id == &replacement)
        {
            return;
        }

        // The original comes off first, so the device is free for the volume taking its place:
        // "the original volume is being detached and the replacement volume is being attached".
        if let Some((volume_id, attachment)) = original {
            let key = VolumeRecord::attachment_key(&attachment);
            if let Some(record) = self.volumes.get_mut(&volume_id) {
                record.remove_attachment(&key);
            }
            if delete_replaced {
                self.remove_volume(&volume_id);
            }
        }

        // And the replacement goes on at that same device, already `attached`: the task is
        // only reported `succeeded` once "the replacement volume has been successfully
        // attached", so there is no `attaching` span left to serve.
        let trim_state = self
            .volumes
            .get(&replacement)
            .and_then(|record| record.view.trim_on_attach.clone());
        self.attach_volume_to_instance(
            &replacement,
            AttachVolumeOutput {
                volume_id: Some(replacement.clone()),
                instance_id: Some(instance_id.clone()),
                device: Some(device_name.clone()),
                state: Some(VOLUME_ATTACHMENT_STATE_ATTACHED.to_string()),
                attach_time: Some(system_time_to_date_time(SystemTime::now())),
                // "Indicates whether the volume is deleted on instance termination": the root
                // device's own setting, whose documented default for a root volume is `true`.
                delete_on_termination: Some(launch_device.delete_on_termination.unwrap_or(true)),
                associated_resource: None,
                instance_owning_service: None,
                ebs_card_index: launch_device.ebs_card_index.or(Some(0)),
                availability_zone: Some(zone_name.clone()),
                availability_zone_id: zone_id_for_zone_name(&zone_name),
                // "Amazon EBS sets this value from the volume's TrimOnAttach setting when the
                // volume attaches" (`VolumeAttachment$TrimState`) — the replacement's own.
                trim_state,
            },
        );

        // "Restored from an AMI that has the same key characteristics as that of the instance"
        // (`CreateReplaceRootVolumeTask`): the root device now holds that AMI's content, so
        // the instance runs that image — "the ID of the AMI used to launch the instance"
        // (`Instance$ImageId`) is the image its root volume was restored from. A replacement
        // restored from a snapshot or by a volume names no image, so the instance goes on
        // reporting the one it already ran.
        if let Some(image_id) = restored_image_id {
            if let Some(instance) = self.instances.get_mut(&instance_id) {
                instance.image_id = Some(image_id);
            }
        }
    }

    /// Settle the task `task_id` in `failed`: the replacement it owed could not be carried out.
    ///
    /// "Succeeded: the replacement volume has been successfully attached to the instance"
    /// (`ReplaceRootVolumeTask$TaskState`) is a statement about work that was DONE, so a task
    /// whose swap found no instance, no root device or no volume to attach is terminal in
    /// `failed` instead ([`super::REPLACE_ROOT_VOLUME_TASK_STATE_FAILED`]) rather than reaching
    /// `succeeded` on the clock and reporting an outcome nothing performed.
    fn fail_root_volume_replacement(&mut self, task_id: &str) {
        if let Some(record) = self.replace_root_volume_tasks.get_mut(task_id) {
            record.replacement_failed = true;
        }
    }
}
