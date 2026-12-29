// SPDX-License-Identifier: CC0-1.0

//! The Amazon EC2 arms of a backup's two halves: what a backup CAPTURES of an Amazon EBS volume
//! and of an Amazon EC2 instance, and the resource a RESTORE of that recovery point creates back
//! in Amazon EC2.
//!
//! # The rule this module implements
//!
//! A restore "recovers the saved resource identified by an Amazon Resource Name" (the model's doc
//! for `StartRestoreJob`), and the resource belongs to another service: so the restore of a
//! recovery point of an Amazon EC2 resource is performed BY Amazon EC2, from the artefact the
//! recovery point IS ([`super::ec2_recovery_point`]) — the recovery point's own ARN names it —
//! and the `CreatedResourceArn` the job reports names the resource that service now holds.
//!
//! Each of the two protected-resource types Amazon EC2 owns restores through the call that
//! creates a resource FROM that artefact:
//!
//! * an `EBS` recovery point is an EBS SNAPSHOT, so its restore creates a volume from that
//!   snapshot (`ec2:CreateVolume`, "you can create a new empty volume or restore a volume from an
//!   EBS snapshot");
//! * an `EC2` recovery point is an AMI, so its restore LAUNCHES an instance from that image
//!   (`ec2:RunInstances`) — which leaves the instance the backup was taken of running beside it,
//!   the restore creating a resource rather than replacing one.
//!
//! WHAT the created resource is configured as comes from the restore metadata: the pairs the
//! request stated, and behind them the configuration the backup captured of the protected
//! resource, which is what `GetRecoveryPointRestoreMetadata` hands a client for that point
//! ([`super::restore_metadata_value`]). The configuration itself is read from Amazon EC2 when the
//! backup is taken ([`captured_volume`], [`captured_instance`]), never composed here and never
//! read back later from a resource that may since have changed.
//!
//! The one thing a restore does NOT carry over is the instance's user data: an AMI captures the
//! image of the instance's volumes and not the data the launch supplied, so an instance launched
//! from a backup's image has the user data its own launch states and no other. Nothing here reads
//! or writes that member.

use std::collections::BTreeMap;

use smithy_server_runtime::EmbeddedEmulator;

/// The restore-metadata keys an Amazon EBS recovery point carries for the volume's
/// configuration, and that a restore of one reads back.
///
/// SOURCE: the restore metadata AWS Backup publishes for an Amazon EBS recovery point (AWS
/// Backup, *Metadata for Amazon EBS*, which the model's doc for `StartRestoreJob$Metadata`
/// links) — the zone the volume lives in, its type and its size, how it is encrypted and under
/// which key, and the volume the backup was taken of. They are read case-insensitively
/// ([`super::metadata_value`]), so a client that hands the metadata back in another spelling
/// restores the volume it was handed.
const METADATA_AVAILABILITY_ZONE: &str = "availabilityZone";
const METADATA_VOLUME_TYPE: &str = "volumeType";
const METADATA_VOLUME_SIZE: &str = "volumeSize";
const METADATA_ENCRYPTED: &str = "encrypted";
const METADATA_KMS_KEY_ID: &str = "kmsKeyId";
const METADATA_VOLUME_ID: &str = "volumeId";

/// The same for an Amazon EC2 recovery point: the instance the backup was taken of, the type it
/// runs as, the subnet it is attached to, the security groups it is in and the key pair it was
/// launched with (AWS Backup, *Metadata for Amazon EC2*).
const METADATA_INSTANCE_ID: &str = "instanceId";
const METADATA_INSTANCE_TYPE: &str = "instanceType";
const METADATA_SUBNET_ID: &str = "subnetId";
const METADATA_SECURITY_GROUP_IDS: &str = "securityGroupIds";
const METADATA_KEY_NAME: &str = "keyName";

/// How a boolean pair of that metadata is spelled, which is how Amazon EC2's own reads report
/// one (`super::efs_file_system` spells the same pair the same way).
const METADATA_TRUE: &str = "true";
const METADATA_FALSE: &str = "false";

