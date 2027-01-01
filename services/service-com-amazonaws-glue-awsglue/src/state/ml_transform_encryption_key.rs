// SPDX-License-Identifier: CC0-1.0

//! The customer KMS keys a machine learning transform's data is encrypted under: whether each
//! identifier the create names RESOLVES to a key the transform could use, and whether the
//! transform's own role may read that key.
//!
//! # The rule this module implements
//!
//! "Machine learning transforms can access user data encrypted in Amazon S3 using KMS"
//! (`TransformEncryption`), under "the ID for the customer-provided KMS key"
//! (`MLUserDataEncryption$KmsKeyId`) and, for the transform's TASK RUNS, under the keys of the
//! security configuration `TransformEncryption$TaskRunSecurityConfigurationName` names —
//! "imported labels and trained transforms can now be encrypted using a customer provided KMS
//! key" (`TransformEncryption`). So a create that names a key is naming one every task run of
//! that transform will have to encrypt and decrypt its data with. The member's `@length` and
//! `@pattern` can say only that a value is a run of characters; whether it names a key, and
//! whether the transform could use it, is KMS's to answer. The create therefore RESOLVES those
//! keys before it registers anything, and reads each as the transform's own work will read it —
//! as a session of its `Role` ([`ML_TRANSFORM_ROLE_SESSION_NAME`]):
//!
//! * a `KmsKeyId` in none of the forms KMS issues a key or an alias under
//!   ([`::service_common::kms_key::could_name_a_key`]) names nothing to resolve; one KMS answers
//!   it holds no key for resolves to nothing; and one KMS resolves to a key whose state admits no
//!   cryptographic use, or under which no data key can be generated, names a key the transform's
//!   user data could not be encrypted with. All three are the create's modelled
//!   `InvalidInputException` with the service's fixed sentence for this check
//!   ([`ML_USER_DATA_KEY_UNRESOLVED`]);
//! * a key KMS DOES resolve is then asked about as the transform's own work will ask about it, so
//!   a role the account's records do not permit [`DESCRIBE_KEY_ACTION`] on that key is the
//!   create's modelled `AccessDeniedException`, carrying the key service's own answer relayed
//!   whole ([`relayed_describe_key_denial`]).
//!
//! # What a refusal has to be grounded in
//!
//! Only a definite negative refuses. KMS answering nothing about the identifier — a deployment
//! with no KMS mounted beside this service, a fault, a throttle, a key of another account, which
//! is not this emulator's to hold — establishes nothing, and neither does a role the account's
//! own IAM can show nothing about ([`super::role_policy_documents`] answers `None` for one): a
//! role is routinely provisioned out of band, so what cannot be read about it says nothing about
//! its permissions. Nor does a state or a kind of key KMS stated nothing about. A role the
//! records DO show is decided by them, down to the implicit deny a role carrying no identity
//! document at all falls to — "a request results in an implicit denial if no applicable `Allow`
//! is found" — which is exactly the position a role that was never granted `kms:DescribeKey` is
//! in.
//!
//! Both halves of an authorization decision are in force, in IAM's own order: the
//! IDENTITY-based documents on the role, and the KEY's own key policy, read through the one
//! reading of a key policy this workspace has ([`::service_common::kms_key::key_policy`]). A
//! key policy statement that names the ACCOUNT delegates the decision to that account's own
//! identity-based policies rather than granting to every principal in it, which is why the
//! grant is decided against the role's own spelling alone while a DENY is decided against the
//! account's spellings beside it ([`::service_common::iam_authorization::account_principals`]).

use ::service_common::iam_authorization::{self as authorization, Decision, PreparedDocument};
use ::service_common::kms_key;
use ::service_common::relayed_refusal::{caught_exception_message, CaughtCall};

use super::*;

