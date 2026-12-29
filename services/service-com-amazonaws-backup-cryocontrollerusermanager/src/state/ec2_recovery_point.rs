// SPDX-License-Identifier: CC0-1.0

//! The ARTEFACT a backup of an Amazon EC2 resource produces, and the identity its recovery
//! point therefore has.
//!
//! # The rule this module implements
//!
//! A recovery point is not a record kept beside the backup: for a protected resource whose
//! backup AWS Backup takes by having the OWNING service create a resource of its own, the
//! recovery point IS that resource, and `RecoveryPointArn` is that resource's own ARN in the
//! owning service's namespace — which is also what every dependent call takes it as (a copy's
//! source, a delete, a restore's source, and the owning service's own reads of the artefact).
//!
//! Amazon EC2 owns two of this service's protected-resource types, and for each the artefact
//! is the one `super::backup_action_for` names the creating action of:
//!
//! * an Amazon EBS volume (`EBS`) is backed up by `ec2:CreateSnapshot`, so its recovery point
//!   is that EBS SNAPSHOT and its ARN is the snapshot's,
//!   `arn:<partition>:ec2:<region>::snapshot/<snapshot id>`;
//! * an Amazon EC2 instance (`EC2`) is backed up by `ec2:CreateImage`, so its recovery point
//!   is that AMI and its ARN is the image's, `arn:<partition>:ec2:<region>::image/<image id>`.
//!
//! Both ARNs carry the EMPTY account segment EC2 writes for a snapshot and an image — those
//! resources being addressable across the accounts they are shared with — which is the form
//! the Service Authorization Reference states for the `snapshot` and `image` resource types
//! ([`ec2_resource_arn`]).
//!
//! So the artefact is CREATED, in Amazon EC2 itself, when the backup is taken: through that
//! service's own API, over the emulator's in-process transport
//! ([`smithy_server_runtime::EmbeddedEmulator`]) — the same hop the capture reads the
//! protected resource over ([`super::captured_restore_metadata`]) and a restore re-creates it
//! through ([`super::perform_restore`]) — so the snapshot or image a recovery point names is
//! one EC2's own `DescribeSnapshots` or `DescribeImages` reports, never an identifier composed
//! here. A protected resource of any OTHER type has no EC2 artefact, and its recovery point
//! keeps this service's own identity ([`super::recovery_point_arn`]).
//!
//! The same holds of the recovery point a COPY of such a backup writes into its destination
//! vault: it is a recovery point of its own, so it is an INDEPENDENT artefact of Amazon EC2's —
//! the snapshot or the AMI that service COPIES from the source's — created in the destination
//! vault's Region and addressed by its own ARN there
//! ([`copied_ec2_recovery_point`]).
//!
//! A backup Amazon EC2 does not create the artefact for has produced nothing to name: the job
//! then writes no recovery point at all and settles in its terminal failure state carrying what
//! EC2 answered ([`super::BackupFailure`]), the way a backup of a resource no service holds
//! does.

use smithy_server_runtime::EmbeddedEmulator;

/// AWS Backup's `ResourceType` for an Amazon EBS volume, as this service's own catalogue
/// spells it ([`super::SUPPORTED_RESOURCE_TYPES`]; [`super::resource_type_of`] reads it off
/// the protected resource's ARN).
pub const RESOURCE_TYPE_EBS: &str = "EBS";

/// The same for an Amazon EC2 instance.
pub const RESOURCE_TYPE_EC2: &str = "EC2";

/// The resource portion an Amazon EBS volume's ARN carries, and the one an Amazon EC2
/// instance's does: what the id of the resource the backup is taken of follows.
///
/// `pub(crate)` because the RESTORE of such a recovery point reads the same resource portions
/// back ([`super::ec2_restore`]), so the two directions of one identity cannot drift apart.
pub(crate) const VOLUME_RESOURCE_PREFIX: &str = "volume/";
pub(crate) const INSTANCE_RESOURCE_PREFIX: &str = "instance/";

/// The resource portion of the artefact each of those backups produces.
pub(crate) const SNAPSHOT_RESOURCE_PREFIX: &str = "snapshot/";
pub(crate) const IMAGE_RESOURCE_PREFIX: &str = "image/";