/// The configuration Amazon EC2 reports for the volume `resource_arn` names, for the recovery
/// point a backup of it is about to store.
///
/// An empty map is "nothing was captured", exactly as every other capture reads it
/// (`super::captured_restore_metadata`): a volume that service does not hold describes no
/// configuration, so the point reports only what it can answer from its own stored members.
///
/// Asked with NO store guard held: it makes one in-process call and opens no socket.
pub async fn captured_volume(
    callback: &EmbeddedEmulator,
    region: &str,
    resource_arn: &str,
) -> BTreeMap<String, String> {
    let Some(volume_id) = super::ec2_resource_id_of(resource_arn, super::VOLUME_RESOURCE_PREFIX)
    else {
        return BTreeMap::new();
    };
    let described = super::ec2_client(callback, region)
        .describe_volumes()
        .volume_ids(volume_id)
        .send()
        .await;
    let Some(volume) = described
        .ok()
        .and_then(|answer| answer.volumes.and_then(|held| held.into_iter().next()))
    else {
        return BTreeMap::new();
    };

    let mut metadata = BTreeMap::new();
    metadata.insert(METADATA_VOLUME_ID.to_string(), volume_id.to_string());
    if let Some(zone) = volume.availability_zone.clone() {
        metadata.insert(METADATA_AVAILABILITY_ZONE.to_string(), zone);
    }
    if let Some(volume_type) = volume.volume_type.as_ref() {
        metadata.insert(
            METADATA_VOLUME_TYPE.to_string(),
            volume_type.as_str().to_string(),
        );
    }
    if let Some(size) = volume.size {
        metadata.insert(METADATA_VOLUME_SIZE.to_string(), size.to_string());
    }
    metadata.insert(
        METADATA_ENCRYPTED.to_string(),
        spelled_boolean(volume.encrypted.unwrap_or_default()),
    );
    // A key the volume's own service reports none for is not a key of the account: the pair is
    // reported empty rather than guessed (`super::captured_file_system`).
    metadata.insert(
        METADATA_KMS_KEY_ID.to_string(),
        volume.kms_key_id.clone().unwrap_or_default(),
    );
    metadata
}

/// The same for the instance `resource_arn` names: the configuration a launch of it takes, as
/// Amazon EC2's own read of the instance reports it.
pub async fn captured_instance(
    callback: &EmbeddedEmulator,
    region: &str,
    resource_arn: &str,
) -> BTreeMap<String, String> {
    let Some(instance_id) = super::ec2_resource_id_of(resource_arn, super::INSTANCE_RESOURCE_PREFIX)
    else {
        return BTreeMap::new();
    };
    let described = super::ec2_client(callback, region)
        .describe_instances()
        .instance_ids(instance_id)
        .send()
        .await;
    let Some(instance) = described.ok().and_then(|answer| {
        answer
            .reservations
            .into_iter()
            .flatten()
            .flat_map(|reservation| reservation.instances.unwrap_or_default())
            .next()
    }) else {
        return BTreeMap::new();
    };

    let mut metadata = BTreeMap::new();
    metadata.insert(METADATA_INSTANCE_ID.to_string(), instance_id.to_string());
    if let Some(instance_type) = instance.instance_type.as_ref() {
        metadata.insert(
            METADATA_INSTANCE_TYPE.to_string(),
            instance_type.as_str().to_string(),
        );
    }
    if let Some(subnet_id) = instance.subnet_id.clone().filter(|id| !id.is_empty()) {
        metadata.insert(METADATA_SUBNET_ID.to_string(), subnet_id);
    }
    if let Some(zone) = instance
        .placement
        .as_ref()
        .and_then(|placement| placement.availability_zone.clone())
    {
        metadata.insert(METADATA_AVAILABILITY_ZONE.to_string(), zone);
    }
    if let Some(key_name) = instance.key_name.clone().filter(|name| !name.is_empty()) {
        metadata.insert(METADATA_KEY_NAME.to_string(), key_name);
    }
    let groups: Vec<String> = instance
        .security_groups
        .iter()
        .flatten()
        .filter_map(|group| group.group_id.clone())
        .filter(|group_id| !group_id.is_empty())
        .collect();
    if !groups.is_empty() {
        metadata.insert(
            METADATA_SECURITY_GROUP_IDS.to_string(),
            ::serde_json::Value::from(groups).to_string(),
        );
    }
    metadata
}