/// `CreateMLTransform` naming a `KmsKeyId` that resolves to no key of this account and Region.
///
/// RECORDED constant, and the whole message: entirely fixed text with no variable part — neither
/// the identifier the request sent nor the transform it would have registered — conflating a key
/// that is not there with one the caller may not read, which is what a key lookup that resolves
/// nothing cannot tell apart. A client recognises the refusal by its wording alone, since it
/// shares the operation's `InvalidInputException` with every other input refusal.
pub const ML_USER_DATA_KEY_UNRESOLVED: &str =
    "KmsKeyId does not exist or user does not have access to it.";

/// The KMS action Glue takes on the key a transform's encryption settings name: reading the key
/// — "describes the key" — is what resolves it, and it is taken on the KEY's own ARN.
///
/// Qualified the way the key service publishes its actions (`kms:` before the API name), which
/// IAM compares without regard to case, so a role whose document grants `kms:describekey` grants
/// exactly this.
pub const DESCRIBE_KEY_ACTION: &str = "kms:DescribeKey";

/// The ROLE-SESSION NAME Glue reads a transform's encryption key under.
///
/// CHOSEN, not recorded: the recorded refusal names a SESSION of the transform's `Role` — "the
/// name or Amazon Resource Name (ARN) of the IAM role with the required permissions"
/// (`CreateMLTransform$Role`) — and withholds the name that session was opened under. It names
/// the service and the kind of session and carries no value of one request and never the
/// transform's own name, the way the name a session runner's session is opened under does
/// ([`super::SESSION_ROLE_SESSION_NAME`]) and the name a job runner's session is opened under
/// does ([`super::JOB_RUN_ROLE_SESSION_NAME`], which IS recorded).
pub const ML_TRANSFORM_ROLE_SESSION_NAME: &str = "GlueMLTransformRunnerSession";

/// The HTTP status the key service answers an authorization refusal with: `AccessDeniedException`
/// is modelled a client error there
/// (`smithy_query(query="operation",operation="DescribeKey",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`
/// defaults every client error of that service to 400), which is the status the relayed envelope
/// states.
const KMS_ACCESS_DENIED_STATUS: u16 = 400;

/// The error class the key service answers an authorization refusal under, which is also the
/// simple name of the exception class the SDK relaying the call caught.
const KMS_ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// Why the create cannot register a transform under the key its encryption settings name.
///
/// The two refusals differ in CLASS, because they are different failures: an identifier that
/// resolves to no key is a defective input, while a key the transform's role may not read is an
/// authorization answer the key service gave.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TransformKeyRefusal {
    /// KMS resolves the identifier to no key of this account and Region, or it is not an
    /// identifier KMS issues a key under at all. The create's `InvalidInputException`, worded
    /// [`ML_USER_DATA_KEY_UNRESOLVED`].
    Unresolved,
    /// The records in force do not permit the transform's role [`DESCRIBE_KEY_ACTION`] on the
    /// key KMS resolved. The create's `AccessDeniedException`, carrying the key service's own
    /// answer ([`relayed_describe_key_denial`]).
    NotAuthorized(String),
}

/// The `MLUserDataEncryption$KmsKeyId` a request states, trimmed — and `None` for a request that
/// states none, which names no key to resolve.
///
/// A value of spaces alone names no key either: it is the empty identifier the member's pattern
/// also admits.
#[must_use]
pub fn stated_ml_user_data_key(encryption: Option<&TransformEncryption>) -> Option<String> {
    let key = encryption?
        .ml_user_data_encryption
        .as_ref()?
        .kms_key_id
        .as_deref()?
        .trim();
    (!key.is_empty()).then(|| key.to_string())
}

