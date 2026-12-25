// SPDX-License-Identifier: CC0-1.0

//! The AWS KMS grant an instance's ENCRYPTED storage configuration holds on the customer
//! managed key its data is written under, and the refusal a key that cannot carry one earns.
//!
//! # The rule this module implements
//!
//! A storage configuration whose `EncryptionConfig` names a KMS key says that this
//! instance's data of that resource type is written and read under a key the CALLER owns,
//! and Amazon Connect cannot use such a key on the strength of its own say-so: the
//! authorization has to be one AWS KMS itself holds. So associating such a configuration
//! TAKES a grant on that key before the configuration exists — for the principal the
//! instance presents, which is its own service-linked role (`super::instance_service_role`,
//! the value `DescribeInstance` reports as `ServiceRole`), limited to the data-key
//! operations writing and reading that data needs ([`GRANT_OPERATIONS`]) — and a key KMS
//! will not let it take that grant on is a key the data cannot be written under, so the
//! association is REFUSED and nothing is stored. `kms:ListGrants` on the key is then the
//! record of what authorization this service holds on it, which is what a key owner audits
//! and what a client finds the grant by, since grants are looked up by grantee principal.
//! Removing or re-keying the configuration RETIRES the grant again, because an
//! authorization outlives nothing it was taken for.
//!
//! The call is made ON THE CALLER'S BEHALF, so it arrives at KMS in a forward access session
//! ([`::service_common::forward_access_sessions`]): KMS decides it for the principal whose
//! own request this service is serving, with `kms:ViaService` answering this service's
//! regional endpoint — the two things a key policy written for an Amazon Connect instance's
//! storage is scoped by. So a caller holding no `kms:CreateGrant` on the key, and a key whose
//! own policy withholds grant creation through this service, are both refused, and neither
//! leaves a configuration behind.
//!
//! RETIRING one is not made for the caller: the grant nominates the instance's own role as
//! its retiring principal, so the service withdraws the authorization it took, with its own
//! credentials and no session.
//!
//! # How KMS is reached
//!
//! The way every emulated service reaches another: the AWS SDK driven over the framework's
//! in-process callback ([`smithy_server_runtime::OperationContext::callback`]), through the
//! tree's one construction of that client (`service_common::kms_key`). No socket is opened,
//! no name is resolved and nothing outside this process is reachable. Every call is made
//! with NO store of this service held.
//!
//! # What an answer from KMS establishes
//!
//! Only KMS ANSWERING, with a client status, about the key itself refuses an association
//! ([`GrantRefusal`]). Anything else establishes nothing: an emulator assembled with no KMS
//! beside this one (the front door's own refusal,
//! `service_common::in_process_refusal`), a fault, an answer that could not be read. Such an
//! answer refuses nothing and holds no grant, and it is logged, because a deployment with no
//! KMS to ask is one where this half of the contract does not run.

use crate::ops::types::InstanceStorageConfig;

use ::aws_sdk_kms::error::ProvideErrorMetadata;

/// The value of the `kms:ViaService` condition key for a KMS call this service makes on a
/// caller's behalf: this service's own regional endpoint name
/// (`smithy_query(query="service_info")`: `sigv4Name` `connect`), which is what a key policy
/// confining a key to Amazon Connect's use of it names.
#[must_use]
pub fn via_service(region: &str) -> String {
    format!("connect.{region}.amazonaws.com")
}

/// The KMS operations one of these grants permits, as the key's own grant list reports them.
///
/// Exactly what writing and reading this instance's data under the key needs and no more: the
/// service encrypts the recordings, transcripts and reports it stores for the instance under
/// the key — directly (`Encrypt`) and through the data key envelope encryption asks the key
/// for (`GenerateDataKey`) — and decrypts them to read them back (`Decrypt`). That is the
/// whole of a grant "that allows Amazon Web Services principals to use KMS keys in
/// cryptographic operations": nothing that is not such a use is in it, in particular no
/// management operation, which a grant taken to encrypt one resource type's data has no reason
/// to carry.
pub const GRANT_OPERATIONS: [&str; 3] = ["Encrypt", "Decrypt", "GenerateDataKey"];

