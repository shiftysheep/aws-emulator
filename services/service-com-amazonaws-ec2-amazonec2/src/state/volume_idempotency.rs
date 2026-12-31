// SPDX-License-Identifier: CC0-1.0

//! What one EBS-volume `ClientToken` claimed: the members of a stored volume the REQUEST that
//! minted it decided, and how the volume COPY words a replay that does not match them.
//!
//! "Unique, case-sensitive identifier that you provide to ensure the idempotency of the
//! request" (`CreateVolumeRequest$ClientToken` and `CopyVolumesRequest$ClientToken`, both
//! `@idempotencyToken`): a token names the ONE request it was spent on, so a repeat of that
//! request answers with the volume the first one minted and writes nothing, while a request
//! carrying that token with ANY different parameter is not that request at all and is refused
//! HTTP 400 [`super::IDEMPOTENT_PARAMETER_MISMATCH`] rather than minting a second volume.
//!
//! Both paths that mint a volume share one token map
//! ([`super::ComAmazonawsEc2Amazonec2State::volume_client_tokens`]), so they share the one
//! comparison here: [`RequestedVolume`] is read off the STORED volume rather than from a second
//! copy of the request, which is why a token spent on a create and replayed on a copy — or the
//! other way round — is a mismatch too.
//!
//! Split out of [`super::volumes`] so each file holds one concern, and re-exported from
//! [`crate::state`], so a handler reaches these as `crate::state::<item>` like every other
//! primitive there.

use super::*;

/// The members of a stored volume that the REQUEST which minted it decided.
///
/// What two calls carrying one `ClientToken` must agree on for the token to name one volume:
/// anything else makes the second call a different request. The members the SERVICE derives —
/// the id, the ARN, the owning account, the creation instant, the attachments and the state
/// the clock moves — are deliberately absent: they follow from the ones here, so comparing
/// them would make a replay differ from itself.
///
/// `encrypted` holds the EFFECTIVE state the volume was created in rather than the member the
/// request sent, so a token replayed while the Region's EBS encryption-by-default setting is
/// unchanged still matches, and the `availability_zone` is the resolved zone's name, so naming
/// one zone by its name and then by its id is not a difference.
#[derive(Debug, PartialEq, Eq)]
pub struct RequestedVolume {
    /// The zone the volume holds its data in: named by a create, and the SOURCE's own zone for
    /// a copy ("within the same Availability Zone", `CopyVolumes`).
    pub availability_zone: Option<String>,
    /// "The size of the volume, in GiBs" (`Volume$Size`).
    pub size: Option<i32>,
    /// "The volume type" (`Volume$VolumeType`), defaulted by the request's own reading of it.
    pub volume_type: Option<String>,
    /// "The number of I/O operations per second (IOPS)" (`Volume$Iops`).
    pub iops: Option<i32>,
    /// "The throughput that the volume supports, in MiB/s" (`Volume$Throughput`).
    pub throughput: Option<i32>,
    /// "Indicates whether Amazon EBS Multi-Attach is enabled" (`Volume$MultiAttachEnabled`).
    pub multi_attach_enabled: Option<bool>,
    /// The volume's Multi-Availability Zone configuration as the two members of it a request
    /// decides: the configuration type, and the standby Availability Zones BY NAME, whichever
    /// spelling the request named them by — so naming one standby zone by its name and then by
    /// its id is not a difference. `None` for a volume with a single replica.
    pub multi_az_configuration: Option<(String, Vec<String>)>,
    /// "Indicates whether the volume supports TRIM on attach" (`Volume$TrimOnAttach`), which a
    /// create may name and a copy takes from its own type.
    pub trim_on_attach: Option<String>,
    /// Whether the volume is encrypted (`Volume$Encrypted`), as the volume really was created.
    pub encrypted: Option<bool>,
    /// The KMS key the volume is encrypted under (`Volume$KmsKeyId`).
    pub kms_key_id: Option<String>,
    /// "The snapshot from which the volume was created, if applicable"
    /// (`Volume$SnapshotId`), read through [`named_volume_source`]: a volume created empty
    /// carries no snapshot whether the member is absent or carries no id.
    pub snapshot_id: Option<String>,
    /// "The ID of the source volume from which the volume copy was created. Only for volume
    /// copies" (`Volume$SourceVolumeId`), read through [`named_volume_source`] for the same
    /// reason — and `None` for every volume a create minted, so one token cannot name both a
    /// create's volume and a copy.
    pub source_volume_id: Option<String>,
    /// The volume's tags as a SET — sorted key/value pairs — because the order a request names
    /// its tags in is not a difference between two requests.
    pub tags: Vec<(String, String)>,
}

