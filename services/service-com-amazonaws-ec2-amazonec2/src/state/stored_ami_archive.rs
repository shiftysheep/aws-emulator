// SPDX-License-Identifier: CC0-1.0

//! The AMI ARCHIVE OBJECT a store task writes into Amazon S3, read from the EC2 side: the
//! preconditions a store is admitted under, the tag set the stored object carries, and the
//! definition a restore reads back out of it.
//!
//! "Stores an AMI as a single object in an Amazon S3 bucket" (`CreateStoreImageTask`) and
//! "starts a task that restores an AMI from an Amazon S3 object that was previously created by
//! using CreateStoreImageTask" (`CreateRestoreImageTask`): one object is the OUTPUT of the
//! first operation and the INPUT of the second, so both reach it through the same
//! bucket-and-key namespace — Amazon S3's own, over the tree's one construction of the
//! in-process client (`service_common::s3_client`) — and this module is where the two meet.
//! Nothing here opens a socket or names another service crate.
//!
//! Three rules of that object live here, each asked of the service that OWNS what it is about:
//!
//! * an AMI is archived into one bucket ONCE: the archive of an AMI is the object its id
//!   derives the key of ([`super::store_image_object_key`]), so a bucket that already SERVES
//!   that object holds the AMI's archive already and a second store into it is refused
//!   ([`bucket_holds_ami_object`], [`ami_already_in_bucket`]). Asked of the object store,
//!   because the object is its resource: a bucket it no longer serves the object from — one it
//!   was deleted out of — holds the archive no more, and a store into it is admitted again.
//! * an archive holds the DATA of the AMI's snapshots, so an AMI whose snapshots hold no
//!   written block has nothing to archive ([`image_snapshots_hold_no_data`],
//!   [`ami_snapshots_hold_no_data`]). A block is the EBS direct APIs' own resource — they are
//!   the only plane that serves one ([`super::direct_api_snapshots`]) — so the question is put
//!   to that store.
//! * what the object HOLDS is the AMI's own definition ([`super::stored_ami_object`] writes it,
//!   [`StoredAmiDefinition`] reads it back), so a restore mints an image out of what the
//!   archive says rather than out of anything invented for it. An AMI is archived TOGETHER WITH
//!   ITS TAGS, and so are the snapshots its devices restore from ([`image_snapshot_tags`]), so
//!   a restore brings those tags back on the resources it mints ([`restored_tags`]).
//!
//! The READ itself is the tree's one read of an Amazon S3 object
//! (`service_common::s3_object_read::read_object`), so what the store's answer ESTABLISHES is
//! read the one way: only an object the store SERVED establishes that the bucket holds the
//! archive, and an answer that establishes nothing — no object store mounted to ask, a read it
//! would not serve — leaves the precondition unmet rather than refusing the request on it. That
//! is the rule every cross-service hop of this crate follows
//! ([`super::store_image_bucket_region`]).
//!
//! Call the reads here with NO guard of this service's store held: they await.

use ::service_com_amazonaws_ebs_ebs::state as ebs_store;
use ::service_common::s3_object_read::{ObjectRead, read_object};

use crate::ops::types::S3ObjectTag;

use super::*;

/// The most of an AMI archive object this service ever buffers.
///
/// The object is the AMI's own definition written as one JSON document
/// ([`super::stored_ami_object`]) — a few hundred bytes for an AMI with one device — and every
/// caller-chosen string in it is already bounded where the image record holds it (the name, the
/// description and the device list). This is the ceiling that reading is made under, far above
/// what such a document can be, so an object at the address that is NOT one of this service's
/// archives is reported as unreadable rather than buffered whole.
pub const MAX_STORED_AMI_OBJECT_BYTES: usize = 1 << 20;

/// EC2's sentence for a store of an AMI into a bucket that already holds its archive: fixed
/// text end to end, naming neither the AMI nor the bucket.
pub const AMI_ALREADY_IN_BUCKET_MESSAGE: &str =
    "The AMI already exists in the bucket. You can't create multiple copies of an AMI in the \
     same S3 bucket.";

/// Refuse a store of an AMI into a bucket that already holds its archive: HTTP 400
/// [`super::INVALID_REQUEST`], the code this operation answers for a request it cannot carry
/// out.
pub fn ami_already_in_bucket<E>() -> Scaffolded<E> {
    invalid_request(AMI_ALREADY_IN_BUCKET_MESSAGE)
}