/// How `flag` is spelled in restore metadata.
fn spelled_boolean(flag: bool) -> String {
    if flag { METADATA_TRUE } else { METADATA_FALSE }.to_string()
}

/// The tags Amazon EC2 holds for the protected resource `resource_arn` names, for the recovery
/// point a backup of it is about to store (`super::captured_resource_tags`).
///
/// Asked through that service's own read of a resource's tags, which takes the resource's id
/// whichever of the two types it is — "`resource-id` - The ID of the resource" (the filter
/// `DescribeTags` publishes) — so one arm answers for a volume and for an instance. An empty map
/// is "nothing was captured": a resource that service does not hold, and one carrying no tags,
/// both leave the recovery point carrying only the tags the start put on it.
///
/// Asked with NO store guard held: it makes one in-process call and opens no socket.
pub async fn captured_ec2_resource_tags(
    callback: &EmbeddedEmulator,
    region: &str,
    resource_arn: &str,
) -> BTreeMap<String, String> {
    let resource_id = super::ec2_resource_id_of(resource_arn, super::VOLUME_RESOURCE_PREFIX)
        .or_else(|| super::ec2_resource_id_of(resource_arn, super::INSTANCE_RESOURCE_PREFIX));
    let Some(resource_id) = resource_id else {
        return BTreeMap::new();
    };
    let described = super::ec2_client(callback, region)
        .describe_tags()
        .filters(
            ::aws_sdk_ec2::types::Filter::builder()
                .name(FILTER_RESOURCE_ID)
                .values(resource_id)
                .build(),
        )
        .send()
        .await;
    described
        .ok()
        .map(|answer| {
            answer
                .tags
                .unwrap_or_default()
                .into_iter()
                .filter_map(|tag| Some((tag.key?, tag.value.unwrap_or_default())))
                .filter(|(key, _)| !key.is_empty())
                .collect()
        })
        .unwrap_or_default()
}

/// The filter that read is asked under: "`resource-id` - The ID of the resource" (`DescribeTags`).
const FILTER_RESOURCE_ID: &str = "resource-id";

/// Perform the restore of an Amazon EBS recovery point: create, in Amazon EC2, a volume from the
/// SNAPSHOT that recovery point is, and answer what that came to.
///
/// The zone the volume is created in is the one the restore names — "either `AvailabilityZone` or
/// `AvailabilityZoneId` must be specified" for a volume (`CreateVolumeRequest$AvailabilityZone`),
/// so a restore that names none, and whose recovery point captured none, has no place to create
/// the volume and reports that rather than choosing a zone of its own.
pub async fn restore_ebs_volume(
    callback: &EmbeddedEmulator,
    restore: &super::RestoreRequest<'_>,
) -> super::RestoreOutcome {
    let Some(snapshot_id) =
        super::ec2_resource_id_of(restore.recovery_point_arn, super::SNAPSHOT_RESOURCE_PREFIX)
    else {
        return super::RestoreOutcome::Failed(
            "the recovery point names no EBS snapshot, so there is no volume to create".to_string(),
        );
    };
    let Some(zone) = super::restore_metadata_value(restore, METADATA_AVAILABILITY_ZONE) else {
        return super::RestoreOutcome::Failed(format!(
            "the restore metadata names no {METADATA_AVAILABILITY_ZONE}, so there is no zone to \
             create the volume in"
        ));
    };
    let client = super::ec2_client(callback, restore.region);
    let mut create = client
        .create_volume()
        .availability_zone(zone)
        .snapshot_id(snapshot_id)
        .set_volume_type(
            super::restore_metadata_value(restore, METADATA_VOLUME_TYPE)
                .map(::aws_sdk_ec2::types::VolumeType::from),
        )
        // "If you specify a snapshot, the default is the snapshot size" (`CreateVolumeRequest`),
        // so a restore that names no size creates the volume the snapshot's own size.
        .set_size(
            super::restore_metadata_value(restore, METADATA_VOLUME_SIZE)
                .and_then(|size| size.parse::<i32>().ok())
                .filter(|size| *size > 0),
        );
    // "If this equals True, tags included in the backup will be copied to the restored resource"
    // (model doc for `StartRestoreJob$CopySourceTagsToRestoredResource`) — the tags included in
    // the backup are the ones the recovery point carries, and a restore that was not asked for
    // them creates the volume with none.
    if let Some(tags) = requested_tags(restore, ::aws_sdk_ec2::types::ResourceType::Volume) {
        create = create.tag_specifications(tags);
    }
    match create.send().await {
        Ok(created) => match created.volume_id.filter(|id| !id.is_empty()) {
            Some(volume_id) => super::RestoreOutcome::Created(::engine::emulator_arn(
                super::EC2_ARN_NAMESPACE,
                restore.region,
                &format!("{}{volume_id}", super::VOLUME_RESOURCE_PREFIX),
            )),
            None => super::RestoreOutcome::Failed(
                "the restored volume was created but its own service reported no identifier for it"
                    .to_string(),
            ),
        },
        Err(error) => super::RestoreOutcome::Failed(format!(
            "the volume the recovery point was taken of could not be restored: {}",
            ::aws_smithy_types::error::display::DisplayErrorContext(&error)
        )),
    }
}