/// Why the create cannot register a transform under the key `encryption` names, or `None` when
/// Why the create cannot register a transform under the keys `encryption` names, or `None` when
/// every key it names resolves and the transform's role may read it — which includes every case
/// where nothing definite can be established about either.
///
/// TWO places a transform's encryption settings name a customer key, decided in the order the
/// shape lists them: the user-data key the request states itself
/// ([`stated_ml_user_data_key`]), judged on its existence AND on the read
/// ([`user_data_key_refusal`]), and every key the task-run security configuration this account
/// holds names ([`task_run_configuration_keys`]), judged on the read alone
/// ([`configuration_key_refusal`]).
///
/// `role` is the request's own `Role`, in either form that member takes
/// ([`super::glue_role_reference`]), because the keys are read as a session of it.
///
/// KMS is asked over the emulator's own in-process callback, through the one reading of a
/// caller-supplied key identifier this workspace has ([`::service_common::kms_key`]), and IAM's
/// records are read out of the SAME shared engine this service's state lives in — the roles and
/// documents `CreateRole`, `PutRolePolicy` and `AttachRolePolicy` wrote. Awaited with NO store
/// guard held: each guard is taken for its own read and what it holds is cloned out of it.
pub async fn transform_encryption_key_refusal<Eng: Send + Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    engine: &Eng,
    region: &str,
    role: &str,
    encryption: Option<&TransformEncryption>,
) -> Option<TransformKeyRefusal> {
    let encryption = encryption?;
    if let Some(key) = stated_ml_user_data_key(Some(encryption)) {
        if let Some(refusal) = user_data_key_refusal(ctx, engine, region, role, &key).await {
            return Some(refusal);
        }
    }
    for key in task_run_configuration_keys(engine, encryption) {
        if let Some(refusal) = configuration_key_refusal(ctx, engine, region, role, &key).await {
            return Some(refusal);
        }
    }
    None
}

/// Why the create cannot register a transform under the user-data key `key`, or `None` when it
/// resolves to a key the transform's role may read.
///
/// The member names "the ID for the customer-provided KMS key" the transform's user data is
/// encrypted with, so what it has to name is a key this account and Region hold that KMS would
/// still wrap that data under. Three answers say it does not, and each is the service's fixed
/// sentence for this check ([`ML_USER_DATA_KEY_UNRESOLVED`], which conflates a key that is not
/// there with one the caller cannot use):
///
/// * the value is in none of the forms KMS issues a key or an alias under, so there was never
///   anything to resolve — answered without a lookup;
/// * KMS answers that this account and Region hold no key it resolves to;
/// * KMS resolves it to a key whose own state admits no cryptographic use — one that is
///   disabled, or whose deletion is scheduled — or to a key no data key can be generated under,
///   which is a key the transform's user data could not be encrypted with either
///   ([`::service_common::kms_key::DescribedKey`]).
///
/// A key that passes all three is then read as the transform's role would read it
/// ([`withheld_key_read`]).
async fn user_data_key_refusal<Eng: Send + Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    engine: &Eng,
    region: &str,
    role: &str,
    key: &str,
) -> Option<TransformKeyRefusal> {
    // A value outside the forms KMS issues a key or an alias under is a reference with nothing to
    // resolve rather than a key that is missing, so it is answered without a lookup.
    if !kms_key::could_name_a_key(key) {
        return Some(TransformKeyRefusal::Unresolved);
    }
    let described = match kms_key::described_key(ctx, region, key).await {
        kms_key::KeyAnswer::Described(described) => described,
        kms_key::KeyAnswer::Absent => return Some(TransformKeyRefusal::Unresolved),
        // KMS said nothing about the key, which establishes nothing and refuses nothing.
        kms_key::KeyAnswer::Unknown => return None,
    };
    // Grounded in what KMS ANSWERED: a state or a kind it stated nothing about refuses nothing.
    if described.state_that_admits_no_use().is_some() || !described.is_symmetric_encryption() {
        return Some(TransformKeyRefusal::Unresolved);
    }
    withheld_key_read(ctx, engine, region, role, &described.key_arn).await
}