/// What asking Amazon EC2 to create the artefact of a backup came to.
#[derive(Debug, Clone)]
pub enum Ec2RecoveryPoint {
    /// Amazon EC2 created it; this is the ARN it is addressed by, which is the recovery
    /// point's own ARN.
    Created(String),
    /// Amazon EC2 ANSWERED that it would not create it, and this is why — the job settles
    /// `FAILED` carrying it and writes no recovery point.
    Failed(super::BackupFailure),
    /// No artefact of Amazon EC2's came of this: the protected resource is of no type that
    /// service mints one for, or no Amazon EC2 answered at all — none mounted beside this
    /// service, or a hop that carried no answer about the resource.
    ///
    /// Nothing is decided on a silence, exactly as the resource question treats the silences it
    /// meets ([`super::protected_resource_answer`]): the job keeps the outcome it was already
    /// owed and its recovery point keeps this service's own identity
    /// ([`super::recovery_point_arn`]).
    NotMinted,
}

/// Create, in Amazon EC2, the artefact a backup of `resource_arn` IS, and answer how it is
/// addressed.
///
/// The artefact is also RECORDED as this service's to manage ([`MANAGING_SERVICE`]): it exists
/// for a recovery point of a backup vault, so it is AWS Backup that deletes it, and Amazon EC2
/// refuses a caller's own delete of one — the protection a vault's recovery points are kept
/// under would be nothing if the artefact behind one could be removed through the owning
/// service's API instead. The record lives in the register both services share
/// (`::service_common::service_managed_resources`), which is reached through the `engine` their
/// own stores live on.
///
/// `job_id` is the backup job asking, which the AMI of an instance backup is named after: an
/// image's "name must be unique for AMIs in the Region for this account"
/// (`CreateImageRequest$Name`), and the job is what makes one backup of one instance distinct
/// from the next.
///
/// Asked with NO store guard held: it makes one in-process call and opens no socket.
pub async fn ec2_recovery_point<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &EmbeddedEmulator,
    region: &str,
    resource_arn: &str,
    job_id: &str,
) -> Ec2RecoveryPoint {
    let created = match super::resource_type_of(resource_arn).as_deref() {
        Some(RESOURCE_TYPE_EBS) => snapshot_of_volume(callback, region, resource_arn).await,
        Some(RESOURCE_TYPE_EC2) => {
            image_of_instance(callback, region, resource_arn, job_id).await
        }
        // A protected resource Amazon EC2 does not own produces no EC2 artefact.
        _ => Ec2RecoveryPoint::NotMinted,
    };
    if let Ec2RecoveryPoint::Created(artefact_arn) = &created {
        if let Some(register) =
            ::service_common::service_managed_resources::ManagedResources::of(engine)
        {
            register.managing(artefact_arn, MANAGING_SERVICE);
        }
    }
    created
}