/// Perform the restore of an Amazon EC2 recovery point: launch, in Amazon EC2, one instance from
/// the AMI that recovery point is, and answer what that came to.
///
/// The launch creates a SECOND instance: the one the backup was taken of is untouched, since a
/// restore recovers the saved resource rather than replacing the live one.
pub async fn restore_ec2_instance(
    callback: &EmbeddedEmulator,
    restore: &super::RestoreRequest<'_>,
) -> super::RestoreOutcome {
    let Some(image_id) =
        super::ec2_resource_id_of(restore.recovery_point_arn, super::IMAGE_RESOURCE_PREFIX)
    else {
        return super::RestoreOutcome::Failed(
            "the recovery point names no machine image, so there is no instance to launch"
                .to_string(),
        );
    };
    let client = super::ec2_client(callback, restore.region);
    let mut launch = client
        .run_instances()
        .image_id(image_id)
        // "The number of instances to launch" (`RunInstancesRequest$MinCount`/`MaxCount`): a
        // restore recovers ONE saved resource, so it launches exactly one instance.
        .min_count(1)
        .max_count(1)
        .set_instance_type(
            super::restore_metadata_value(restore, METADATA_INSTANCE_TYPE)
                .map(::aws_sdk_ec2::types::InstanceType::from),
        )
        .set_subnet_id(
            super::restore_metadata_value(restore, METADATA_SUBNET_ID).map(ToString::to_string),
        )
        .set_key_name(
            super::restore_metadata_value(restore, METADATA_KEY_NAME).map(ToString::to_string),
        );
    let security_group_ids =
        named_identifiers(super::restore_metadata_value(restore, METADATA_SECURITY_GROUP_IDS));
    if !security_group_ids.is_empty() {
        launch = launch.set_security_group_ids(Some(security_group_ids));
    }
    if let Some(tags) = requested_tags(restore, ::aws_sdk_ec2::types::ResourceType::Instance) {
        launch = launch.tag_specifications(tags);
    }
    match launch.send().await {
        Ok(launched) => {
            let instance_id = launched
                .instances
                .into_iter()
                .flatten()
                .filter_map(|instance| instance.instance_id)
                .find(|instance_id| !instance_id.is_empty());
            match instance_id {
                Some(instance_id) => super::RestoreOutcome::Created(::engine::emulator_arn(
                    super::EC2_ARN_NAMESPACE,
                    restore.region,
                    &format!("{}{instance_id}", super::INSTANCE_RESOURCE_PREFIX),
                )),
                None => super::RestoreOutcome::Failed(
                    "the restored instance was launched but its own service reported no \
                     identifier for it"
                        .to_string(),
                ),
            }
        }
        Err(error) => super::RestoreOutcome::Failed(format!(
            "the instance the recovery point was taken of could not be restored: {}",
            ::aws_smithy_types::error::display::DisplayErrorContext(&error)
        )),
    }
}

