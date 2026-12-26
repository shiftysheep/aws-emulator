// SPDX-License-Identifier: CC0-1.0

//! The write PROBE DataBrew performs against the encryption key a job names, before it
//! stores that job.
//!
//! A job whose `EncryptionMode` is `SSE-KMS` seals every object its runs write under the key
//! its `EncryptionKeyArn` names ("SSE-KMS - Server-side encryption with keys managed by KMS",
//! model: `Job$EncryptionMode`), and that write is performed BY THE JOB'S ROLE — "the IAM role
//! to be assumed when DataBrew runs the job" (model: `CreateRecipeJobRequest$RoleArn`). So the
//! write a run would make is a call the service can settle at WRITE TIME: it performs it as a
//! session of that role, and a job whose first write could only fail is refused rather than
//! stored. Both halves of that one probe live here, because every operation that STORES a
//! job's encryption configuration — the two creates and the two updates — asks the same
//! question and must word the same refusal.
//!
//! Two facts decide it, each read from the service that OWNS it rather than from a local copy:
//!
//! * whether KMS resolves the key at all ([`service_common::kms_key::key_is_absent`]) — a key
//!   ARN that resolves to nothing cannot seal anything, which is a request the caller can
//!   correct, so it is the `ValidationException` of this service's 400;
//! * whether the permissions in force on the job's role allow the KMS action an SSE-KMS write
//!   performs on that key ([`service_common::iam_role::role_action_decision_through`]) — a
//!   role that may not draw a data key under the key cannot write the object either, which is
//!   an authorization answer and therefore the `AccessDeniedException` of this service's 403.
//!
//! Both are read as the rest of this crate reads an out-of-band resource: only what the owning
//! service ANSWERED grounds a refusal. KMS stating "no such key" is such an answer; an emulator
//! with no KMS mounted, a key of another account and an answer that could not be read are not,
//! and they establish nothing. For the authorization half, an IAM policy set that merely says
//! NOTHING about the action is read as a refusal only where IAM also answers that the role
//! carries identity-based policies at all
//! ([`service_common::iam_role::role_states_permissions`]): a job role is routinely provisioned
//! out of band with no permissions policy attached, and such a set is evidence about this
//! emulator's store rather than about what the role may do.

use ::service_common::iam_authorization::Decision;

use crate::ops::types::{DataCatalogOutput, DatabaseOutput, Output, S3Location};

use super::job_execution::SSE_KMS_ENCRYPTION_MODE;

/// The Amazon S3 call every object a job's run writes is written with, which is therefore the
/// call the probe performs — and the call a refusal of the probe names.
const PROBE_CALL: &str = "s3:PutObject";

/// The KMS action that one SSE-KMS `s3:PutObject` performs on the key it names: the data key
/// the object is sealed under is DRAWN under that key ("GenerateDataKey returns a unique
/// symmetric data key for use outside of KMS", the key service's own documentation of the
/// operation), so the permission the writing identity needs on the key is this one.
const DATA_KEY_ACTION: &str = "kms:GenerateDataKey";

/// The name of the session DataBrew opens on the job's role to perform the probe. It is the
/// service's own, fixed for every probe, and it is what the refusal names as the identity that
/// was refused — a role is never acted as directly
/// ([`service_common::iam_role::assumed_role_session_arn`]).
const PROBE_SESSION_NAME: &str = "DataBrewAccessTestSession";

/// Why the probe of a job's encryption key failed, as the error class this service answers it
/// with — each carrying the whole sentence the refusal states.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyProbeRefusal {
    /// The key the job names resolves to no key at all, so the write could never be sealed:
    /// the request named a value the caller can correct, which is the `ValidationException`
    /// (HTTP 400) every job write models.
    Unresolved(String),
    /// The key resolves, and the permissions in force on the job's role do not let it draw a
    /// data key under that key: an authorization answer, which is the `AccessDeniedException`
    /// (HTTP 403) every job write models.
    Unauthorized(String),
}