/// Delete the artefact a recovery point IS, for a point whose ARN names one of Amazon EC2's
/// ([`names_ec2_recovery_artefact`]) — the other half of the identity this module implements: a
/// recovery point that is gone is an artefact that is gone, since the two are one resource.
///
/// The record that makes the artefact this service's to manage is WITHDRAWN first, so the delete
/// below is served exactly as any caller's would have been: the refusal Amazon EC2 answers a
/// caller with is there to keep a managed artefact from being removed behind this service's
/// back, and this is this service removing it.
///
/// The Region is the one the artefact's own ARN names — that is where Amazon EC2 holds it — and a
/// point of any other form has no artefact to delete, so nothing is called for one. A delete
/// Amazon EC2 refuses, and a hop that reached no Amazon EC2, leave the artefact as it stands:
/// the recovery point is still gone from this service, which is what the call that asked for it
/// reports, and nothing here is reported to a caller.
///
/// Called with NO store guard held: it makes one in-process call and opens no socket.
pub async fn delete_ec2_recovery_point<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &EmbeddedEmulator,
    recovery_point_arn: &str,
) {
    if !names_ec2_recovery_artefact(recovery_point_arn) {
        return;
    }
    let Some(parsed) = ::service_common::arn::parse(recovery_point_arn) else {
        return;
    };
    let region = parsed.region.to_string();
    if let Some(register) =
        ::service_common::service_managed_resources::ManagedResources::of(engine)
    {
        register.released(recovery_point_arn);
    }
    let client = ec2_client(callback, &region);
    let refused = if let Some(snapshot_id) = parsed.resource.strip_prefix(SNAPSHOT_RESOURCE_PREFIX)
    {
        client
            .delete_snapshot()
            .snapshot_id(snapshot_id)
            .send()
            .await
            .err()
            .map(|error| ::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string())
    } else if let Some(image_id) = parsed.resource.strip_prefix(IMAGE_RESOURCE_PREFIX) {
        client
            .deregister_image()
            .image_id(image_id)
            // "Specifies whether to delete the snapshots associated with the AMI during
            // deregistration" (`DeregisterImageRequest$DeleteAssociatedSnapshots`): the snapshots
            // the image restores its devices from were made by this same backup, so a recovery
            // point that is gone leaves none of them behind either.
            .delete_associated_snapshots(true)
            .send()
            .await
            .err()
            .map(|error| ::aws_smithy_types::error::display::DisplayErrorContext(&error).to_string())
    } else {
        None
    };
    if let Some(refused) = refused {
        ::tracing::warn!(
            recovery_point = %recovery_point_arn,
            error = %refused,
            "the artefact a deleted recovery point was could not be deleted in the service that \
             owns it"
        );
    }
}

/// How a refusal names the service that manages an artefact of another service's: AWS Backup is
/// what a caller has to act through for a recovery point, so it is this service's name as such a
/// refusal words it (`::service_common::service_managed_resources`).
pub const MANAGING_SERVICE: &str = "AWS Backup";

/// Create, in Amazon EC2, the artefact a COPY of the recovery point `source_recovery_point_arn`
/// IS, and answer how it is addressed.
///
/// The other half of the identity this module implements: a copy of a recovery point is a
/// recovery point of its own in the destination vault, so for a point that IS an Amazon EC2
/// resource the copy is a SECOND resource of that kind — an EBS snapshot copied by
/// `ec2:CopySnapshot`, an AMI copied by `ec2:CopyImage` — with an identifier of its own, and the
/// copy's `DestinationRecoveryPointArn` is that resource's own ARN. Deleting the copy therefore
/// removes only the copy's artefact, the source's being a different resource.
///
/// `destination_region` is the Region of the vault the copy is written into, which is where the
/// artefact is created; the source's own Region is read off its ARN, since that is where Amazon
/// EC2 holds it. `tags` are the recovery point's, which the copy carries, applied through that
/// service's own tagging once the artefact exists. `copy_job_id` is the job asking, which the AMI
/// of a copy is named after for the reason an instance backup's AMI is ([`image_name`]).
///
/// A point that is no artefact of Amazon EC2's leaves the copy this service's own to name
/// ([`Ec2RecoveryPoint::NotMinted`]), exactly as a backup of such a resource does.
///
/// Asked with NO store guard held: it makes at most two in-process calls and opens no socket.
pub async fn copied_ec2_recovery_point<Eng: Send + Sync + 'static>(
    engine: &Eng,
    callback: &EmbeddedEmulator,
    source_recovery_point_arn: &str,
    destination_region: &str,
    tags: &::std::collections::BTreeMap<String, String>,
    copy_job_id: &str,
) -> Ec2RecoveryPoint {
    if !names_ec2_recovery_artefact(source_recovery_point_arn) {
        return Ec2RecoveryPoint::NotMinted;
    }
    let Some(source) = ::service_common::arn::parse(source_recovery_point_arn) else {
        return Ec2RecoveryPoint::NotMinted;
    };
    let client = ec2_client(callback, destination_region);
    let copied: Option<(&str, String)> = if let Some(snapshot_id) =
        source.resource.strip_prefix(SNAPSHOT_RESOURCE_PREFIX)
    {
        match client
            .copy_snapshot()
            .source_snapshot_id(snapshot_id)
            .source_region(source.region)
            .send()
            .await
        {
            Ok(answer) => answer
                .snapshot_id
                .map(|id| (SNAPSHOT_RESOURCE_PREFIX, id)),
            Err(error) => return refused_artefact(source_recovery_point_arn, &error),
        }
    } else if let Some(image_id) = source.resource.strip_prefix(IMAGE_RESOURCE_PREFIX) {
        match client
            .copy_image()
            .source_image_id(image_id)
            .source_region(source.region)
            .name(copy_image_name(image_id, copy_job_id))
            .send()
            .await
        {
            Ok(answer) => answer.image_id.map(|id| (IMAGE_RESOURCE_PREFIX, id)),
            Err(error) => return refused_artefact(source_recovery_point_arn, &error),
        }
    } else {
        return Ec2RecoveryPoint::NotMinted;
    };
    // An answer naming no artefact is this emulator failing to READ one rather than Amazon EC2
    // refusing the copy, so it is one of that service's silences.
    let Some((resource_prefix, created_id)) = copied.filter(|(_, id)| !id.is_empty()) else {
        return Ec2RecoveryPoint::NotMinted;
    };
    let created = ec2_resource_arn(destination_region, resource_prefix, &created_id);
    // The TAGS the recovery point carries: a copy carries them, and Amazon EC2 applies tags to a
    // resource through its own tagging call, so they are written once the artefact exists. A copy
    // of a point that carries none asks for nothing.
    if !tags.is_empty() {
        let mut tagging = client.create_tags().resources(&created_id);
        for (key, value) in tags {
            tagging = tagging.tags(
                ::aws_sdk_ec2::types::Tag::builder()
                    .key(key)
                    .value(value)
                    .build(),
            );
        }
        if let Err(error) = tagging.send().await {
            ::tracing::warn!(
                artefact = %created,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "the tags a copied recovery point carries could not be applied to the artefact it \
                 is"
            );
        }
    }
    // And the artefact is this service's to manage, exactly as the one a backup created is.
    if let Some(register) = ::service_common::service_managed_resources::ManagedResources::of(engine)
    {
        register.managing(&created, MANAGING_SERVICE);
    }
    Ec2RecoveryPoint::Created(created)
}