/// The tag specification a restore creates `resource_type` with, or `None` when it was not asked
/// to copy the backup's tags or the recovery point carries none.
///
/// ONE reading of `CopySourceTagsToRestoredResource` for both Amazon EC2 arms, so a volume and an
/// instance cannot disagree about when the backup's tags land on the restored resource.
fn requested_tags(
    restore: &super::RestoreRequest<'_>,
    resource_type: ::aws_sdk_ec2::types::ResourceType,
) -> Option<::aws_sdk_ec2::types::TagSpecification> {
    if !restore.copy_source_tags || restore.source_tags.is_empty() {
        return None;
    }
    let tags: Vec<::aws_sdk_ec2::types::Tag> = restore
        .source_tags
        .iter()
        .map(|(key, value)| {
            ::aws_sdk_ec2::types::Tag::builder()
                .key(key)
                .value(value)
                .build()
        })
        .collect();
    Some(
        ::aws_sdk_ec2::types::TagSpecification::builder()
            .resource_type(resource_type)
            .set_tags(Some(tags))
            .build(),
    )
}

/// The identifiers a restore-metadata value names, for a key whose value is a LIST of them.
///
/// A list pair of restore metadata is carried as JSON — that is how the capture writes the
/// security groups an instance is in ([`captured_instance`]) and how a client hands one back —
/// and a client that states the list as a plain separated string names the same identifiers, so
/// both are read. An entry that is not an identifier at all (an empty one, a stray separator)
/// names nothing and is dropped.
fn named_identifiers(value: Option<&str>) -> Vec<String> {
    let Some(value) = value else {
        return Vec::new();
    };
    if let Ok(::serde_json::Value::Array(entries)) = ::serde_json::from_str(value) {
        return entries
            .iter()
            .filter_map(|entry| entry.as_str())
            .filter(|entry| !entry.is_empty())
            .map(ToString::to_string)
            .collect();
    }
    value
        .split([',', ' ', '\t'])
        .map(str::trim)
        .filter(|entry| !entry.is_empty())
        .map(ToString::to_string)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A list-valued restore-metadata pair names the identifiers it carries, whichever of the two
    /// forms a client states it in, and nothing for a pair that names none.
    ///
    /// The rows span what the reading generalises over: the JSON array the capture writes (of one
    /// and of several entries, and empty), the separated string a client may hand back, the
    /// spacing around an entry, a stray separator, and a pair stated with nothing at all.
    #[test]
    fn a_list_valued_pair_names_the_identifiers_it_carries() {
        for (case, carried, expected) in [
            ("a pair stated with nothing", None, Vec::new()),
            (
                "a JSON array of one entry",
                Some(r#"["sg-0123456789abcdef0"]"#),
                vec!["sg-0123456789abcdef0"],
            ),
            (
                "a JSON array of several entries",
                Some(r#"["sg-01","sg-02","sg-03"]"#),
                vec!["sg-01", "sg-02", "sg-03"],
            ),
            ("an empty JSON array", Some("[]"), Vec::new()),
            ("one bare identifier", Some("sg-01"), vec!["sg-01"]),
            (
                "a comma-separated list",
                Some("sg-01,sg-02"),
                vec!["sg-01", "sg-02"],
            ),
            (
                "a list spaced around its separators",
                Some("sg-01 , sg-02"),
                vec!["sg-01", "sg-02"],
            ),
            (
                "a list carrying a stray separator",
                Some("sg-01,,sg-02,"),
                vec!["sg-01", "sg-02"],
            ),
            ("a pair stated empty", Some(""), Vec::new()),
        ] {
            let read = named_identifiers(carried);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }

    /// A boolean pair is spelled the way Amazon EC2's own reads spell one.
    #[test]
    fn a_boolean_pair_is_spelled_as_the_owning_service_spells_it() {
        for (case, flag, expected) in [("set", true, "true"), ("unset", false, "false")] {
            let spelled = spelled_boolean(flag);
            assert_eq!(
                spelled, expected,
                "case {case:?}: expected {expected:?}, got {spelled:?}"
            );
        }
    }
}