/// The Amazon S3 location a job's run writes to, as the probe names it — the FIRST S3
/// destination among the output lists a job write carries, in the order the model declares
/// them (`Outputs`, then each `DataCatalogOutputs` entry's `S3Options`, then each
/// `DatabaseOutputs` entry's temporary directory).
///
/// The probe is one `s3:PutObject` into the location the job writes to, so the location is
/// read off the job's own outputs rather than named by each handler; a job write that selects
/// no S3 destination at all has no such write to probe, and answers `None`.
#[must_use]
pub fn probed_location<'a>(
    outputs: Option<&'a [Output]>,
    data_catalog_outputs: Option<&'a [DataCatalogOutput]>,
    database_outputs: Option<&'a [DatabaseOutput]>,
) -> Option<&'a S3Location> {
    let from_outputs = outputs
        .unwrap_or_default()
        .iter()
        .map(|output| &output.location);
    let from_catalog = data_catalog_outputs
        .unwrap_or_default()
        .iter()
        .filter_map(|output| output.s3_options.as_ref())
        .map(|options| &options.location);
    let from_database = database_outputs
        .unwrap_or_default()
        .iter()
        .filter_map(|output| output.database_options.temp_directory.as_ref());
    from_outputs.chain(from_catalog).chain(from_database).next()
}

/// Whether the write a job's SSE-KMS runs would make is one its role could not perform — and
/// the sentence stating why, as the error class answering it.
///
/// `None` — store the job — for everything that is not such an answer: a job that asks for no
/// KMS encryption, one that names no key of its own (which Amazon S3 seals under the account's
/// managed key for the service rather than under a key the caller chose), a job write with no
/// S3 destination to probe, and every reading of KMS or IAM that establishes nothing (see the
/// module docs).
///
/// The existence of the key is settled first, because a key that is not there is what the
/// probe fails on before any permission on it can be decided. Both halves are awaited with NO
/// store guard held, exactly as the role's own trust policy is read
/// ([`crate::state::role_is_unassumable`]).
pub async fn encryption_probe_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    encryption_mode: Option<&str>,
    encryption_key_arn: Option<&str>,
    location: Option<&S3Location>,
) -> Option<KeyProbeRefusal> {
    if encryption_mode != Some(SSE_KMS_ENCRYPTION_MODE) {
        return None;
    }
    let key_arn = encryption_key_arn.filter(|key_arn| !key_arn.is_empty())?;
    let location = location?;
    if ::service_common::kms_key::key_is_absent(ctx, region, key_arn).await {
        return Some(KeyProbeRefusal::Unresolved(unresolved_key_message(
            role_arn, key_arn, location,
        )));
    }
    let reason = withheld_data_key_reason(ctx, region, role_arn, key_arn).await?;
    Some(KeyProbeRefusal::Unauthorized(access_denied_message(
        role_arn, key_arn, location, &reason,
    )))
}

/// Why IAM's answer about the job role's permissions says the probe's KMS action on `key_arn`
/// is not allowed — IAM's own sentence about the session the probe is performed as — and
/// `None` wherever nothing withholds it.
///
/// The decision is IAM's ([`service_common::iam_role::role_action_decision_through`]), and
/// which of IAM's rules withheld the grant is what the sentence's reason clause states: a
/// statement that says no is an explicit deny, and a policy set that says nothing is IAM's
/// default deny — read as a refusal only for a role IAM answers carries identity-based
/// policies at all, for the reason the module docs give.
async fn withheld_data_key_reason(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    key_arn: &str,
) -> Option<String> {
    let decision = ::service_common::iam_role::role_action_decision_through(
        ctx.callback(),
        region,
        role_arn,
        DATA_KEY_ACTION,
        key_arn,
        &[],
    )
    .await?;
    let clause = match decision {
        Decision::Allowed => return None,
        Decision::Denied => {
            ::service_common::iam_authorization::IDENTITY_POLICY_EXPLICIT_DENY.to_string()
        }
        Decision::NotStated => {
            if !::service_common::iam_role::role_states_permissions(ctx, region, role_arn).await {
                return None;
            }
            ::service_common::iam_authorization::no_identity_policy_allows(DATA_KEY_ACTION)
        }
    };
    Some(
        ::service_common::iam_authorization::not_authorized_by_identity_policy(
            &::service_common::iam_role::assumed_role_session_arn(role_arn, PROBE_SESSION_NAME),
            DATA_KEY_ACTION,
            key_arn,
            &clause,
        ),
    )
}