/// EC2's sentence for a store of an AMI whose snapshots hold nothing to archive: fixed text end
/// to end.
pub const AMI_SNAPSHOTS_HOLD_NO_DATA_MESSAGE: &str = "The AMI snapshots do not contain any data.";

/// Refuse a store of an AMI whose snapshots hold no written block: HTTP 400
/// [`super::INVALID_REQUEST`].
pub fn ami_snapshots_hold_no_data<E>() -> Scaffolded<E> {
    invalid_request(AMI_SNAPSHOTS_HOLD_NO_DATA_MESSAGE)
}

/// The fixed text EC2 refuses a RESTORE whose AMI name another AMI of the account already
/// carries with.
///
/// The restore words the duplicate-name class its own way — the name follows the sentence
/// directly, with no separator — where a register, a create and a copy of an AMI word it as
/// [`super::invalid_ami_name_duplicate`] does. Both carry EC2's one code for the class
/// ([`super::INVALID_AMI_NAME_DUPLICATE`]).
pub const AMI_NAME_TAKEN_MESSAGE: &str = "The AMI name is taken. Specify a different AMI name.";

/// Refuse a restore whose AMI name is one an AMI of this account and Region already carries:
/// HTTP 400 `InvalidAMIName.Duplicate`.
///
/// "The name must be unique for AMIs in the Region for this account. If you do not provide a
/// name, the new AMI gets the same name as the original AMI"
/// (`CreateRestoreImageTaskRequest$Name`) — so the one variable part is the name the restore
/// resolved, whether the request carried it or the archived AMI did, named as every echoed
/// caller value of this crate is ([`super::echoed_resource_id`]).
pub fn ami_name_taken<E>(name: &str) -> Scaffolded<E> {
    Scaffolded::service_error(
        INVALID_AMI_NAME_DUPLICATE,
        400,
        format!("{AMI_NAME_TAKEN_MESSAGE}{}", echoed_resource_id(name)),
    )
}

/// Whether the bucket `bucket` of `region` SERVES the AMI archive object `object_key`.
///
/// Asked of Amazon S3, because the object is its resource: only an object the store served
/// establishes that the archive is there. Every other answer — no object at that address, a
/// read it would not serve, no object store mounted to ask — establishes nothing, and a store
/// is admitted on it.
///
/// Call it with NO guard of this service's store held — it awaits.
pub async fn bucket_holds_ami_object(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    object_key: &str,
) -> bool {
    let read = read_object(
        ctx.callback(),
        region,
        bucket,
        object_key,
        None,
        MAX_STORED_AMI_OBJECT_BYTES,
    )
    .await;
    matches!(read, ObjectRead::Served(_))
}

/// Whether every snapshot `image`'s devices restore from that the account holds BLOCKS for
/// holds no block at all — the AMI having nothing for an archive to carry.
///
/// A block is the EBS direct APIs' resource, so the question is put to that store
/// ([`super::direct_api_snapshots`] records why that is where a snapshot's blocks live). Only
/// the snapshots that store holds a record of are measured: a snapshot it holds none of is one
/// whose content this emulator has established nothing about, so it neither counts as empty nor
/// as carrying data — and an AMI none of whose snapshots can be measured is not refused here at
/// all.
///
/// Called with THIS store's guard held and none of the EBS store's, which is the one lock order
/// this crate keeps.
pub fn image_snapshots_hold_no_data<Eng: Send + Sync + 'static>(
    engine: &Eng,
    image: &Image,
) -> bool {
    let Some(state) = ebs_store::service_state(engine) else {
        return false;
    };
    let store = state.lock();
    let measured = image
        .block_device_mappings
        .iter()
        .flatten()
        .filter_map(|mapping| mapping.ebs.as_ref())
        .filter_map(|ebs| ebs.snapshot_id.as_deref())
        .filter_map(|snapshot_id| store.snapshots.get(snapshot_id));
    let mut seen = 0usize;
    let mut holding_data = 0usize;
    for snapshot in measured {
        seen = seen.saturating_add(1);
        if !snapshot.blocks.is_empty() {
            holding_data = holding_data.saturating_add(1);
        }
    }
    seen > 0 && holding_data == 0
}

