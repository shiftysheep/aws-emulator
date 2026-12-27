// SPDX-License-Identifier: CC0-1.0

//! The rules a CONFIGURATION a request would put an application on has to satisfy, over and
//! above the modelled constraints on its members. Each is judged BEFORE anything is stored, so
//! a refused request leaves the stored configuration, the application's version and its
//! `ConditionalToken` exactly as they were.
//!
//! The three:
//!
//! * a sub-configuration left to the SERVICE carries no values of the caller's own
//!   ([`monitoring_update_refusal`]): "You must set this property to `CUSTOM` in order to set
//!   the `LogLevel` or `MetricsLevel` parameters"
//!   (`MonitoringConfigurationUpdate$ConfigurationTypeUpdate`);
//! * an UPDATE cannot leave an application taking snapshots with checkpointing turned off
//!   ([`snapshots_without_checkpoints_refusal`]), since a snapshot is taken from a checkpoint;
//! * the Amazon S3 object an application's CODE is read from is one the object store can serve
//!   ([`missing_code_object_refusal`]) at the bucket, key and object version the request
//!   names — which holds for both ways a code location is written, the create that supplies
//!   one and the update that moves it;
//! * a restore configuration that restarts an application FROM A NAMED SNAPSHOT names exactly
//!   one snapshot to restart from ([`application_restore_refusal`]), which holds for every way
//!   a run configuration is written, the start that supplies one and the update that moves it;
//! * a run configuration is the parameters of a RUN, so an UPDATE carrying one is applied only
//!   to an application that is running ([`run_configuration_requires_running_message`]).

use crate::ops::types::{
    ApplicationConfiguration, ApplicationConfigurationDescription, ApplicationConfigurationUpdate,
    ApplicationRestoreConfiguration, MonitoringConfigurationUpdate,
    S3ApplicationCodeLocationDescription,
};

/// How this service words a sub-configuration update that asks for the service's own values
/// and carries the caller's as well.
///
/// All fixed text: the sentence states what the request tried to do and the one way to do it,
/// and names neither the member that carried the custom value nor its value. `subject` is the
/// sub-configuration it is about, named as the API names it (`monitoring`), so one sentence
/// answers for every sub-configuration this rule governs.
fn custom_values_under_default_message(subject: &str) -> String {
    format!(
        "You are trying to provide custom values for the {subject} configuration. Please \
         update using ConfigurationTypeUpdate as CUSTOM if you intend to use custom values \
         for {subject} configuration."
    )
}

/// The sub-configuration [`monitoring_update_refusal`] is about, as the API names it
/// (`MonitoringConfigurationUpdate`).
const MONITORING_SUBJECT: &str = "monitoring";

/// The refusal a `MonitoringConfigurationUpdate` earns because it asks for the DEFAULT
/// monitoring configuration and carries custom values too, or `None` when it does not.
///
/// "You must set this property to `CUSTOM` in order to set the `LogLevel` or `MetricsLevel`
/// parameters" (`MonitoringConfigurationUpdate$ConfigurationTypeUpdate`): a request that asks
/// for `DEFAULT` and names either of those two members asks for both the service's values and
/// its own, so it is refused rather than served with one of them silently dropped. Which
/// member carried the custom value decides nothing: the refusal is of the combination.
pub fn monitoring_update_refusal(update: &MonitoringConfigurationUpdate) -> Option<String> {
    let default_asked_for =
        update.configuration_type_update.as_deref() == Some(super::CONFIGURATION_DEFAULT);
    let custom_values =
        update.metrics_level_update.is_some() || update.log_level_update.is_some();
    (default_asked_for && custom_values).then(|| custom_values_under_default_message(MONITORING_SUBJECT))
}

/// The runtime generation from which a Managed Service for Apache Flink application's
/// snapshots are taken from its checkpoints, so that one cannot run without the other.
///
/// Stated in the refusal itself ([`snapshots_require_checkpoints_message`]) rather than only
/// here, so the sentence and the rule cannot drift.
const MIN_SNAPSHOT_CHECKPOINT_GENERATION: (u32, u32) = (1, 15);

/// How this service words a configuration that would take snapshots of an application whose
/// checkpointing is off: fixed text naming the generation the requirement starts at, and no
/// value from the request.
pub fn snapshots_require_checkpoints_message() -> String {
    let (major, minor) = MIN_SNAPSHOT_CHECKPOINT_GENERATION;
    format!(
        "Checkpoints must be enabled if snapshots are enabled (starting from Flink \
         {major}.{minor})"
    )
}