/// One S3 location as a refusal names it: `s3://<bucket>/<key>`, with the key exactly as the
/// request carried it (a prefix a job writes under keeps its trailing separator) and empty for
/// a location naming only a bucket.
fn located_at(location: &S3Location) -> String {
    format!(
        "s3://{}/{}",
        location.bucket,
        location.key.as_deref().unwrap_or_default()
    )
}

/// The sentence DataBrew refuses a job write with when the key it names resolves to no key:
/// the role the write would have been performed by, the call it failed on, the key and the
/// location the request named, and the failure the key lookup itself reported.
///
/// Every variable part comes from the request: the role ARN, the key ARN and the output
/// location the job write carried.
#[must_use]
pub fn unresolved_key_message(role_arn: &str, key_arn: &str, location: &S3Location) -> String {
    format!(
        "{role_arn} received an error when calling {PROBE_CALL} with key {key_arn} for location \
         {}. Error: Key '{key_arn}' does not exist",
        located_at(location)
    )
}

/// The sentence DataBrew refuses a job write with when the probe is not authorized: the call
/// it failed on, the key, the role and the location the request named, and `reason` — IAM's own
/// sentence about the session the probe was performed as.
#[must_use]
pub fn access_denied_message(
    role_arn: &str,
    key_arn: &str,
    location: &S3Location,
    reason: &str,
) -> String {
    format!(
        "Access denied to {PROBE_CALL} with key {key_arn} for {role_arn} for location {}. Error: \
         {reason}",
        located_at(location)
    )
}

#[cfg(test)]
mod tests {
    use super::{
        access_denied_message, located_at, probed_location, unresolved_key_message, DATA_KEY_ACTION,
        PROBE_SESSION_NAME,
    };
    use crate::ops::types::{
        DataCatalogOutput, DatabaseOutput, DatabaseTableOutputOptions, Output, S3Location,
        S3TableOutputOptions,
    };

    /// An S3 location of `bucket` under the object key `key`.
    fn location(bucket: &str, key: Option<&str>) -> S3Location {
        S3Location {
            bucket: bucket.to_string(),
            key: key.map(ToString::to_string),
            bucket_owner: None,
        }
    }

    /// The location a refusal names is the bucket and the key the request carried, with a
    /// prefix's trailing separator kept and an absent key naming the bucket alone.
    #[test]
    fn a_refusal_names_the_location_the_request_carried() {
        let cases = [
            (location("brew", Some("profile/")), "s3://brew/profile/"),
            (
                location("brew", Some("out/deep/nested/")),
                "s3://brew/out/deep/nested/",
            ),
            (location("brew", Some("one.csv")), "s3://brew/one.csv"),
            (location("brew", None), "s3://brew/"),
        ];
        for (asked, expected) in cases {
            let named = located_at(&asked);
            assert_eq!(
                named, expected,
                "case {asked:?}: expected the location named as {expected}, got {named}"
            );
        }
    }