/// The user tags of every snapshot `image`'s devices restore from, keyed by the snapshot's id.
///
/// "Any tags assigned to the snapshot" (`Snapshot$Tags`) live on the snapshot's OWN record, and
/// which plane holds that record follows from which plane created it
/// ([`super::direct_api_snapshots`]) — so each device's snapshot is looked for in this store
/// first and in the plane that serves a block second, and a snapshot neither plane holds
/// contributes no entry rather than an empty one.
///
/// What the archive needs it for: an AMI is stored "together with its tags", so the archive has
/// to carry the tags of the snapshots the AMI's devices restore from as well as the AMI's own
/// ([`super::stored_ami_object`] writes them, [`StoredAmiDevice::tags`] reads them back).
///
/// Called with THIS store's guard held and none of the EBS store's, which is the one lock order
/// this crate keeps.
pub fn image_snapshot_tags<Eng: Send + Sync + 'static>(
    engine: &Eng,
    store: &ComAmazonawsEc2Amazonec2State,
    image: &Image,
) -> BTreeMap<String, Vec<Tag>> {
    let now = SystemTime::now();
    image
        .block_device_mappings
        .iter()
        .flatten()
        .filter_map(|mapping| mapping.ebs.as_ref())
        .filter_map(|ebs| ebs.snapshot_id.as_deref())
        .filter_map(|snapshot_id| {
            let tags = match store.snapshots.get(snapshot_id) {
                Some(record) => record.view.tags.clone(),
                None => super::direct_api_snapshot(engine, snapshot_id, now)?.tags,
            };
            Some((snapshot_id.to_string(), tags.unwrap_or_default()))
        })
        .collect()
}

/// The tags a RESTORE puts on a resource the archive carried `archived` for when the request's
/// tag specifications asked for `requested` on that kind of resource too.
///
/// An AMI is stored together with its tags and the restore recreates the AMI and its snapshots
/// with those tags, so "the tags to apply to the AMI and snapshots on restoration"
/// (`CreateRestoreImageTaskRequest$TagSpecifications`) ADD to what the archive brings back
/// rather than replace it. A key both name is left with the value the REQUEST asked for, the
/// rule stated for a key a tag write already finds in place ("when you specify an existing tag
/// key, the value is overwritten with the new value", `CreateTags`), and the archived order is
/// kept so the restored resource reports its tags in the order the stored one did.
pub fn restored_tags(archived: &[Tag], requested: &[Tag]) -> Vec<Tag> {
    let mut restored: Vec<Tag> = archived.to_vec();
    for tag in requested {
        match restored.iter_mut().find(|kept| kept.key == tag.key) {
            Some(kept) => kept.value = tag.value.clone(),
            None => restored.push(tag.clone()),
        }
    }
    restored
}

/// The `x-amz-tagging` header the AMI object is written with for `tags`, or `None` for a store
/// that asked for no object tag at all.
///
/// "The tags to apply to the AMI object that will be stored in the Amazon S3 bucket"
/// (`CreateStoreImageTaskRequest$S3ObjectTags`) are tags of an Amazon S3 OBJECT, so they travel
/// to the write that stores it in the form Amazon S3 takes a tag set in: "the tag-set must be
/// encoded as URL Query parameters" (`PutObjectRequest$Tagging`). Both halves of each pair are
/// percent-encoded, so a key or a value carrying a character that grammar gives a meaning to
/// stands there as its escape and the object store stores the text the request named.
pub fn s3_object_tagging_header(tags: &[S3ObjectTag]) -> Option<String> {
    const UNRESERVED: &::percent_encoding::AsciiSet = ::percent_encoding::NON_ALPHANUMERIC;
    let encode = |text: &str| ::percent_encoding::utf8_percent_encode(text, UNRESERVED).to_string();
    let header = tags
        .iter()
        .map(|tag| {
            format!(
                "{}={}",
                encode(tag.key.as_deref().unwrap_or_default()),
                encode(tag.value.as_deref().unwrap_or_default())
            )
        })
        .collect::<Vec<String>>()
        .join("&");
    (!header.is_empty()).then_some(header)
}