/// Why the create cannot register a transform whose task runs encrypt under `key`, or `None`
/// when the transform's role may read that key.
///
/// The key here is one a security configuration this account HOLDS names, not one the request
/// states, so only the READ of it is judged: whether the configuration's own key resolves is
/// settled where that configuration is written, and the sentence this surface words for an
/// unresolvable key names the request member `KmsKeyId`, which a configuration's key is not.
async fn configuration_key_refusal<Eng: Send + Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    engine: &Eng,
    region: &str,
    role: &str,
    key: &str,
) -> Option<TransformKeyRefusal> {
    let kms_key::KeyAnswer::Described(described) = kms_key::described_key(ctx, region, key).await
    else {
        // Nothing KMS answered about this key, so nothing is withheld on it.
        return None;
    };
    withheld_key_read(ctx, engine, region, role, &described.key_arn).await
}

/// Why the records in force withhold the read of the key `key_arn` from the transform's role, or
/// `None` when they permit it — which includes every case where nothing can be SHOWN about the
/// role.
///
/// The key's own policy is the resource-based half of the decision, asked about the ARN KMS
/// RESOLVED rather than the identifier the request named: an alias is not one of the forms a
/// key-policy read accepts, so the policy judged is the policy of the key the identifier resolved
/// to however it named it. It is read before the role's documents, so no guard is held across the
/// call.
async fn withheld_key_read<Eng: Send + Sync + 'static>(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    engine: &Eng,
    region: &str,
    role: &str,
    key_arn: &str,
) -> Option<TransformKeyRefusal> {
    let policy = kms_key::key_policy(ctx, region, key_arn).await;
    let role_arn = glue_role_reference(role).arn;
    let documents = iam_state(engine).and_then(|iam| {
        let records = iam.lock();
        role_policy_documents(role, &records)
    });
    // Nothing the account holds can be SHOWN about this role, so nothing is withheld from it.
    let documents = documents?;
    let prepared = authorization::prepare_documents(&documents);
    let reason = describe_key_withheld(&prepared, key_arn, policy.as_deref(), &role_arn, region)?;
    let principal = ::service_common::iam_role::assumed_role_session_arn(
        &role_arn,
        ML_TRANSFORM_ROLE_SESSION_NAME,
    );
    Some(TransformKeyRefusal::NotAuthorized(
        relayed_describe_key_denial(&principal, key_arn, &reason),
    ))
}

/// The key service's own condition key naming the SERVICE a request to it arrived through:
/// "kms:ViaService … limits use of a KMS key to requests from specified Amazon Web Services
/// services" (the key service's own condition keys), which a key policy written for one service's
/// use of the key is scoped by.
const VIA_SERVICE_KEY: &str = "kms:ViaService";

/// The value that key carries for a read THIS service makes: its own regional endpoint name,
/// which is the form the key service compares such a clause against.
fn via_service_endpoint(region: &str) -> String {
    format!("{ARN_NAMESPACE}.{region}.amazonaws.com")
}