/// The refusal a configuration an UPDATE would leave an application on earns because it has
/// snapshots enabled while checkpointing is disabled, or `None` when the two agree.
///
/// A snapshot of a Managed Service for Apache Flink application is taken from a checkpoint of
/// its running job, so an update cannot leave an application taking snapshots with
/// checkpointing turned off. The rule governs the configuration the application would RUN
/// under — the merged description, after the update's values have been applied and the
/// service's own defaults filled in ([`super::Application::apply_configuration_update`]) — so
/// it holds whichever half of the pair the update writes, in one request or across several.
///
/// It is a rule of the Apache Flink runtime family from
/// [`MIN_SNAPSHOT_CHECKPOINT_GENERATION`] on: an earlier generation, a SQL application and a
/// Studio notebook ([`super::is_flink_runtime`]) take their snapshots under other rules, so
/// none of them is judged here.
pub fn snapshots_without_checkpoints_refusal(
    runtime: &str,
    configuration: &ApplicationConfigurationDescription,
) -> Option<String> {
    let judged = super::is_flink_runtime(runtime)
        && super::runtime_generation(runtime)
            .is_some_and(|generation| generation >= MIN_SNAPSHOT_CHECKPOINT_GENERATION);
    if !judged {
        return None;
    }
    let snapshots_enabled = configuration
        .application_snapshot_configuration_description
        .as_ref()
        .is_some_and(|snapshots| snapshots.snapshots_enabled);
    let checkpointing_enabled = configuration
        .flink_application_configuration_description
        .as_ref()
        .and_then(|flink| flink.checkpoint_configuration_description.as_ref())
        .and_then(|checkpoints| checkpoints.checkpointing_enabled)
        // A description that states nothing about checkpointing is one of an application the
        // service checkpoints under its own rule, which is what a `DEFAULT` checkpoint
        // configuration reports.
        .unwrap_or(true);
    (snapshots_enabled && !checkpointing_enabled).then(snapshots_require_checkpoints_message)
}

/// Where an application's code is read from in Amazon S3: the bucket, the key and, when the
/// request named one, the version of that object.
///
/// Resolved from a request and the STORED description together ([`updated_code_location`]), so
/// what is judged is the location the application would read its code from once the request
/// lands rather than the members one request happened to carry.
#[derive(Debug, Clone)]
pub struct CodeLocation {
    /// The `BucketARN` of the bucket the object is in.
    pub bucket_arn: String,
    /// The `FileKey` of the object.
    pub file_key: String,
    /// The `ObjectVersion` the request named, or `None` for the object's current version.
    pub object_version: Option<String>,
}

/// The Amazon S3 code location an UPDATE would leave an application reading its code from, or
/// `None` when the update writes no such location.
///
/// Each member of `S3ContentLocationUpdate` replaces the one value it names and leaves the
/// rest of the stored location as it stands — the same merge the update itself applies
/// ([`super::Application::apply_configuration_update`]) — so an update naming only an object
/// version is judged against the bucket and key the application already reads from. The object
/// VERSION is the exception, and for the same reason: it is the pin on the object, so an update
/// of the code location carries the pin it names and one that names none leaves the
/// application reading the object's current version. An update that names no S3 location at
/// all leaves the application on code it is already reading, so there is nothing to resolve.
///
/// A merged location that names no bucket or no key is not an address of an object at all — an
/// update that writes an S3 location onto an application whose code is inline text, naming only
/// one of the two, is such a case — so none is answered: there is no address to ask the object
/// store about, and a refusal stating empty values would name nothing the request carried.
pub fn updated_code_location(
    update: &ApplicationConfigurationUpdate,
    stored: Option<&S3ApplicationCodeLocationDescription>,
) -> Option<CodeLocation> {
    let s3 = update
        .application_code_configuration_update
        .as_ref()
        .and_then(|code| code.code_content_update.as_ref())
        .and_then(|content| content.s3_content_location_update.as_ref())?;
    let bucket_arn = s3
        .bucket_arn_update
        .clone()
        .or_else(|| stored.map(|location| location.bucket_arn.clone()))
        .filter(|bucket_arn| !bucket_arn.trim().is_empty())?;
    let file_key = s3
        .file_key_update
        .clone()
        .or_else(|| stored.map(|location| location.file_key.clone()))
        .filter(|file_key| !file_key.trim().is_empty())?;
    Some(CodeLocation {
        bucket_arn,
        file_key,
        object_version: s3.object_version_update.clone(),
    })
}

/// The Amazon S3 code location a configuration supplied to a CREATE names, or `None` when it
/// names none — the create-shape sibling of [`updated_code_location`], so a caller of the
/// resolution rule reaches the right members whichever shape it has in hand.
///
/// A create merges nothing: the location it names is the whole location the application will
/// read its code from.
pub fn configured_code_location(cfg: &ApplicationConfiguration) -> Option<CodeLocation> {
    let s3 = cfg
        .application_code_configuration
        .as_ref()
        .and_then(|code| code.code_content.as_ref())
        .and_then(|content| content.s3_content_location.as_ref())?;
    Some(CodeLocation {
        bucket_arn: s3.bucket_arn.clone(),
        file_key: s3.file_key.clone(),
        object_version: s3.object_version.clone(),
    })
}