/// One device of an archived AMI, as the archive object records it.
#[derive(Debug, Clone, Default)]
pub struct StoredAmiDevice {
    /// "The device name" (`BlockDeviceMapping$DeviceName`) the AMI restores this device at.
    pub device_name: Option<String>,
    /// "The virtual device name" (`BlockDeviceMapping$VirtualName`) of an instance store
    /// device.
    pub virtual_name: Option<String>,
    /// The snapshot the ARCHIVED AMI's device restores from, whose blocks the snapshot a
    /// restore mints for this device holds.
    pub snapshot_id: Option<String>,
    /// "The size of the volume, in GiBs" (`EbsBlockDevice$VolumeSize`).
    pub volume_size: Option<i32>,
    /// "The volume type" (`EbsBlockDevice$VolumeType`).
    pub volume_type: Option<String>,
    /// "Indicates whether the encryption state of an EBS volume is changed"
    /// (`EbsBlockDevice$Encrypted`), as the archived device reports it.
    pub encrypted: Option<bool>,
    /// "Any tags assigned to the snapshot" (`Snapshot$Tags`) the ARCHIVED device restored
    /// from, which the snapshot a restore mints for this device carries
    /// ([`restored_tags`]).
    pub tags: Vec<Tag>,
}

/// The AMI an archive object holds, as the members [`super::stored_ami_object`] wrote into it.
///
/// Every member is read off the object, and nothing here is derived from the request that
/// named it: a restore reports the AMI the archive describes rather than one this emulator
/// invented for an object it could not read.
#[derive(Debug, Clone, Default)]
pub struct StoredAmiDefinition {
    /// "The ID of the AMI" the archive was made of, which is the AMI a restore of this object
    /// descends from.
    pub image_id: Option<String>,
    /// "The name of the AMI that was provided during image creation" (`Image$Name`) — the name
    /// a restore that names none of its own takes.
    pub name: Option<String>,
    /// "The description of the AMI that was provided during image creation"
    /// (`Image$Description`).
    pub description: Option<String>,
    /// "The architecture of the image" (`Image$Architecture`).
    pub architecture: Option<String>,
    /// "This value is set to `windows` for Windows AMIs" (`Image$Platform`).
    pub platform: Option<String>,
    /// "The platform details associated with the billing code of the AMI"
    /// (`Image$PlatformDetails`).
    pub platform_details: Option<String>,
    /// "The operation of the Amazon EC2 instance and the billing code that is associated with
    /// the AMI" (`Image$UsageOperation`).
    pub usage_operation: Option<String>,
    /// "The device name of the root device volume" (`Image$RootDeviceName`).
    pub root_device_name: Option<String>,
    /// "The type of root device used by the AMI" (`Image$RootDeviceType`).
    pub root_device_type: Option<String>,
    /// "The type of virtualization of the AMI" (`Image$VirtualizationType`).
    pub virtualization_type: Option<String>,
    /// "The boot mode of the image" (`Image$BootMode`).
    pub boot_mode: Option<String>,
    /// "If `v2.0`, it indicates that IMDSv2 is specified in the AMI" (`Image$ImdsSupport`).
    pub imds_support: Option<String>,
    /// "If the image is configured for NitroTPM support, the value is `v2.0`"
    /// (`Image$TpmSupport`).
    pub tpm_support: Option<String>,
    /// "Indicates whether enhanced networking with the Intel 82599 Virtual Function interface
    /// is enabled" (`Image$SriovNetSupport`).
    pub sriov_net_support: Option<String>,
    /// "Specifies whether enhanced networking with ENA is enabled" (`Image$EnaSupport`).
    pub ena_support: Option<bool>,
    /// "The kernel associated with the image" (`Image$KernelId`).
    pub kernel_id: Option<String>,
    /// "The RAM disk associated with the image" (`Image$RamdiskId`).
    pub ramdisk_id: Option<String>,
    /// "Any block device mapping entries" (`Image$BlockDeviceMappings`) the archived AMI
    /// describes.
    pub block_device_mappings: Vec<StoredAmiDevice>,
    /// "Any tags assigned to the image" (`Image$Tags`) the archive was made of, which the AMI
    /// a restore of this object mints carries ([`restored_tags`]).
    pub tags: Vec<Tag>,
}