/// The `Name` the AMI of a copy job is created under — see [`image_name`] for why it carries the
/// job's own identifier.
fn copy_image_name(source_image_id: &str, copy_job_id: &str) -> String {
    format!("AwsBackupCopy_{source_image_id}_{copy_job_id}")
}

/// The Amazon EBS arm: the snapshot `ec2:CreateSnapshot` makes of the volume the ARN names.
async fn snapshot_of_volume(
    callback: &EmbeddedEmulator,
    region: &str,
    resource_arn: &str,
) -> Ec2RecoveryPoint {
    let Some(volume_id) = ec2_resource_id_of(resource_arn, VOLUME_RESOURCE_PREFIX) else {
        // An ARN of this type that names no volume is one nothing can be created for, and it is
        // not Amazon EC2 saying so: nothing is decided on it.
        return Ec2RecoveryPoint::NotMinted;
    };
    let created = ec2_client(callback, region)
        .create_snapshot()
        .volume_id(volume_id)
        .send()
        .await;
    match created {
        Ok(answer) => match answer.snapshot_id {
            Some(snapshot_id) => Ec2RecoveryPoint::Created(ec2_resource_arn(
                region,
                SNAPSHOT_RESOURCE_PREFIX,
                &snapshot_id,
            )),
            // An answer naming no snapshot is this emulator failing to READ one rather than
            // Amazon EC2 refusing the backup, so it is one of that service's silences.
            None => Ec2RecoveryPoint::NotMinted,
        },
        Err(error) => refused_artefact(resource_arn, &error),
    }
}