/// The error code KMS answers a key identifier this account and Region hold no key for.
const NOT_FOUND_CODE: &str = "NotFoundException";

/// One grant a storage configuration holds on the customer managed key its data is written
/// under.
///
/// Both members are what KMS answered: the key's own ARN as `kms:DescribeKey` reports it
/// (`KeyMetadata$Arn`) and the `GrantId` `kms:CreateGrant` minted. They are kept together
/// because retiring the grant names both — "to identify the grant to retire, use a grant
/// token, or both the grant ID and a key identifier of the KMS key" — and a grant token is a
/// credential, so none is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StorageKeyGrant {
    /// The ARN of the key the grant is on, as KMS reports the key.
    pub key_arn: String,
    /// The `GrantId` KMS minted for the grant.
    pub grant_id: String,
}

/// Why this service could not take the instance's grant on the key a storage configuration
/// names: the key it was asked for, and the error class AWS KMS answered under with the
/// sentence it worded.
///
/// The KEY is what the caller is told about ([`super::kms_key_not_found`]); the class and the
/// sentence are the OPERATOR's record of the cause, because whichever way the key refuses the
/// grant the configuration cannot be stored, and the service does not report which way to the
/// caller.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantRefusal {
    /// The key the configuration named, as the key service reports it (its key ARN), and as
    /// the REQUEST spelled it where the key service resolved it to no key at all.
    pub key: String,
    /// The error class KMS answered under (`AccessDeniedException`,
    /// `KMSInvalidStateException`, `DisabledException`), and [`NOT_FOUND_CODE`] for the key
    /// identifier KMS resolved to no key at all.
    pub code: String,
    /// The sentence KMS worded, and EMPTY where KMS answered about the key without one — a
    /// key identifier it resolved to nothing.
    pub stated: String,
}

impl GrantRefusal {
    /// The class and sentence KMS answered, as ONE line for an operator: the cause of a
    /// refusal this service states in its own fixed words, which would otherwise be lost.
    #[must_use]
    pub fn cause(&self) -> String {
        if self.stated.is_empty() {
            self.code.clone()
        } else {
            format!("{}: {}", self.code, self.stated)
        }
    }
}

/// The KMS key the data of the storage configuration `config` is written under, or `None`
/// when it names none.
///
/// Read off whichever member carries that storage resource's settings: an S3 bucket's
/// `EncryptionConfig` is optional ("the Amazon S3 encryption configuration"), a Kinesis video
/// stream's is required, and the remaining storage types carry no encryption configuration at
/// all. `EncryptionType` is the discriminator — the model's `EncryptionType` catalog has the
/// single value [`KMS_ENCRYPTION_TYPE`] today, and a configuration declaring any other type
/// names no KMS key to take a grant on. An empty `KeyId` names no key either.
#[must_use]
pub fn encryption_key_id(config: &InstanceStorageConfig) -> Option<&str> {
    let s3 = config
        .s3_config
        .as_ref()
        .and_then(|s3| s3.encryption_config.as_ref());
    let kinesis_video = config
        .kinesis_video_stream_config
        .as_ref()
        .map(|stream| &stream.encryption_config);
    s3.or(kinesis_video)
        .filter(|encryption| encryption.encryption_type == KMS_ENCRYPTION_TYPE)
        .map(|encryption| encryption.key_id.as_str())
        .filter(|key_id| !key_id.is_empty())
}

/// The `EncryptionType` under which an `EncryptionConfig` names an AWS KMS key, the single
/// member of the model's catalog (`super::types::ENCRYPTION_TYPE_VALUES`).
pub const KMS_ENCRYPTION_TYPE: &str = "KMS";