    /// Both sentences carry the role, the key and the location the request named, and the
    /// fixed text of their own refusal class.
    #[test]
    fn each_sentence_carries_the_values_the_request_named() {
        let role = "arn:aws:iam::000000000000:role/brew";
        let key = "arn:aws:kms:us-east-1:000000000000:key/00000000-0000-4000-8000-000000000000";
        let unresolved = unresolved_key_message(role, key, &location("brew", Some("profile/")));
        assert_eq!(
            unresolved,
            format!(
                "{role} received an error when calling s3:PutObject with key {key} for location \
                 s3://brew/profile/. Error: Key '{key}' does not exist"
            ),
            "the unresolved-key sentence must word the failed probe, got {unresolved}"
        );
        let denied = access_denied_message(role, key, &location("brew", Some("out/")), "the cause");
        assert_eq!(
            denied,
            format!(
                "Access denied to s3:PutObject with key {key} for {role} for location \
                 s3://brew/out/. Error: the cause"
            ),
            "the access-denied sentence must word the failed probe, got {denied}"
        );
    }

    /// The identity a refusal of the probe names is a SESSION of the job's role under the
    /// service's own session name, not the role itself.
    #[test]
    fn the_probe_is_performed_as_a_session_of_the_job_role() {
        let session = ::service_common::iam_role::assumed_role_session_arn(
            "arn:aws:iam::000000000000:role/brew",
            PROBE_SESSION_NAME,
        );
        assert_eq!(
            session, "arn:aws:sts::000000000000:assumed-role/brew/DataBrewAccessTestSession",
            "the probe's session must be a session of the job's role, got {session}"
        );
        assert_eq!(
            DATA_KEY_ACTION, "kms:GenerateDataKey",
            "the probed KMS action must be the one an SSE-KMS write performs on the key"
        );
    }

    /// One row of the probed-location table: the case's name, the three output lists a job
    /// write carries, and the location the probe must be performed at.
    type LocationCase<'a> = (
        &'a str,
        Option<&'a [Output]>,
        Option<&'a [DataCatalogOutput]>,
        Option<&'a [DatabaseOutput]>,
        Option<&'a str>,
    );

    /// The probed location is the first S3 destination among the output lists a job write
    /// carries, and a write selecting no S3 destination has none.
    #[test]
    fn the_probed_location_is_the_first_s3_destination_the_job_writes_to() {
        let s3_output = Output {
            location: location("brew", Some("out/")),
            ..Output::default()
        };
        let catalog_output = DataCatalogOutput {
            s3_options: Some(S3TableOutputOptions {
                location: location("catalog", Some("tables/")),
            }),
            ..DataCatalogOutput::default()
        };
        let catalog_without_s3 = DataCatalogOutput::default();
        let database_output = DatabaseOutput {
            database_options: DatabaseTableOutputOptions {
                temp_directory: Some(location("temp", Some("staging/"))),
                table_name: "rows".to_string(),
            },
            ..DatabaseOutput::default()
        };
        let cases: [LocationCase<'_>; 6] = [
            (
                "one S3 output",
                Some(std::slice::from_ref(&s3_output)),
                None,
                None,
                Some("s3://brew/out/"),
            ),
            (
                "an S3 output beside a catalog output",
                Some(std::slice::from_ref(&s3_output)),
                Some(std::slice::from_ref(&catalog_output)),
                None,
                Some("s3://brew/out/"),
            ),
            (
                "a catalog output alone",
                None,
                Some(std::slice::from_ref(&catalog_output)),
                None,
                Some("s3://catalog/tables/"),
            ),
            (
                "a database output alone",
                None,
                None,
                Some(std::slice::from_ref(&database_output)),
                Some("s3://temp/staging/"),
            ),
            (
                "a catalog output naming no S3 destination",
                None,
                Some(std::slice::from_ref(&catalog_without_s3)),
                None,
                None,
            ),
            ("no output at all", None, None, None, None),
        ];
        for (case, outputs, catalog, database, expected) in cases {
            let probed = probed_location(outputs, catalog, database).map(located_at);
            assert_eq!(
                probed.as_deref(),
                expected,
                "case {case:?}: expected the probe at {expected:?}, got {probed:?}"
            );
        }
    }
}