/// The Amazon EC2 arm: the AMI `ec2:CreateImage` makes of the instance the ARN names.
///
/// The image is asked for with no reboot of the instance — "`true` - The instance is not
/// rebooted before creating the image" (`CreateImageRequest$NoReboot`) — because a backup of a
/// running instance does not take the instance down to capture it.
async fn image_of_instance(
    callback: &EmbeddedEmulator,
    region: &str,
    resource_arn: &str,
    job_id: &str,
) -> Ec2RecoveryPoint {
    let Some(instance_id) = ec2_resource_id_of(resource_arn, INSTANCE_RESOURCE_PREFIX) else {
        // As above: an ARN of this type naming no instance decides nothing.
        return Ec2RecoveryPoint::NotMinted;
    };
    let created = ec2_client(callback, region)
        .create_image()
        .instance_id(instance_id)
        .name(image_name(instance_id, job_id))
        .no_reboot(true)
        .send()
        .await;
    match created {
        Ok(answer) => match answer.image_id {
            Some(image_id) => {
                Ec2RecoveryPoint::Created(ec2_resource_arn(region, IMAGE_RESOURCE_PREFIX, &image_id))
            }
            None => Ec2RecoveryPoint::NotMinted,
        },
        Err(error) => refused_artefact(resource_arn, &error),
    }
}

/// The `Name` the AMI of an instance backup is created under: the instance it images and the
/// job that imaged it.
///
/// An AMI's name "must be unique for AMIs in the Region for this account"
/// (`CreateImageRequest$Name`), so it carries the job's own identifier — one backup of one
/// instance, which is what makes the name unique — and the character set it is built from is
/// inside the one that member admits.
fn image_name(instance_id: &str, job_id: &str) -> String {
    format!("AwsBackup_{instance_id}_{job_id}")
}

/// Whether `arn` names an artefact of Amazon EC2 that a recovery point of this service IS: a
/// snapshot or an AMI, in the form those resource types are written in
/// ([`ec2_resource_arn`]).
///
/// Such an ARN carries NO account — "an account-less resource" is what an empty account field
/// names (`::service_common::arn::Arn::account`), and the `snapshot` and `image` resource types
/// are written that way — so the account field being empty is not the ARN naming another
/// account's resource, which is what this question is asked to tell apart
/// ([`super::authorized_recovery_point`]).
#[must_use]
pub fn names_ec2_recovery_artefact(arn: &str) -> bool {
    let Some(parsed) = ::service_common::arn::parse(arn) else {
        return false;
    };
    parsed.vendor == EC2_ARN_NAMESPACE
        && parsed.account.is_empty()
        && [SNAPSHOT_RESOURCE_PREFIX, IMAGE_RESOURCE_PREFIX]
            .iter()
            .any(|prefix| {
                parsed
                    .resource
                    .strip_prefix(prefix)
                    .is_some_and(|id| !id.is_empty())
            })
}

/// The ARN Amazon EC2 addresses `<prefix><id>` of `region` by.
///
/// A snapshot's resource type is `arn:${Partition}:ec2:${Region}::snapshot/${SnapshotId}` and
/// an image's `arn:${Partition}:ec2:${Region}::image/${ImageId}` (the Service Authorization
/// Reference's Amazon EC2 resource types): neither names an account, both being addressable
/// across the accounts they are shared with. It is built by the tree's one builder of an ARN
/// whose resource type carries no account (`::service_common::arn::account_less_arn`), so this
/// service and Amazon EC2 itself address one artefact by one ARN.
#[must_use]
pub fn ec2_resource_arn(region: &str, resource_prefix: &str, resource_id: &str) -> String {
    ::service_common::arn::account_less_arn(
        EC2_ARN_NAMESPACE,
        region,
        &format!("{resource_prefix}{resource_id}"),
    )
}

/// The service an EC2 artefact's ARN names.
pub(crate) const EC2_ARN_NAMESPACE: &str = "ec2";

/// The id of the Amazon EC2 resource `resource_arn` names, for an ARN whose resource portion
/// is `resource_prefix` followed by that id, or `None` for an ARN that names something else.
///
/// The resource portion is the sixth field of the ARN, read through the tree's one parse of one
/// (`::service_common::arn::parse`, whose `resource` is "the sixth field and everything after
/// it, colons included").
///
/// `pub(crate)` for the reason given on [`VOLUME_RESOURCE_PREFIX`].
pub(crate) fn ec2_resource_id_of<'arn>(
    resource_arn: &'arn str,
    resource_prefix: &str,
) -> Option<&'arn str> {
    ::service_common::arn::parse(resource_arn)?
        .resource
        .strip_prefix(resource_prefix)
        .filter(|id| !id.is_empty())
}