impl RequestedVolume {
    /// The same members, read back off a volume this store already holds.
    #[must_use]
    pub fn of(view: &VolumeView) -> Self {
        let mut tags: Vec<(String, String)> = view
            .tags
            .iter()
            .flatten()
            .map(|tag| {
                (
                    tag.key.clone().unwrap_or_default(),
                    tag.value.clone().unwrap_or_default(),
                )
            })
            .collect();
        tags.sort();
        Self {
            availability_zone: view.availability_zone.clone(),
            size: view.size,
            volume_type: view.volume_type.clone(),
            iops: view.iops,
            throughput: view.throughput,
            multi_attach_enabled: view.multi_attach_enabled,
            multi_az_configuration: Self::multi_az_of(
                view.multi_availability_zone_configuration.as_ref(),
            ),
            trim_on_attach: view.trim_on_attach.clone(),
            encrypted: view.encrypted,
            kms_key_id: view.kms_key_id.clone(),
            snapshot_id: named_volume_source(view.snapshot_id.as_deref()),
            source_volume_id: named_volume_source(view.source_volume_id.as_deref()),
            tags,
        }
    }

    /// A Multi-Availability Zone configuration as the comparison reads it: its type and its
    /// standby zone names, which is what two calls carrying one token must agree on.
    #[must_use]
    pub fn multi_az_of(
        configuration: Option<&MultiAvailabilityZoneVolumeConfiguration>,
    ) -> Option<(String, Vec<String>)> {
        let configuration = configuration?;
        Some((
            configuration.configuration_type.clone().unwrap_or_default(),
            configuration
                .standby_availability_zones
                .iter()
                .flatten()
                .map(|standby| standby.availability_zone.clone().unwrap_or_default())
                .collect(),
        ))
    }
}

/// The resource a volume was made FROM, as the comparison reads it: the id when one is named,
/// and nothing at all otherwise.
///
/// A volume this store mints reports the member it has no source for as carrying no id rather
/// than as absent ("the member carries no snapshot rather than being absent for a volume
/// created empty", [`super::ComAmazonawsEc2Amazonec2State::insert_volume`]), while a request
/// that names no source leaves the member out — the same fact told two ways, so both read as
/// no source here.
#[must_use]
pub fn named_volume_source(value: Option<&str>) -> Option<String> {
    value
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

/// The message EC2 answers a volume COPY that reused a `ClientToken` for another request with,
/// as the recorded refusal of a replayed `CopyVolumes` token words it.
///
/// FIXED text end to end: it states the condition and interpolates nothing from the request —
/// not the token, not the member that differs — so the whole sentence is the template rather
/// than one run's sample of it. The code is the error class's and is named once for the whole
/// service; the SENTENCE is the operation's, because EC2 does not word the class the same way
/// on every action that takes a token — a reused `CreateVolume` token is refused the clause
/// [`super::IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`] states, and the `NetworkInsights*` surface
/// words it its own way again
/// ([`super::NETWORK_INSIGHTS_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`]).
pub const COPY_VOLUMES_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE: &str =
    "The same idempotency token was used for a request with different input parameters.";

/// Refuse a volume COPY that reuses a `ClientToken` for a request that token did not name:
/// HTTP 400 [`super::IDEMPOTENT_PARAMETER_MISMATCH`] with
/// [`COPY_VOLUMES_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE`].
///
/// The ONE construction of that refusal for the copy, so the handler and the suites that
/// assert it cannot drift apart.
#[must_use]
pub fn copy_volumes_idempotent_parameter_mismatch<E>() -> crate::scaffolded::Scaffolded<E> {
    crate::scaffolded::Scaffolded::service_error(
        IDEMPOTENT_PARAMETER_MISMATCH,
        400,
        COPY_VOLUMES_IDEMPOTENT_PARAMETER_MISMATCH_MESSAGE,
    )
}