/// Take the grant the instance whose service-linked role is `grantee_principal` needs on the
/// key `key_id` names, for the caller of `ctx`.
///
/// `Ok(None)` for every answer that establishes nothing (see the module docs), so an emulator
/// with no KMS beside this one stores the configuration as it stands rather than refusing it
/// on evidence it does not have.
///
/// Call it with NO store of this service held: it awaits.
pub async fn take_storage_key_grant<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    key_id: &str,
    grantee_principal: &str,
) -> Result<Option<StorageKeyGrant>, GrantRefusal> {
    // The key is RESOLVED first: a grant names the key it was taken on by the key's own ARN,
    // which is also the identifier it is retired by, while the member admits an alias and a
    // bare key id beside that ARN. The read is the tree's one reading of a key identifier
    // (`service_common::kms_key`), so it is resolved in the same Region every other question
    // this service puts to KMS about a key is.
    let described = match ::service_common::kms_key::described_key(ctx, region, key_id).await {
        ::service_common::kms_key::KeyAnswer::Described(described) => described,
        // KMS stated the account and Region hold no key this identifier resolves to, so there
        // is no key to write the data under and none to take a grant on.
        ::service_common::kms_key::KeyAnswer::Absent => {
            return Err(GrantRefusal {
                key: key_id.to_string(),
                code: NOT_FOUND_CODE.to_string(),
                stated: String::new(),
            })
        }
        ::service_common::kms_key::KeyAnswer::Unknown => return Ok(None),
    };
    let key_arn = described.key_arn;
    // The grant is taken at the endpoint HOLDING the key, which is the Region that key's own
    // ARN names; a key ARN whose Region segment is no Region label leaves the Region the
    // request was signed for, the same reading the lookup above made.
    let key_region = ::service_common::arn::parse(&key_arn)
        .and_then(|arn| ::service_common::arn::region_label(arn.region))
        .unwrap_or(region);
    // Held for exactly as long as the call is in flight: dropping it forgets the record and
    // deletes the credential the call was signed with.
    let session =
        ::service_common::forward_access_sessions::open(engine, ctx, &via_service(key_region));
    let Some(client) =
        ::service_common::kms_key::kms_client_in_session(ctx, key_region, session.as_ref())
    else {
        return Ok(None);
    };
    let mut request = client
        .create_grant()
        .key_id(&key_arn)
        // "The identity that gets the permissions specified in the grant": the principal the
        // instance presents, which is the one a key policy and a `kms:CreateGrant` condition
        // written for this instance's storage name. It is not the caller's to choose — it is
        // the role this service minted for the instance being configured.
        .grantee_principal(grantee_principal)
        // The principal that takes the authorization back is the one it was taken for, since
        // removing or re-keying the configuration is what retires it.
        .retiring_principal(grantee_principal);
    for operation in GRANT_OPERATIONS {
        request = request.operations(::aws_sdk_kms::types::GrantOperation::from(operation));
    }
    let created = match request.send().await {
        Ok(created) => created,
        Err(error) => {
            return match answered_about_the_key(&error) {
                Some((code, stated)) => Err(GrantRefusal {
                    key: key_arn,
                    code,
                    stated,
                }),
                None => Ok(None),
            };
        }
    };
    match created.grant_id {
        Some(grant_id) if !grant_id.is_empty() => Ok(Some(StorageKeyGrant { key_arn, grant_id })),
        // A grant KMS reported without an id is one nothing can retire, so it is not recorded
        // as one this configuration holds.
        _ => {
            ::tracing::warn!(
                key_arn = ?key_arn,
                "KMS reported no GrantId for the grant this storage configuration needs"
            );
            Ok(None)
        }
    }
}

/// Retire `grant`, at the endpoint holding its key.
///
/// Best effort and reported nowhere: the configuration it was taken for no longer writes under
/// the key either way, and a grant KMS no longer holds — one a key owner revoked, one on a key
/// whose deletion is scheduled — is already retired as far as this service is concerned.
///
/// Call it with NO store of this service held: it awaits.
pub async fn retire_storage_key_grant(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    grant: &StorageKeyGrant,
) {
    let key_region = ::service_common::arn::parse(&grant.key_arn)
        .and_then(|arn| ::service_common::arn::region_label(arn.region))
        .unwrap_or(region);
    let Some(client) = ::service_common::kms_key::kms_client(ctx, key_region) else {
        return;
    };
    if let Err(error) = client
        .retire_grant()
        .key_id(&grant.key_arn)
        .grant_id(&grant.grant_id)
        .send()
        .await
    {
        ::tracing::warn!(
            key_arn = ?grant.key_arn,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the KMS grant this storage configuration held could not be retired"
        );
    }
}