/// What a call Amazon EC2 did not answer with an artefact came to: the refusal that service
/// stated, or one of its silences.
///
/// A call that reached no Amazon EC2 at all — none mounted beside this service, or an answer
/// this emulator could not read as that service's ([`reached_no_ec2`]) — is no answer ABOUT the
/// protected resource, so nothing is decided on it.
///
/// A refusal naming the resource as one Amazon EC2 does not hold is the same condition as a
/// protected resource no service holds, so it carries that class's own sentence and category
/// ([`super::resource_not_found_status_message`]); every other refusal carries EC2's own
/// sentence, since only that service knows why it would not make the artefact.
fn refused_artefact<E, R>(
    resource_arn: &str,
    error: &::aws_smithy_runtime_api::client::result::SdkError<E, R>,
) -> Ec2RecoveryPoint
where
    E: ::aws_smithy_types::error::metadata::ProvideErrorMetadata,
{
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    if reached_no_ec2(error) {
        return Ec2RecoveryPoint::NotMinted;
    }
    let service_error = error.as_service_error();
    let code = service_error.and_then(ProvideErrorMetadata::code);
    if code.is_some_and(|code| code.ends_with(NOT_FOUND_CODE_SUFFIX)) {
        return Ec2RecoveryPoint::Failed(super::BackupFailure {
            status_message: super::resource_not_found_status_message(resource_arn),
            message_category: super::MESSAGE_CATEGORY_RESOURCE_NOT_FOUND.to_string(),
        });
    }
    let stated = service_error
        .and_then(ProvideErrorMetadata::message)
        .map_or_else(|| UNSTATED_REFUSAL.to_string(), ToString::to_string);
    Ec2RecoveryPoint::Failed(super::BackupFailure {
        status_message: stated,
        message_category: MESSAGE_CATEGORY_INVALID_PARAMETERS.to_string(),
    })
}

/// Whether this failed call reached no Amazon EC2 at all, so it says nothing about the
/// protected resource.
///
/// A refused call carries the ANSWERING service's own error code, read through the SDK's error
/// metadata: a call this emulator's router could route to no service of that name carries one
/// of the transport codes IT states ([`TRANSPORT_REFUSALS`]), and a failure that carries no
/// code at all never reached a service that could answer — a request that was not dispatched,
/// and a response this emulator could not read as Amazon EC2's. Both are silences.
fn reached_no_ec2<E, R>(error: &::aws_smithy_runtime_api::client::result::SdkError<E, R>) -> bool
where
    E: ::aws_smithy_types::error::metadata::ProvideErrorMetadata,
{
    use ::aws_smithy_types::error::metadata::ProvideErrorMetadata;

    match error.as_service_error().and_then(ProvideErrorMetadata::code) {
        None => true,
        Some(code) => TRANSPORT_REFUSALS
            .iter()
            .any(|refusal| code.ends_with(refusal)),
    }
}

/// The error codes this emulator's own routing states for a call it could route to no one
/// service: they come from the transport rather than from Amazon EC2, so a call answered with
/// one reached that service not at all.
const TRANSPORT_REFUSALS: [&str; 2] = ["UnknownService", "AmbiguousService"];

/// How Amazon EC2 ends the error code of every refusal that says it holds no such resource
/// (`InvalidVolume.NotFound`, `InvalidInstanceID.NotFound`): the family, rather than one
/// member of it, because which resource the backup names decides which code answers.
const NOT_FOUND_CODE_SUFFIX: &str = ".NotFound";

/// The `MessageCategory` a job that failed because the service that owns the protected
/// resource would not create the backup's artefact reports.
///
/// SOURCE: the example strings the model's own documentation for the member gives
/// (`smithy_query(query="doc", shape="DescribeBackupJobOutput", member="MessageCategory",
/// model_path="services/service-com-amazonaws-backup-cryocontrollerusermanager/smithy-model/com-amazonaws-backup-cryocontrollerusermanager.json")`),
/// of which this is the one naming a call the owning service would not take as asked.
pub const MESSAGE_CATEGORY_INVALID_PARAMETERS: &str = "INVALIDPARAMETERS";