/// How this service words a code location Amazon S3 holds no object at: the key, the bucket
/// and the object version the request named.
///
/// The fixed text is one sentence about the role and the location, then the three values the
/// read was made with, each taken from the request and the stored description rather than from
/// any one recording. A location that names no object VERSION is stated without that clause:
/// the read asked for the object's current version, so there is no version id to report.
pub fn missing_code_object_message(location: &CodeLocation, bucket: &str) -> String {
    let version = location
        .object_version
        .as_deref()
        .map(|version| format!(" with version id: {version}"))
        .unwrap_or_default();
    format!(
        "Please check the role provided or validity of S3 location you provided. We are \
         unable to get the specified fileKey: {} in the specified bucket: {bucket}{version}",
        location.file_key
    )
}

/// The refusal a code location earns because the object store ANSWERED that this service
/// cannot get that object, or `None` when it served it or nothing answered at all.
///
/// An application RUNS the object its code location names, so a create or an update that
/// points one at an object this service cannot fetch would leave the application unable to
/// start — which is why the location is resolved before anything is stored. What the store
/// answered is read by the one shared classification
/// ([`super::object_store_answer`]) and every answer BUT a served object and no answer at all
/// refuses the request: the address holds nothing, the read is not permitted (the role), or
/// the store answered something else about that address — each of them a way of being "unable
/// to get" the object, which is what the refusal says. An emulator with no Amazon S3 to ask
/// establishes nothing, so it refuses nothing.
///
/// Call it with NO state guard held — it awaits.
pub async fn missing_code_object_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    location: &CodeLocation,
) -> Option<String> {
    let bucket = ::service_common::arn::resource(&location.bucket_arn)
        .filter(|bucket| !bucket.is_empty())
        .unwrap_or_default()
        .to_string();
    let answered = super::object_store_answer(
        ctx,
        region,
        &bucket,
        &location.file_key,
        location.object_version.as_deref(),
    )
    .await;
    match answered {
        ::service_common::s3_object_read::ObjectRead::Served(_)
        | ::service_common::s3_object_read::ObjectRead::Unanswered => None,
        _ => Some(missing_code_object_message(location, &bucket)),
    }
}

/// The `ApplicationRestoreType` that restarts an application from a snapshot the request
/// NAMES, as the enum spells it
/// (`smithy_query(query="shape",shape="ApplicationRestoreType")`, beside
/// `RESTORE_FROM_LATEST_SNAPSHOT` and `SKIP_RESTORE_FROM_SNAPSHOT`, neither of which names a
/// snapshot at all).
pub const RESTORE_FROM_CUSTOM_SNAPSHOT: &str = "RESTORE_FROM_CUSTOM_SNAPSHOT";

/// How this service words a restore configuration that restarts from a NAMED snapshot without
/// naming exactly one.
///
/// All fixed text: the sentence states the two members that name a snapshot, the snapshot mode
/// each of them identifies a snapshot under, and the restore type the requirement is attached
/// to — nothing the request carried. The two modes and the restore type are named through the
/// constants the rest of the crate uses for them, so the sentence cannot drift from the values
/// the wire accepts.
pub fn custom_snapshot_identifier_message() -> String {
    format!(
        "Exactly one of SnapshotName (for {} SnapshotMode) or SnapshotArn (for {} SnapshotMode) \
         must be provided for the application restore type : {RESTORE_FROM_CUSTOM_SNAPSHOT}",
        super::DEFAULT_SNAPSHOT_MODE,
        super::ENHANCED_SNAPSHOTS_MODE,
    )
}

/// How this service words a run configuration applied to an application that is not RUNNING.
///
/// All fixed text, naming the member that carried it and the status an application has to be in
/// for there to be anything to apply it to — neither the application nor the status it is
/// actually in, both of which the caller already holds.
pub fn run_configuration_requires_running_message() -> String {
    "RunConfigurationUpdate can only be applied to applications that are in RUNNING state."
        .to_string()
}

/// The refusal an `ApplicationRestoreConfiguration` earns because it restarts the application
/// from a snapshot the request names and does not name exactly one, or `None` when the
/// configuration is one this service can restart from.
///
/// `SnapshotName` is "the identifier of an existing snapshot of application state to use to
/// restart an application" and `SnapshotArn` "the identifier of an existing enhanced snapshot
/// … if `RESTORE_FROM_CUSTOM_SNAPSHOT` is specified for the `ApplicationRestoreType` and
/// `SnapshotMode` is `ENHANCED_SNAPSHOTS`": the two are the SAME selector expressed under the
/// two snapshot modes, so a restore from a custom snapshot that carries neither names no state
/// to restart from and one that carries both names two. Every other restore type resolves the
/// snapshot itself, so neither identifier is required of it and neither decides anything.
pub fn application_restore_refusal(restore: &ApplicationRestoreConfiguration) -> Option<String> {
    if restore.application_restore_type != RESTORE_FROM_CUSTOM_SNAPSHOT {
        return None;
    }
    let identifiers =
        usize::from(restore.snapshot_name.is_some()) + usize::from(restore.snapshot_arn.is_some());
    (identifiers != 1).then(custom_snapshot_identifier_message)
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod restore_identifier_tests;