/// Every DISTINCT customer KMS key the task-run security configuration `encryption` names holds,
/// in the order the modelled `EncryptionConfiguration` lists its settings — and none at all for a
/// request naming no configuration, or one this account holds no configuration under.
///
/// "Imported labels and trained transforms can now be encrypted using a customer provided KMS
/// key" (`TransformEncryption`), and the configuration named for the transform's task runs is
/// where those keys are stated ([`super::task_run_security_configuration_defect`] is the other
/// question asked of that same record). Each setting carries the key ITS assets are encrypted
/// with, so each of them is a key the task runs would use.
///
/// The store's guard is taken for this read alone and the keys are CLONED out of it, so nothing
/// is asked of KMS or IAM under it. The list is bounded by
/// [`MAX_CHECKED_CONFIGURATION_KEYS`]: the `S3Encryption` member is a list with no modelled
/// length, so the number of lookups one create can ask for is bounded here rather than left to
/// the configuration.
fn task_run_configuration_keys<Eng: Send + Sync + 'static>(
    engine: &Eng,
    encryption: &TransformEncryption,
) -> Vec<String> {
    let Some(name) = encryption.task_run_security_configuration_name.as_deref() else {
        return Vec::new();
    };
    let Some(state) = super::service_state(engine) else {
        return Vec::new();
    };
    let store = state.lock();
    let Some(held) = store.security_configurations.get(name) else {
        return Vec::new();
    };
    let configuration = &held.encryption_configuration;
    let stated = |key: Option<&String>| {
        key.map(|key| key.trim().to_string())
            .filter(|key| !key.is_empty())
    };
    let mut keys: Vec<String> = configuration
        .s3_encryption
        .iter()
        .flatten()
        .filter_map(|encryption| stated(encryption.kms_key_arn.as_ref()))
        .chain(
            configuration
                .cloud_watch_encryption
                .iter()
                .filter_map(|encryption| stated(encryption.kms_key_arn.as_ref())),
        )
        .chain(
            configuration
                .job_bookmarks_encryption
                .iter()
                .filter_map(|encryption| stated(encryption.kms_key_arn.as_ref())),
        )
        .chain(
            configuration
                .data_quality_encryption
                .iter()
                .filter_map(|encryption| stated(encryption.kms_key_arn.as_ref())),
        )
        .collect();
    keys.dedup();
    keys.truncate(MAX_CHECKED_CONFIGURATION_KEYS);
    keys
}

/// The most DISTINCT keys of one security configuration a create asks KMS about.
///
/// CHOSEN, not an AWS quota: `EncryptionConfiguration$S3Encryption` is a list the model bounds
/// nowhere, so the number of key lookups one create can be made to perform is bounded here. A
/// configuration stays well inside it in practice — the modelled settings carry one key each.
pub const MAX_CHECKED_CONFIGURATION_KEYS: usize = 8;

/// WHICH of IAM's rules withholds [`DESCRIBE_KEY_ACTION`] on `key_arn` from the role `role_arn`,
/// or `None` when the records in force permit the read.
///
/// Decided over BOTH halves in IAM's own order: the role's identity-based documents `prepared`
/// and the key's own `policy`, where an explicit `Deny` from either refuses and, within one
/// account, an `Allow` from either is enough
/// ([`::service_common::iam_authorization::is_allowed`]) — the same reading this crate makes of
/// the resource policy of every other store a Glue role reads through
/// ([`super::CrawlReadAuthorization`]).
///
/// A key policy statement is read as the key service reads one: a statement naming the ACCOUNT
/// delegates the decision to that account's own identity-based policies, so it grants this role
/// nothing, while one DENYING the account refuses each of its principals — which is why the
/// grant is decided against the role's own spelling and the deny against the account's spellings
/// beside it.
///
/// The reason clauses are the shared ones every service that decides this question words its
/// refusal with, because the refusal this feeds is the KEY SERVICE's answer rather than Glue's
/// own: a call an explicit `Deny` refuses and a call nothing grants need different fixes, and
/// the service that answered says which it was.
fn describe_key_withheld(
    prepared: &[PreparedDocument],
    key_arn: &str,
    policy: Option<&str>,
    role_arn: &str,
    region: &str,
) -> Option<String> {
    // What a statement scoped to this path to the key is written over: the principal the read is
    // made as, and the SERVICE it arrives through — so a key-policy grant narrowed to either is
    // decided as narrowly as it is written rather than left undecided.
    let context = [
        (PRINCIPAL_ARN_KEY.to_string(), role_arn.to_string()),
        (VIA_SERVICE_KEY.to_string(), via_service_endpoint(region)),
    ];
    let own = [role_arn.to_string()];
    let mut every = vec![role_arn.to_string()];
    every.extend(authorization::account_principals(role_arn));
    let granting =
        authorization::Request::new(DESCRIBE_KEY_ACTION, key_arn, &own).with_context(&context);
    let denying =
        authorization::Request::new(DESCRIBE_KEY_ACTION, key_arn, &every).with_context(&context);
    let by_resource = match policy {
        Some(document) if authorization::resource_decision(document, &denying) == Decision::Denied => {
            Decision::Denied
        }
        Some(document) => authorization::resource_decision(document, &granting),
        None => Decision::NotStated,
    };
    let by_identity = authorization::identity_decision_prepared(prepared, &granting);
    if authorization::is_allowed(by_identity, by_resource) {
        return None;
    }
    Some(if by_resource == Decision::Denied {
        authorization::RESOURCE_POLICY_EXPLICIT_DENY.to_string()
    } else if by_identity == Decision::Denied {
        authorization::IDENTITY_POLICY_EXPLICIT_DENY.to_string()
    } else {
        authorization::no_identity_policy_allows(DESCRIBE_KEY_ACTION)
    })
}