/// What a refusal that carried no sentence of its own is reported as, so a failed job always
/// says something about why it failed.
const UNSTATED_REFUSAL: &str =
    "The service that owns the resource refused to create the backup's recovery point";

/// The Amazon EC2 client the artefact of a backup is created through, and that the capture of a
/// protected EC2 resource and the restore of one read that service through
/// ([`super::ec2_restore`]) — ONE construction of the hop for every direction of a question about
/// one resource.
///
/// Configured as every other in-process client in this tree is
/// (`::service_common::eventbridge_client`, [`super::dynamodb_client`]): the callback routes
/// IN PROCESS to this emulator's own inbound listener, so the endpoint URL is addressing for
/// that transport rather than a host anything connects to; `region` is the Region the backup
/// is taken in, which is where the artefact is created; and the credentials are the
/// callback's, which sign this hop and never appear in a response. There is nothing to retry,
/// time out or watch for a stalled stream over an in-process transport, and each of those
/// would need a sleep implementation this client is not given.
pub(crate) fn ec2_client(callback: &EmbeddedEmulator, region: &str) -> ::aws_sdk_ec2::Client {
    let config = ::aws_sdk_ec2::Config::builder()
        .behavior_version(::aws_sdk_ec2::config::BehaviorVersion::latest())
        .region(::aws_sdk_ec2::config::Region::new(region.to_string()))
        .endpoint_url(format!("https://ec2.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_ec2::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_ec2::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_ec2::config::IdentityCache::no_cache())
        .stalled_stream_protection(::aws_sdk_ec2::config::StalledStreamProtectionConfig::disabled())
        .build();
    ::aws_sdk_ec2::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    /// The ARN of an EC2 artefact names the Region in the Region field and NOTHING in the
    /// account field, for each resource type a backup of an EC2 resource produces and in every
    /// Region — the form the module docs state.
    #[test]
    fn an_ec2_artefact_arn_carries_the_region_and_no_account() {
        for (case, region, prefix, id, expected) in [
            (
                "a snapshot of an EBS volume backup",
                "us-west-2",
                super::SNAPSHOT_RESOURCE_PREFIX,
                "snap-0123456789abcdef0",
                "arn:aws:ec2:us-west-2::snapshot/snap-0123456789abcdef0",
            ),
            (
                "an AMI of an EC2 instance backup",
                "eu-central-1",
                super::IMAGE_RESOURCE_PREFIX,
                "ami-0abc",
                "arn:aws:ec2:eu-central-1::image/ami-0abc",
            ),
        ] {
            let built = super::ec2_resource_arn(region, prefix, id);
            assert_eq!(
                built, expected,
                "case {case:?}: expected {expected}, got {built:?}"
            );
        }
    }

    /// The id of the EC2 resource a protected resource's ARN names is the resource portion
    /// after the type it is addressed under, and nothing else is read as one.
    #[test]
    fn only_an_arn_of_the_named_resource_type_yields_an_id() {
        for (case, arn, prefix, expected) in [
            (
                "a volume ARN read as a volume",
                "arn:aws:ec2:us-west-2:000000000000:volume/vol-0123456789abcdef0",
                super::VOLUME_RESOURCE_PREFIX,
                Some("vol-0123456789abcdef0"),
            ),
            (
                "an instance ARN read as an instance",
                "arn:aws:ec2:us-west-2:000000000000:instance/i-0abc",
                super::INSTANCE_RESOURCE_PREFIX,
                Some("i-0abc"),
            ),
            (
                "a volume ARN read as an instance",
                "arn:aws:ec2:us-west-2:000000000000:volume/vol-0abc",
                super::INSTANCE_RESOURCE_PREFIX,
                None,
            ),
            (
                "an ARN whose resource portion names no id",
                "arn:aws:ec2:us-west-2:000000000000:volume/",
                super::VOLUME_RESOURCE_PREFIX,
                None,
            ),
            (
                "a value that is no ARN at all",
                "vol-0123456789abcdef0",
                super::VOLUME_RESOURCE_PREFIX,
                None,
            ),
        ] {
            let read = super::ec2_resource_id_of(arn, prefix);
            assert_eq!(
                read, expected,
                "case {case:?}: expected {expected:?}, got {read:?}"
            );
        }
    }
}