/// How one failed `kms:CreateGrant` is read: an answer KMS gave with a CLIENT status is its
/// judgement of a request that is entirely about the key, reported as the class it came under
/// and the sentence it worded, and `None` for everything that establishes nothing about it (see
/// the module docs). A 5xx is about KMS rather than about the key, whatever code travels with
/// it.
fn answered_about_the_key(
    error: &::aws_sdk_kms::error::SdkError<
        ::aws_sdk_kms::operation::create_grant::CreateGrantError,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> Option<(String, String)> {
    let answered = error
        .raw_response()
        .filter(|response| response.status().is_client_error());
    // The front door's OWN refusal of a call that reached no service — an emulator with no KMS
    // mounted beside this one — is not KMS answering about the key, whatever status it carries
    // (`service_common::in_process_refusal`).
    let reached_nothing = error
        .raw_response()
        .and_then(|response| response.body().bytes())
        .is_some_and(::service_common::in_process_refusal::is_transport_refusal);
    let code = ProvideErrorMetadata::code(error).unwrap_or_default();
    if answered.is_some() && !reached_nothing && !code.is_empty() {
        let stated = ProvideErrorMetadata::message(error).unwrap_or_default();
        if !stated.is_empty() {
            return Some((code.to_string(), stated.to_string()));
        }
    }
    // Visible to an operator: an answer nothing can be read from is not a judgement about the
    // key, so without this line it would be indistinguishable from a key that was granted on.
    ::tracing::warn!(
        error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
        "KMS gave no answer about this key, so no grant was taken for this storage configuration"
    );
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::{
        EncryptionConfig, KinesisFirehoseConfig, KinesisStreamConfig, KinesisVideoStreamConfig,
        S3Config,
    };

    /// RULE: the value of `kms:ViaService` for a KMS call this service makes on a caller's
    /// behalf is this service's own regional endpoint name, in the Region the key lives in.
    /// The rows differ along that Region.
    #[test]
    fn a_call_on_a_callers_behalf_arrives_through_this_services_endpoint() {
        for (case, region, expected) in [
            ("the signing region", "us-east-1", "connect.us-east-1.amazonaws.com"),
            ("another region", "eu-west-2", "connect.eu-west-2.amazonaws.com"),
            ("a region of another partition", "cn-north-1", "connect.cn-north-1.amazonaws.com"),
        ] {
            let stated = via_service(region);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// The `EncryptionConfig` naming `key_id` under `encryption_type`.
    fn encryption(encryption_type: &str, key_id: &str) -> EncryptionConfig {
        EncryptionConfig {
            encryption_type: encryption_type.to_string(),
            key_id: key_id.to_string(),
        }
    }

    /// An `S3` configuration whose bucket carries `encryption_config`.
    fn s3(encryption_config: Option<EncryptionConfig>) -> InstanceStorageConfig {
        InstanceStorageConfig {
            storage_type: "S3".to_string(),
            s3_config: Some(S3Config {
                bucket_name: "connect-recordings".to_string(),
                bucket_prefix: "recordings".to_string(),
                encryption_config,
            }),
            ..InstanceStorageConfig::default()
        }
    }

    /// A `KINESIS_VIDEO_STREAM` configuration carrying `encryption_config`, which that
    /// storage type's settings require.
    fn kinesis_video(encryption_config: EncryptionConfig) -> InstanceStorageConfig {
        InstanceStorageConfig {
            storage_type: "KINESIS_VIDEO_STREAM".to_string(),
            kinesis_video_stream_config: Some(KinesisVideoStreamConfig {
                prefix: "media".to_string(),
                retention_period_hours: 1,
                encryption_config,
            }),
            ..InstanceStorageConfig::default()
        }
    }

    /// RULE: the key a storage configuration's data is written under is read off whichever
    /// member carries that storage resource's settings, and only where that member declares
    /// a KMS encryption of a non-empty key.
    ///
    /// The rows differ along the storage type, whether an encryption configuration is there
    /// at all, the encryption type it declares and whether it names a key.
    #[test]
    fn the_key_is_read_off_the_storage_types_own_member() {
        let key = "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";
        let rows: Vec<(&str, InstanceStorageConfig, Option<&str>)> = vec![
            (
                "an S3 bucket encrypted under a key ARN",
                s3(Some(encryption(KMS_ENCRYPTION_TYPE, key))),
                Some(key),
            ),
            (
                "an S3 bucket encrypted under a bare key id",
                s3(Some(encryption(
                    KMS_ENCRYPTION_TYPE,
                    "1234abcd-12ab-34cd-56ef-1234567890ab",
                ))),
                Some("1234abcd-12ab-34cd-56ef-1234567890ab"),
            ),
            (
                "an S3 bucket encrypted under an alias",
                s3(Some(encryption(KMS_ENCRYPTION_TYPE, "alias/connect"))),
                Some("alias/connect"),
            ),
            ("an S3 bucket with no encryption configuration", s3(None), None),
            (
                "an S3 bucket whose encryption names no key",
                s3(Some(encryption(KMS_ENCRYPTION_TYPE, ""))),
                None,
            ),
            (
                "an S3 bucket declaring another encryption type",
                s3(Some(encryption("SSE_S3", key))),
                None,
            ),
            (
                "a Kinesis video stream encrypted under a key",
                kinesis_video(encryption(KMS_ENCRYPTION_TYPE, key)),
                Some(key),
            ),
            (
                "a Kinesis video stream whose encryption names no key",
                kinesis_video(encryption(KMS_ENCRYPTION_TYPE, "")),
                None,
            ),
            (
                "a Kinesis data stream, which carries no encryption configuration",
                InstanceStorageConfig {
                    storage_type: "KINESIS_STREAM".to_string(),
                    kinesis_stream_config: Some(KinesisStreamConfig {
                        stream_arn: "arn:aws:kinesis:us-east-1:000000000000:stream/ctr"
                            .to_string(),
                    }),
                    ..InstanceStorageConfig::default()
                },
                None,
            ),
            (
                "a Firehose delivery stream, which carries no encryption configuration",
                InstanceStorageConfig {
                    storage_type: "KINESIS_FIREHOSE".to_string(),
                    kinesis_firehose_config: Some(KinesisFirehoseConfig {
                        firehose_arn: "arn:aws:firehose:us-east-1:000000000000:deliverystream/ctr"
                            .to_string(),
                    }),
                    ..InstanceStorageConfig::default()
                },
                None,
            ),
        ];
        for (case, config, expected) in rows {
            let actual = encryption_key_id(&config);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: a refusal keeps the class KMS answered under and the sentence it worded, as ONE
    /// line naming the cause for an operator — the class alone where KMS worded no sentence.
    ///
    /// The rows differ along the class KMS answered under and whether it carried a sentence.
    #[test]
    fn a_refusal_carries_the_class_and_the_sentence_kms_answered() {
        let key_arn =
            "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";
        let denial = format!(
            "User: arn:aws:iam::000000000000:user/operator is not authorized to perform: \
             kms:CreateGrant on resource: {key_arn}"
        );
        let rows: Vec<(&str, &str, String, String)> = vec![
            (
                "no authority in force reaches the key",
                "AccessDeniedException",
                denial.clone(),
                format!("AccessDeniedException: {denial}"),
            ),
            (
                "the account and Region hold no such key",
                NOT_FOUND_CODE,
                String::new(),
                NOT_FOUND_CODE.to_string(),
            ),
            (
                "the key's deletion is scheduled",
                "KMSInvalidStateException",
                format!("{key_arn} is pending deletion."),
                format!("KMSInvalidStateException: {key_arn} is pending deletion."),
            ),
            (
                "the key is disabled",
                "DisabledException",
                format!("{key_arn} is disabled."),
                format!("DisabledException: {key_arn} is disabled."),
            ),
        ];
        for (case, code, stated, expected) in rows {
            let refusal = GrantRefusal {
                key: key_arn.to_string(),
                code: code.to_string(),
                stated: stated.clone(),
            };
            assert_eq!(
                refusal.cause(),
                expected,
                "case {case:?}: expected {expected:?}, got {:?}",
                refusal.cause()
            );
            assert_eq!(
                refusal.key, key_arn,
                "case {case:?}: expected the key {key_arn:?}, got {:?}",
                refusal.key
            );
        }
    }
}