/// The key service's refusal of the key read, as the create reports it to its caller: that
/// service's own sentence — who was refused, which action, on which key and which of IAM's rules
/// withheld it — then the envelope the SDK layer relaying such a call states around a failed one,
/// rendered by the workspace's one renderer of that form
/// ([`::service_common::relayed_refusal::caught_exception_message`]).
///
/// `principal` is the session the read was made as, `key_arn` the key KMS resolved and `reason`
/// the clause naming the rule that withheld it ([`describe_key_withheld`]). The request id
/// belongs to the relayed CALL, so one of that form is minted per call and never derived from
/// anything in the request.
#[must_use]
pub fn relayed_describe_key_denial(principal: &str, key_arn: &str, reason: &str) -> String {
    caught_exception_message(
        "",
        "",
        &authorization::not_authorized_by_identity_policy(
            principal,
            DESCRIBE_KEY_ACTION,
            key_arn,
            reason,
        ),
        CaughtCall {
            service: catalog_encryption::KMS_SDK_SERVICE_NAME,
            status: KMS_ACCESS_DENIED_STATUS,
            code: KMS_ACCESS_DENIED_CODE,
            request_id: &::service_common::query_error_envelope::new_request_id(),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ops::types::MLUserDataEncryption;

    /// The settings a create carries for `key` under the SSE-KMS mode.
    fn encryption(key: Option<&str>) -> TransformEncryption {
        TransformEncryption {
            ml_user_data_encryption: Some(MLUserDataEncryption {
                ml_user_data_encryption_mode: "SSE-KMS".to_string(),
                kms_key_id: key.map(str::to_string),
            }),
            task_run_security_configuration_name: None,
        }
    }

    /// RULE: a `KmsKeyId` is the key to resolve exactly when the settings state one that is not
    /// the empty identifier the member's pattern also admits.
    ///
    /// The rows differ along what the rule generalises over: whether the settings are there at
    /// all, whether they carry the user-data encryption, and the FORM of the value they state (a
    /// key id, a key ARN, an alias, the empty value, spaces, a value needing trimming).
    #[test]
    fn only_a_stated_key_is_one_to_resolve() {
        let key_arn = "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";
        // (case, the settings the create carried, the key to resolve)
        let rows: Vec<(&str, Option<TransformEncryption>, Option<String>)> = vec![
            ("no encryption settings at all", None, None),
            (
                "settings carrying no user-data encryption",
                Some(TransformEncryption {
                    ml_user_data_encryption: None,
                    task_run_security_configuration_name: Some("configured".to_string()),
                }),
                None,
            ),
            ("a mode naming no key", Some(encryption(None)), None),
            (
                "a bare key id",
                Some(encryption(Some("1234abcd-12ab-34cd-56ef-1234567890ab"))),
                Some("1234abcd-12ab-34cd-56ef-1234567890ab".to_string()),
            ),
            (
                "a key ARN",
                Some(encryption(Some(key_arn))),
                Some(key_arn.to_string()),
            ),
            (
                "an alias",
                Some(encryption(Some("alias/glue-ml"))),
                Some("alias/glue-ml".to_string()),
            ),
            (
                "a value carrying surrounding spaces",
                Some(encryption(Some("  alias/glue-ml  "))),
                Some("alias/glue-ml".to_string()),
            ),
            ("the empty value", Some(encryption(Some(""))), None),
            ("spaces alone", Some(encryption(Some("   "))), None),
        ];
        for (case, settings, expected) in rows {
            let stated = stated_ml_user_data_key(settings.as_ref());
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// One row of the decision table: the case, the documents the role carries, the key's own
    /// policy and the clause the refusal carries. Named so the table reads as data.
    type DecisionRow = (&'static str, Vec<String>, Option<String>, Option<String>);

    /// A key policy granting `principal` the key read, scoped to the requests that arrive
    /// through `via_service` — the form a key policy written for one service's path to the key
    /// takes.
    fn via_service_key_policy(principal: &str, via_service: &str) -> String {
        ::serde_json::json!({
            "Version": "2012-10-17",
            "Statement": [{
                "Effect": "Allow",
                "Principal": { "AWS": principal },
                "Action": DESCRIBE_KEY_ACTION,
                "Resource": "*",
                "Condition": { "StringEquals": { VIA_SERVICE_KEY: via_service } },
            }],
        })
        .to_string()
    }

    /// RULE: the read of the key is withheld unless the role's own documents or the key's own
    /// policy allow it, an explicit deny from either withholds it, and the clause the refusal
    /// carries names which rule withheld it.
    ///
    /// The rows differ along what the rule generalises over: what the role's documents say
    /// (nothing, a grant of the action, a grant written with a wildcard, a grant of another
    /// action, a grant on another key, an explicit deny), what the key's policy says (none, a
    /// grant to the role itself, the default policy that names the account, an explicit deny of
    /// the account) and which of the two halves decides.
    #[test]
    fn the_read_of_the_key_is_decided_by_both_halves() {
        let role_arn = "arn:aws:iam::000000000000:role/glue-ml-transform-role";
        let key_arn = "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";
        let other_key = "arn:aws:kms:us-east-1:000000000000:key/99999999-9999-4999-8999-999999999999";
        let statement = |effect: &str, action: &str, resource: &str| {
            ::serde_json::json!({
                "Version": "2012-10-17",
                "Statement": [{ "Effect": effect, "Action": action, "Resource": resource }],
            })
            .to_string()
        };
        let key_policy = |effect: &str, principal: &str| {
            ::serde_json::json!({
                "Version": "2012-10-17",
                "Statement": [{
                    "Effect": effect,
                    "Principal": { "AWS": principal },
                    "Action": "kms:*",
                    "Resource": "*",
                }],
            })
            .to_string()
        };
        // (case, the role's documents, the key's own policy, the clause the refusal carries)
        let rows: Vec<DecisionRow> = vec![
            (
                "a role the account holds with no document at all",
                Vec::new(),
                None,
                Some(authorization::no_identity_policy_allows(DESCRIBE_KEY_ACTION)),
            ),
            (
                "a role granted the key read on the key",
                vec![statement("Allow", DESCRIBE_KEY_ACTION, key_arn)],
                None,
                None,
            ),
            (
                "a role granted every key action by wildcard",
                vec![statement("Allow", "kms:*", "*")],
                None,
                None,
            ),
            (
                "a role granted another action of the same service",
                vec![statement("Allow", "kms:Decrypt", key_arn)],
                None,
                Some(authorization::no_identity_policy_allows(DESCRIBE_KEY_ACTION)),
            ),
            (
                "a role granted the key read on another key",
                vec![statement("Allow", DESCRIBE_KEY_ACTION, other_key)],
                None,
                Some(authorization::no_identity_policy_allows(DESCRIBE_KEY_ACTION)),
            ),
            (
                "a role explicitly denied the key read",
                vec![
                    statement("Allow", "kms:*", "*"),
                    statement("Deny", DESCRIBE_KEY_ACTION, key_arn),
                ],
                None,
                Some(authorization::IDENTITY_POLICY_EXPLICIT_DENY.to_string()),
            ),
            (
                "a key whose policy grants the role itself",
                Vec::new(),
                Some(key_policy("Allow", role_arn)),
                None,
            ),
            (
                "a key whose policy names the account, which delegates to the role's documents",
                Vec::new(),
                Some(key_policy("Allow", "arn:aws:iam::000000000000:root")),
                Some(authorization::no_identity_policy_allows(DESCRIBE_KEY_ACTION)),
            ),
            (
                "a key whose policy denies the account the role belongs to",
                vec![statement("Allow", "kms:*", "*")],
                Some(key_policy("Deny", "arn:aws:iam::000000000000:root")),
                Some(authorization::RESOURCE_POLICY_EXPLICIT_DENY.to_string()),
            ),
            (
                "a key whose policy grants the role through THIS service",
                Vec::new(),
                Some(via_service_key_policy(role_arn, "glue.us-east-1.amazonaws.com")),
                None,
            ),
            (
                "a key whose policy grants the role through another service",
                Vec::new(),
                Some(via_service_key_policy(role_arn, "s3.us-east-1.amazonaws.com")),
                Some(authorization::no_identity_policy_allows(DESCRIBE_KEY_ACTION)),
            ),
        ];
        for (case, documents, policy, expected) in rows {
            let prepared = authorization::prepare_documents(&documents);
            let withheld =
                describe_key_withheld(&prepared, key_arn, policy.as_deref(), role_arn, "us-east-1");
            assert_eq!(
                withheld, expected,
                "case {case:?}: expected {expected:?}, got {withheld:?}"
            );
        }
    }

    /// RULE: the refusal the caller reads is the key service's own sentence followed by the
    /// envelope naming the call it came from, and every call reports its own request id.
    ///
    /// The rows differ along the session refused, the key it was refused on and the rule that
    /// withheld the read.
    #[test]
    fn the_denial_carries_the_key_services_sentence_and_the_call_it_came_from() {
        let key_arn = "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";
        // (case, the session the read was made as, the key, the clause)
        let rows = [
            (
                "a role carrying no grant",
                "arn:aws:sts::000000000000:assumed-role/glue-ml/GlueMLTransformRunnerSession",
                key_arn,
                authorization::no_identity_policy_allows(DESCRIBE_KEY_ACTION),
            ),
            (
                "a role an identity document denies",
                "arn:aws:sts::000000000000:assumed-role/other-role/GlueMLTransformRunnerSession",
                "arn:aws:kms:eu-west-1:000000000000:key/mrk-1234abcd12ab34cd56ef1234567890ab",
                authorization::IDENTITY_POLICY_EXPLICIT_DENY.to_string(),
            ),
        ];
        for (case, principal, key, reason) in rows {
            let message = relayed_describe_key_denial(principal, key, &reason);
            let head = format!(
                "User: {principal} is not authorized to perform: {DESCRIBE_KEY_ACTION} on \
                 resource: {key} {reason} (Service: {}; Status Code: {KMS_ACCESS_DENIED_STATUS}; \
                 Error Code: {KMS_ACCESS_DENIED_CODE}; Request ID: ",
                catalog_encryption::KMS_SDK_SERVICE_NAME
            );
            assert!(
                message.starts_with(&head),
                "case {case:?}: expected the message to start {head:?}, got {message:?}"
            );
            let request_id = message
                .strip_prefix(&head)
                .and_then(|rest| rest.strip_suffix("; Proxy: null)"))
                .unwrap_or_default();
            assert!(
                ::service_common::query_error_envelope::is_request_id(request_id),
                "case {case:?}: expected a request id, got {request_id:?}"
            );
            let again = relayed_describe_key_denial(principal, key, &reason);
            assert_ne!(
                message, again,
                "case {case:?}: expected each relayed call its own request id, got {message:?} \
                 twice"
            );
        }
    }
}