impl StoredAmiDefinition {
    /// The AMI the archive object `body` holds, or `None` for bytes that are not one of this
    /// service's archive objects at all.
    ///
    /// An archive names the AMI it was made of, so a document that names none is no archive:
    /// that is what tells an object this service wrote from any other object a caller staged at
    /// the same address.
    pub fn from_object(body: &[u8]) -> Option<Self> {
        let document: ::serde_json::Value = ::serde_json::from_slice(body).ok()?;
        let text = |member: &str| -> Option<String> {
            document
                .get(member)
                .and_then(::serde_json::Value::as_str)
                .map(str::to_string)
        };
        let image_id = text("imageId").filter(|image_id| !image_id.is_empty())?;
        Some(Self {
            image_id: Some(image_id),
            name: text("name"),
            description: text("description"),
            architecture: text("architecture"),
            platform: text("platform"),
            platform_details: text("platformDetails"),
            usage_operation: text("usageOperation"),
            root_device_name: text("rootDeviceName"),
            root_device_type: text("rootDeviceType"),
            virtualization_type: text("virtualizationType"),
            boot_mode: text("bootMode"),
            imds_support: text("imdsSupport"),
            tpm_support: text("tpmSupport"),
            sriov_net_support: text("sriovNetSupport"),
            ena_support: document
                .get("enaSupport")
                .and_then(::serde_json::Value::as_bool),
            kernel_id: text("kernelId"),
            ramdisk_id: text("ramdiskId"),
            block_device_mappings: document
                .get("blockDeviceMappings")
                .and_then(::serde_json::Value::as_array)
                .map(|mappings| mappings.iter().map(stored_ami_device).collect())
                .unwrap_or_default(),
            tags: stored_ami_tags(&document),
        })
    }
}

/// One device of the archive document, as [`super::stored_ami_object`] wrote it.
fn stored_ami_device(mapping: &::serde_json::Value) -> StoredAmiDevice {
    let text = |member: &str| -> Option<String> {
        mapping
            .get(member)
            .and_then(::serde_json::Value::as_str)
            .map(str::to_string)
    };
    StoredAmiDevice {
        device_name: text("deviceName"),
        virtual_name: text("virtualName"),
        snapshot_id: text("snapshotId"),
        volume_size: mapping
            .get("volumeSize")
            .and_then(::serde_json::Value::as_i64)
            .and_then(|size| i32::try_from(size).ok()),
        volume_type: text("volumeType"),
        encrypted: mapping
            .get("encrypted")
            .and_then(::serde_json::Value::as_bool),
        tags: stored_ami_tags(mapping),
    }
}

/// The tag set the archive document `holder` carries, as [`super::stored_ami_object`] wrote it:
/// one entry per tag, each with the key and the value the tagged resource reported.
///
/// A document that carries no tag member at all — one written before the archive recorded tags,
/// or an object of some other shape — carries no tag, which is the same answer as a resource
/// that was tagged with none.
fn stored_ami_tags(holder: &::serde_json::Value) -> Vec<Tag> {
    holder
        .get("tags")
        .and_then(::serde_json::Value::as_array)
        .map(|tags| {
            tags.iter()
                .map(|tag| {
                    let text = |member: &str| -> Option<String> {
                        tag.get(member)
                            .and_then(::serde_json::Value::as_str)
                            .map(str::to_string)
                    };
                    Tag {
                        key: text("key"),
                        value: text("value"),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// The archived AMI the object at `bucket`/`object_key` of `region` holds, or `None` when the
/// object store did not serve one this service can read.
///
/// The ONE read a restore makes of its own input: the object is Amazon S3's resource, so it is
/// fetched through the service that owns it, over the same bucket-and-key namespace the store
/// task writes into — a restore of a key a Completed store task reported therefore reads the
/// very object that task wrote.
///
/// Call it with NO guard of this service's store held — it awaits.
pub async fn read_stored_ami_definition(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    bucket: &str,
    object_key: &str,
) -> Option<StoredAmiDefinition> {
    let read = read_object(
        ctx.callback(),
        region,
        bucket,
        object_key,
        None,
        MAX_STORED_AMI_OBJECT_BYTES,
    )
    .await;
    let ObjectRead::Served(body) = read else {
        return None;
    };
    StoredAmiDefinition::from_object(&body)
}
