// SPDX-License-Identifier: CC0-1.0

//! What a CUSTOMER MANAGED key a control-plane resource names has to be, and who may have
//! this service use it.
//!
//! Several resources of this control plane take a key of the caller's — a configuration
//! bundle's and a dataset's and an evaluator's and a gateway's `kmsKeyArn`, a payment
//! manager's, a policy engine's `encryptionKeyArn` — and every one of them means the same
//! thing: the resource's sensitive members are wrapped under that key, so this service has
//! to draw a data key from it to write them and decrypt that data key to read them back.
//! None of the facts that decide whether it can belongs to this store, which is why they
//! are all asked here rather than in any one `ops/` file:
//!
//! * WHAT THE KEY IS. The member's `@length` and `@pattern` say what a key ARN looks like,
//!   never whether this account and Region hold a key it names, what kind of key that is or
//!   what state it is in. `DescribeKey` answers all three
//!   ([`service_common::kms_key`], the tree's one reading of a caller-supplied key
//!   identifier), and two of its answers are refusals of the request itself: envelope
//!   encryption asks the key for a DATA KEY, which only a symmetric encryption key can
//!   produce, and a key in a state that admits no cryptographic use is one nothing could be
//!   wrapped under right now.
//! * WHO MAY USE IT. The key's own policy, the grants on it and the identity-based policies
//!   in force on the principal decide that, and all three are the key service's own
//!   documents — so the judgement is the key service's own
//!   ([`::service_com_amazonaws_kms_trentservice::state::authorization::authorize_use`]),
//!   taken where those documents live rather than re-read here. The principal judged is the
//!   CALLER, with `kms:ViaService` naming this service's path to the key
//!   ([`via_service`]), because this service performs the operation on the caller's behalf;
//!   a resource that names an execution role to run as is judged for that role too, since
//!   the material is unwrapped as the role once the resource is live.
//! * UNDER WHICH ENCRYPTION CONTEXT. Each cryptographic operation names the resource it is
//!   performed for ([`KeyRequest::with_context`]), so a key policy conditioned on
//!   `kms:EncryptionContext:…` confines a key to the resources it names: a create under a
//!   key fenced to another resource is refused with nothing written.
//!
//! The class a refusal falls in is this service's ([`KeyRefusal`]): what the key IS is a
//! member of the request failing validation (HTTP 400), while an authority that does not
//! reach the key is the modelled access denial (HTTP 403), carrying the key service's own
//! sentence after this service's.
//!
//! ONLY AN ANSWER ABOUT THE KEY refuses anything. An identifier that names no key this
//! emulator could hold, an emulator assembled with no key service to ask, an answer that
//! reached nothing, a key of another account and a key AWS MANAGES — whose policy AWS
//! writes for the service that uses it, so there is no statement of the caller's to judge —
//! all establish nothing, so they refuse nothing and leave the request exactly where it
//! stood.

use std::collections::HashMap;

use super::*;

use crate::ops::types::AccessDeniedException;

use ::service_com_amazonaws_kms_trentservice::state as kms_state;
use ::service_common::iam_authorization::{self as iam, Decision};

/// The namespace every AWS KMS action is published under, which is how a key policy names
/// the operation a use of the key performs.
const KMS_ACTION_NAMESPACE: &str = "kms";

/// The condition key a key policy confines a key to ONE service's path to it with: "the
/// value is the regional endpoint name of the service" the request arrived through.
const VIA_SERVICE_KEY: &str = "kms:ViaService";

/// The condition key a key policy confines a service's use of the key to ONE of that
/// service's resources with: "the ARN of an Amazon Web Services resource on behalf of which
/// the request is made", which for a use judged here is the resource the key wraps the
/// material of — the same value a grant taken for that resource carries in its `SourceArn`
/// constraint.
const SOURCE_ARN_KEY: &str = "aws:SourceArn";

/// The condition keys a use judged here MODELS, whatever resource it is for: the service's
/// path to the key ([`VIA_SERVICE_KEY`]) and the resource the use is made on behalf of
/// ([`SOURCE_ARN_KEY`]). A clause over one of them is decided against the value this use
/// really carries; the ENCRYPTION-CONTEXT entry the use carries is published beside them,
/// per resource family, because which entry that is depends on the resource
/// ([`KeyRequest::context`]).
///
/// A clause over any OTHER key — an encryption-context entry this service states no value
/// for — stays undecided, which is the fail-closed reading
/// ([`iam::Request::with_published_keys`]): it grants nothing, and a `Deny` carrying it still
/// refuses, because a refusal is never weakened on a value this evaluation could not
/// establish.
const PUBLISHED_CONDITION_KEYS: &[&str] = &[VIA_SERVICE_KEY, SOURCE_ARN_KEY];

/// What every `kms:EncryptionContext:` condition key opens with: the prefix a key policy
/// names one entry of a request's encryption context under.
pub const ENCRYPTION_CONTEXT_KEY_PREFIX: &str = "kms:EncryptionContext:";

/// The service principal this service's own calls on a customer managed key are made as:
/// the identity a key policy statement or a grant written for Bedrock AgentCore names
/// (`smithy_query(query="service_info")`: `cloudTrailEventSource`
/// `bedrock-agentcore.amazonaws.com`).
pub const AGENTCORE_SERVICE_PRINCIPAL: &str = "bedrock-agentcore.amazonaws.com";

/// The key-service operation an envelope encryption DRAWS the data key a resource's
/// members are wrapped under with, spelled as the IAM action a key policy or a grant names
/// it by.
pub const GENERATE_DATA_KEY_OPERATION: &str = "GenerateDataKey";

/// The operation reading those members back performs: the data key they are wrapped under
/// is decrypted for the read.
pub const DECRYPT_OPERATION: &str = "Decrypt";

/// The operation moving material OFF a key performs on the key it is moving off: a
/// rotation re-wraps what the old key holds, which is a re-encryption read as the key being
/// left (`ReEncryptFrom`, the action a key policy names that half by).
pub const RE_ENCRYPT_FROM_OPERATION: &str = "ReEncryptFrom";

/// How this service states a key that is not a SYMMETRIC ENCRYPTION key, and one the key
/// service holds in a state that admits no cryptographic use: the two sentences the MEMORY
/// gate of this same crate already words those classes with
/// ([`super::memory_encryption_key`]), re-exported rather than restated so one key is never
/// worded two ways by two resources of one control plane.
pub use super::memory_encryption_key::{KEY_IN_INVALID_STATE, ONLY_SYMMETRIC_KEYS_SUPPORTED};

/// Why the key a request named cannot be used for the resource it names — one variant per
/// class, each already the modelled error the handler answers with.
///
/// The CLASS is this service's: a key that is not there, is of the wrong kind or is in an
/// unusable state is a member of the request failing validation, while an authority that
/// does not reach the key is an access denial. The SENTENCE inside the access denial is the
/// key service's, relayed after this service's own.
#[derive(Debug, Clone)]
pub enum KeyRefusal {
    /// The key itself cannot carry the resource's material: HTTP 400.
    Validation(ValidationException),
    /// No authority in force reaches the key for this request: HTTP 403.
    AccessDenied(AccessDeniedException),
}

impl KeyRefusal {
    /// The sentence a client is told, whichever class this is — so a service that words its
    /// OWN class for a refusal of this use carries the same sentence into it.
    #[must_use]
    pub fn message(&self) -> &str {
        match self {
            Self::Validation(refused) => refused.message.as_str(),
            Self::AccessDenied(refused) => refused.message.as_deref().unwrap_or_default(),
        }
    }
}

/// How this service states a key identifier this account and Region hold no key for: that
/// the key was not found, and which key it was.
///
/// The text around the key is fixed; the key is the caller's own value, taken from the
/// request.
#[must_use]
pub fn key_not_found_message(key_arn: &str) -> String {
    format!("The KMS key was not found: {key_arn} does not exist")
}

/// The validation refusal for a `kms_key_arn`-style member whose key cannot carry a
/// resource's material: the sentence, reported both as the message and in the `fieldList`
/// the shape declares for exactly that.
///
/// `member` is the member the request carried the key in, so a refusal names the field the
/// caller has to change rather than a member of some other operation.
#[must_use]
pub fn key_validation(member: &str, message: &str) -> ValidationException {
    ValidationException {
        reason: VALIDATION_REASON_FIELD_VALIDATION_FAILED.to_string(),
        field_list: Some(vec![ValidationExceptionField {
            name: member.to_string(),
            message: message.to_string(),
        }]),
        message: message.to_string(),
    }
}

/// How this service states a key no authority in force lets it use on the caller's behalf:
/// the key the request named, and the key service's own sentence for the refusal after it.
///
/// The head is fixed for the class and names the key, which is what a caller repairs the
/// permission on; `stated` is the key service's sentence — which names the principal it
/// refused and the action it refused — relayed verbatim, and left out where the key service
/// worded none.
#[must_use]
pub fn key_use_denied_message(key_arn: &str, stated: Option<&str>) -> String {
    let head = format!("The caller does not have permission to use the KMS key: {key_arn}.");
    match stated.map(str::trim).filter(|stated| !stated.is_empty()) {
        Some(stated) => format!("{head} {stated}"),
        None => head,
    }
}

/// The value of the `kms:ViaService` condition key for a cryptographic operation this
/// service performs on a caller's behalf: this service's own regional endpoint name, as the
/// memory gate of this crate reads it ([`super::memory_encryption_key::via_service`]).
pub use super::memory_encryption_key::via_service;

/// The encryption-context entry a cryptographic operation for a CONFIGURATION BUNDLE
/// carries: the ARN of the bundle whose components the key wraps.
///
/// The entry is what a key policy — and a grant's own encryption-context constraint —
/// confines a key to ONE resource with, so each resource family carries its own, keyed by
/// this service's namespace and NAMED FOR the resource it carries: the convention the memory
/// gate of this crate states one with
/// ([`super::memory_encryption_key::MEMORY_ARN_CONTEXT_KEY`]) and the one this service's
/// data plane carries its jobs' ARNs under.
pub const CONFIGURATION_BUNDLE_ARN_CONTEXT_KEY: &str =
    "aws:bedrock-agentcore:configurationBundleArn";

/// The same entry for a DATASET, whose examples the key wraps.
pub const DATASET_ARN_CONTEXT_KEY: &str = "aws:bedrock-agentcore:datasetArn";

/// The same entry for an EVALUATOR, whose instructions and rating scale the key wraps.
pub const EVALUATOR_ARN_CONTEXT_KEY: &str = "aws:bedrock-agentcore:evaluatorArn";

/// The same entry for a GATEWAY, whose data the key wraps.
pub const GATEWAY_ARN_CONTEXT_KEY: &str = "aws:bedrock-agentcore:gatewayArn";

/// The same entry for a POLICY ENGINE, whose policies the key wraps.
pub const POLICY_ENGINE_ARN_CONTEXT_KEY: &str = "aws:bedrock-agentcore:policyEngineArn";

/// One resource's use of one customer managed key: which key, for which resource, under
/// which encryption context, for which operations, and as which identities.
#[derive(Debug, Clone)]
pub struct KeyRequest<'a> {
    /// The member the request carried the key identifier in, named by a validation refusal.
    member: &'a str,
    /// The key identifier the request carried.
    key_arn: &'a str,
    /// The resource the key is used for, which is the value `aws:SourceArn` and the
    /// encryption context carry.
    resource_arn: &'a str,
    /// The encryption-context entry that use carries the resource in, and `None` for a
    /// resource family this service records no context for — such a use is judged with no
    /// context at all.
    context_key: Option<&'a str>,
    /// The key-service operations the use needs, every one of which the authorities in
    /// force have to reach.
    operations: &'a [&'a str],
    /// An execution role the resource runs as, whose own use of the key is judged beside
    /// the caller's, and `None` for a resource that names none.
    role_arn: Option<&'a str>,
    /// The key a refusal NAMES, where that is not the key judged: a call that moves a
    /// resource off one key onto another is refused naming the key the REQUEST carried,
    /// whichever of the two withheld the operation, because that is the value the caller
    /// supplied and would have to change.
    reported_key_arn: Option<&'a str>,
    /// Whether the CALLER is among the identities judged. A use judged for the execution
    /// role ALONE answers a different question — whether the key is granted to that role —
    /// which a service may word as its own refusal class.
    judge_caller: bool,
}

impl<'a> KeyRequest<'a> {
    /// A use of `key_arn` for `resource_arn`, judged for the caller alone, under no
    /// encryption context, for the data-key draw a create performs.
    #[must_use]
    pub fn new(member: &'a str, key_arn: &'a str, resource_arn: &'a str) -> Self {
        Self {
            member,
            key_arn,
            resource_arn,
            context_key: None,
            operations: &[GENERATE_DATA_KEY_OPERATION],
            role_arn: None,
            reported_key_arn: None,
            judge_caller: true,
        }
    }

    /// The same use, carrying `resource_arn` in the encryption-context entry `context_key`.
    #[must_use]
    pub fn with_context(mut self, context_key: &'a str) -> Self {
        self.context_key = Some(context_key);
        self
    }

    /// The same use, for `operations` rather than for the data-key draw.
    #[must_use]
    pub fn for_operations(mut self, operations: &'a [&'a str]) -> Self {
        self.operations = operations;
        self
    }

    /// The same use, judged for the execution role `role_arn` beside the caller.
    #[must_use]
    pub fn as_role(mut self, role_arn: Option<&'a str>) -> Self {
        self.role_arn = role_arn.filter(|role_arn| !role_arn.trim().is_empty());
        self
    }

    /// The same use, judged for the execution role `role_arn` ALONE: whether the key is
    /// granted to the identity the resource runs as, which is a question about the resource
    /// being written rather than about the caller making the request.
    #[must_use]
    pub fn as_role_alone(mut self, role_arn: &'a str) -> Self {
        self.role_arn = Some(role_arn).filter(|role_arn| !role_arn.trim().is_empty());
        self.judge_caller = false;
        self
    }

    /// The same use, refused NAMING `reported_key_arn` rather than the key judged: what a
    /// caller supplied, and would have to change, for a call that moves a resource from one
    /// key to another.
    #[must_use]
    pub fn reported_as(mut self, reported_key_arn: &'a str) -> Self {
        self.reported_key_arn = Some(reported_key_arn);
        self
    }

    /// The encryption context this use is performed under, keyed as a key policy names each
    /// entry of it — the `kms:EncryptionContext:` prefix before the entry's own name
    /// ([`ENCRYPTION_CONTEXT_KEY_PREFIX`]) — and nothing at all for a use that carries no
    /// entry.
    fn context(&self) -> Option<HashMap<String, String>> {
        self.context_key.map(|key| {
            HashMap::from([(
                format!("{ENCRYPTION_CONTEXT_KEY_PREFIX}{key}"),
                self.resource_arn.to_string(),
            )])
        })
    }
}

/// Whether the authorities in force on the key a POLICY ENGINE is encrypted under refuse THIS
/// caller the decryption a full read of that engine — or of a policy it holds — performs, as
/// the modelled access denial those operations answer with.
///
/// `fenced` is what the engine's key fences ([`super::policy_engine_key_fence`]), read off the
/// stored record and carried out of the store, and `None` for an engine that names no key of
/// the caller's. One function for the four reads of that plane that report what the key wraps,
/// so `GetPolicyEngine`, `GetPolicy`, `UpdatePolicy` and `DeletePolicy` cannot disagree about
/// which caller the key admits.
pub async fn policy_engine_read_denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    fenced: Option<(String, String)>,
) -> Option<AccessDeniedException> {
    let (encryption_key_arn, policy_engine_arn) = fenced?;
    read_denial(
        engine,
        ctx,
        &super::request_region(ctx.parts()),
        &KeyRequest::new(
            super::policy_engine_key_grants::ENCRYPTION_KEY_ARN_MEMBER,
            &encryption_key_arn,
            &policy_engine_arn,
        )
        .with_context(POLICY_ENGINE_ARN_CONTEXT_KEY)
        .for_operations(&[DECRYPT_OPERATION]),
    )
    .await
}

/// The same question for a CONFIGURATION BUNDLE version: whether the key it is wrapped under
/// still admits this caller the decryption reporting its components performs.
///
/// `fenced` is the key the version is wrapped under beside the bundle's own ARN, and `None` for
/// a version wrapped under no key of the caller's. One function for both reads that report a
/// version, so `GetConfigurationBundle` and `GetConfigurationBundleVersion` cannot disagree.
pub async fn configuration_bundle_read_denial<
    Eng: ::std::marker::Send + ::std::marker::Sync + 'static,
>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    fenced: Option<(String, String)>,
) -> Option<AccessDeniedException> {
    let (kms_key_arn, bundle_arn) = fenced?;
    read_denial(
        engine,
        ctx,
        &super::request_region(ctx.parts()),
        &KeyRequest::new(KMS_KEY_ARN_MEMBER, &kms_key_arn, &bundle_arn)
            .with_context(CONFIGURATION_BUNDLE_ARN_CONTEXT_KEY)
            .for_operations(&[DECRYPT_OPERATION]),
    )
    .await
}

/// Whether the authorities in force on the key `request` names refuse THIS caller the
/// operation a READ of the resource's key-wrapped members performs, as the modelled access
/// denial that read answers with.
///
/// The same judgement a write is conditioned on ([`key_refusal`]), narrowed to its
/// authorization half: a read reports material that is already wrapped, so what decides it is
/// whether the caller making THIS read may still have it unwrapped — a caller whose
/// permission on the key has been taken away since the resource was written is refused rather
/// than served data it could not open itself. What the key IS refuses no read: that is the
/// write's question, and the resource is already written.
///
/// A READ of the key service: it asks and judges, and changes nothing there.
pub async fn read_denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    request: &KeyRequest<'_>,
) -> Option<AccessDeniedException> {
    match key_refusal(engine, ctx, request_region, request).await {
        Some(KeyRefusal::AccessDenied(refused)) => Some(refused),
        Some(KeyRefusal::Validation(_)) | None => None,
    }
}

/// Why the key `request` names cannot be used for the resource it names, or `None` where
/// nothing the key service answered withholds it.
///
/// `request_region` is the Region the call was signed for, which is where a key named by an
/// identifier carrying no Region of its own lives; a key named by an ARN is resolved in the
/// Region THAT ARN names.
///
/// Two questions, in the order a caller repairs them: what the key IS (asked of the key
/// service over the in-process hop the framework documents for a handler reaching another
/// emulated service) and who may USE it (the key service's own judgement over the documents
/// in force). See the module docs for what each answer establishes.
///
/// A READ of the key service: it asks and judges, and changes nothing there.
///
/// Call it with NO store of this service held: it awaits, and it takes the key service's own
/// store.
pub async fn key_refusal<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    request: &KeyRequest<'_>,
) -> Option<KeyRefusal> {
    if !::service_common::kms_key::could_name_a_key(request.key_arn) {
        return None;
    }
    let described = match ::service_common::kms_key::described_key(
        ctx,
        request_region,
        request.key_arn,
    )
    .await
    {
        ::service_common::kms_key::KeyAnswer::Described(described) => Some(described),
        // A key the key service answered is not there could never be unwrapped again, so
        // the member naming it fails validation with nothing written.
        ::service_common::kms_key::KeyAnswer::Absent => {
            return Some(KeyRefusal::Validation(key_validation(
                request.member,
                &key_not_found_message(request.key_arn),
            )));
        }
        ::service_common::kms_key::KeyAnswer::Unknown => None,
    };
    if let Some(described) = &described {
        // What the key IS, in the order a caller repairs it: a key of a kind no data key
        // can be drawn from could never carry the resource's material at all, while a key
        // of the right kind in an unusable state is one its owner can enable again.
        if !described.is_symmetric_encryption() {
            return Some(KeyRefusal::Validation(key_validation(
                request.member,
                ONLY_SYMMETRIC_KEYS_SUPPORTED,
            )));
        }
        if described.state_that_admits_no_use().is_some() {
            return Some(KeyRefusal::Validation(key_validation(
                request.member,
                KEY_IN_INVALID_STATE,
            )));
        }
    }
    // The key ARN the key service RESOLVED is the one a refusal names and the one the
    // judgement is taken on, falling back to the identifier the request carried where the
    // key service stated none.
    let key_arn = described
        .as_ref()
        .map_or(request.key_arn, |described| described.key_arn.as_str());
    let key_region = key_endpoint_region(request_region, key_arn)?;
    let denial = use_denial(engine, ctx, key_region, key_arn, request).await?;
    Some(KeyRefusal::AccessDenied(AccessDeniedException {
        message: Some(key_use_denied_message(
            request.reported_key_arn.unwrap_or(key_arn),
            Some(&denial),
        )),
    }))
}

/// The sentence for the first operation this use needs that the KEY'S OWN POLICY does not
/// admit, or `None` where that policy admits every one of them.
///
/// The key's own policy is what decides a use of somebody else's key — "in a key policy, the
/// value of the Resource element is `*`, which means this KMS key" (KMS Developer Guide, *Key
/// policies*) — and it is KMS's document, so it is read from KMS and judged with the tree's
/// one reading of a policy document ([`iam::resource_decision`]).
///
/// Every operation is judged twice, because this service performs it ON SOMEBODY'S BEHALF and
/// the key's owner may write the grant for either side of that:
///
/// * for THIS SERVICE, as the service principal a key policy written for Bedrock AgentCore
///   names ([`AGENTCORE_SERVICE_PRINCIPAL`]);
/// * for the identities the use is made for — the CALLER whose request this is, and the
///   resource's EXECUTION ROLE where it names one, each judged with the ACCOUNT's own
///   spellings beside its own ([`iam::account_principals`], which documents exactly that: a
///   key policy statement naming the account covers each of its principals), because a key
///   policy that grants the key to the account root is what admits an IAM principal of that
///   account to it at all.
///
/// Two readings withhold the use: a statement that DENIES one of the identities the use is
/// made for refuses it outright, whatever the policy grants this service; and a policy that
/// admits NEITHER this service nor any of those identities states no grant the use could rest
/// on. A policy that admits one of them and says nothing about the other grants the use —
/// what it does not state is left to the documents this service does not hold.
///
/// Every decision carries `kms:ViaService` naming this service's path to the key and the
/// encryption-context entry the use is performed under, so a statement conditioned on either —
/// a key confined to one service's path, or fenced to another resource — is decided against
/// what this use really carries.
///
/// `None` for everything that establishes nothing: an answer that is not KMS stating this
/// key's policy — an emulator with no KMS to ask, a policy this emulator could not read (see
/// the module docs).
async fn use_denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    key_region: &str,
    key_arn: &str,
    request: &KeyRequest<'_>,
) -> Option<String> {
    let policy = key_policy(ctx, key_region, key_arn).await?;
    // The principal the decision is about is resolved through the key service's own reading
    // of the credential this request presented, so one caller is spelled the same way here as
    // in a decision that service takes itself.
    let caller_arn = kms_state::authorization::caller(engine, ctx).arn;
    let context: Vec<(String, String)> = request
        .context()
        .into_iter()
        .flatten()
        .chain([
            (VIA_SERVICE_KEY.to_string(), via_service(key_region)),
            (
                SOURCE_ARN_KEY.to_string(),
                request.resource_arn.to_string(),
            ),
        ])
        .collect();
    // What this use states a value for: the two keys every use carries, and the
    // encryption-context entry THIS resource family's operations carry. Everything else stays
    // undecided, fail-closed (see [`PUBLISHED_CONDITION_KEYS`]).
    let published: Vec<&str> = PUBLISHED_CONDITION_KEYS
        .iter()
        .copied()
        .chain(
            context
                .iter()
                .map(|(key, _)| key.as_str())
                .filter(|key| key.starts_with(ENCRYPTION_CONTEXT_KEY_PREFIX)),
        )
        .collect();
    let made_for: Vec<&str> = request
        .judge_caller
        .then_some(caller_arn.as_str())
        .into_iter()
        .chain(request.role_arn)
        .collect();
    let decide = |principals: &[String], action: &str| {
        let asked = iam::Request::new(action, key_arn, principals)
            .with_context(&context)
            .with_published_keys(&published);
        iam::resource_decision(&policy, &asked)
    };
    request.operations.iter().find_map(|operation| {
        let action = iam::iam_action(KMS_ACTION_NAMESPACE, operation);
        let mut admitted = decide(
            &[AGENTCORE_SERVICE_PRINCIPAL.to_string()],
            &action,
        ) == Decision::Allowed;
        for identity in &made_for {
            let mut principals = vec![(*identity).to_string()];
            principals.extend(iam::account_principals(identity));
            match decide(&principals, &action) {
                // A statement that denies one of the identities the use is made for refuses
                // it, whatever else the policy grants — and names the document that refused
                // it, which is the key's own policy
                // ([`iam::RESOURCE_POLICY_EXPLICIT_DENY`]).
                Decision::Denied => {
                    return Some(format!(
                        "{} {}",
                        iam::not_authorized_to_perform(identity, &action, key_arn),
                        iam::RESOURCE_POLICY_EXPLICIT_DENY
                    ))
                }
                Decision::Allowed => admitted = true,
                Decision::NotStated => {}
            }
        }
        (!admitted).then(|| {
            iam::not_authorized_by_resource_policy(
                made_for.first().copied().unwrap_or_default(),
                &action,
                key_arn,
            )
        })
    })
}

/// The key policy KMS holds for `key_arn`, or `None` when KMS stated none.
///
/// The identifier is resolved over the tree's one reading of a caller-supplied key identifier
/// ([`service_common::kms_key::endpoint_holding`]), so this question reaches the same
/// endpoint in the same Region as every other one put to KMS about a key a request named.
///
/// Public because it is the ONE reading of a key policy in this crate: the payment-manager
/// fence asks the same question of the same key ([`super::payment_manager_key_access`]), and
/// two readings of one document could answer differently.
pub async fn key_policy(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    key_region: &str,
    key_arn: &str,
) -> Option<String> {
    let client = ::service_common::kms_key::endpoint_holding(ctx, key_region, key_arn)?;
    match client.get_key_policy().key_id(key_arn).send().await {
        Ok(answer) => answer.policy().map(str::to_string),
        // Not KMS reporting a policy, so nothing is established about the key and nothing is
        // refused. Worth a debug line, because a deployment with no KMS to ask is one where
        // this gate does not run; the value is rendered in its escaped `Debug` form, so a key
        // ARN carrying a newline cannot forge a log line.
        Err(error) => {
            ::tracing::debug!(
                kms_key = ?key_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "KMS did not state a key policy for the key this request names, so the use of \
                 it is not judged against one"
            );
            None
        }
    }
}

/// The Region of the key-service endpoint holding the key `identifier` names: the Region
/// its own ARN names, because that is the endpoint holding it, and the Region the request
/// was signed for for an identifier that carries none.
///
/// `None` where there is no endpoint of this emulator to ask — a key of another account,
/// which is not this emulator's to hold, and a Region that is no Region LABEL, which would
/// name an authority the caller chose. The same reading [`service_common::kms_key`]'s own
/// lookup makes of an identifier.
#[must_use]
pub fn key_endpoint_region<'value>(
    request_region: &'value str,
    identifier: &'value str,
) -> Option<&'value str> {
    let parsed = ::service_common::arn::parse(identifier);
    if parsed.is_some_and(|arn| {
        !arn.account.is_empty() && arn.account != ::engine::emulator_account_id()
    }) {
        return None;
    }
    parsed
        .and_then(|arn| ::service_common::arn::region_label(arn.region))
        .or_else(|| ::service_common::arn::region_label(request_region))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the value of `kms:ViaService` for a cryptographic operation this service
    /// performs on a caller's behalf is this service's own regional endpoint name, in the
    /// Region the key lives in. The rows differ along that Region.
    #[test]
    fn a_use_on_a_callers_behalf_arrives_through_this_services_endpoint() {
        for (case, region, expected) in [
            (
                "the signing region",
                "us-west-2",
                "bedrock-agentcore.us-west-2.amazonaws.com",
            ),
            (
                "another region",
                "eu-central-1",
                "bedrock-agentcore.eu-central-1.amazonaws.com",
            ),
            (
                "a region of another partition",
                "cn-north-1",
                "bedrock-agentcore.cn-north-1.amazonaws.com",
            ),
        ] {
            let stated = via_service(region);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: a use of a key is judged under exactly one encryption-context entry — the
    /// resource the use is for, under the context key its own resource kind carries — and
    /// under none at all where the resource family carries none.
    ///
    /// The rows differ along what the rule generalises over: whether a context key is
    /// named at all, which resource family's entry it is, and which resource the use is for.
    /// Each row names the CONSTANT the handlers pass, so what is pinned here is the value
    /// that really reaches the key service.
    #[test]
    fn a_use_names_the_resource_it_is_performed_for() {
        let bundle = "arn:aws:bedrock-agentcore:us-west-2:000000000000:configuration-bundle/b-0123456789";
        let engine_arn = "arn:aws:bedrock-agentcore:us-west-2:000000000000:policy-engine/e-0123456789";
        let evaluator = "arn:aws:bedrock-agentcore:us-west-2:000000000000:evaluator/v-0123456789";
        let rows: Vec<(&str, Option<&str>, &str)> = vec![
            (
                "a configuration bundle",
                Some(CONFIGURATION_BUNDLE_ARN_CONTEXT_KEY),
                bundle,
            ),
            (
                "a policy engine",
                Some(POLICY_ENGINE_ARN_CONTEXT_KEY),
                engine_arn,
            ),
            ("an evaluator", Some(EVALUATOR_ARN_CONTEXT_KEY), evaluator),
            ("a resource family with no context", None, bundle),
        ];
        for (case, context_key, resource_arn) in rows {
            let mut request = KeyRequest::new("kmsKeyArn", "alias/key", resource_arn);
            if let Some(context_key) = context_key {
                request = request.with_context(context_key);
            }
            let context = request.context();
            let carried = context
                .as_ref()
                .and_then(|context| {
                    context_key
                        .and_then(|key| context.get(&format!("{ENCRYPTION_CONTEXT_KEY_PREFIX}{key}")))
                })
                .map(String::as_str);
            let expected = context_key.map(|_| resource_arn);
            assert_eq!(
                carried, expected,
                "case {case:?}: expected {expected:?}, got {carried:?}"
            );
            assert_eq!(
                context.map_or(0, |context| context.len()),
                usize::from(context_key.is_some()),
                "case {case:?}: a use carries one entry per context key it names"
            );
        }
    }

    /// RULE: the sentence a caller is told for a key no authority reaches names the key and
    /// then relays the key service's own sentence, and states this service's half alone
    /// where the key service worded none.
    ///
    /// The rows differ along what the key service stated: a principal denial, an explicit
    /// deny, nothing at all, and whitespace that states nothing.
    #[test]
    fn a_denied_use_relays_what_the_key_service_stated() {
        let key_arn =
            "arn:aws:kms:us-west-2:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab";
        let head = format!("The caller does not have permission to use the KMS key: {key_arn}.");
        let rows: Vec<(&str, Option<&str>, String)> = vec![
            (
                "a principal the key policy does not reach",
                Some("User: arn:aws:iam::000000000000:user/operator is not authorized to perform: kms:GenerateDataKey on resource: *"),
                format!(
                    "{head} User: arn:aws:iam::000000000000:user/operator is not authorized to \
                     perform: kms:GenerateDataKey on resource: *"
                ),
            ),
            (
                "an explicit deny",
                Some("User: arn:aws:iam::000000000000:root is not authorized to perform: kms:Decrypt on resource: * with an explicit deny in a resource-based policy"),
                format!(
                    "{head} User: arn:aws:iam::000000000000:root is not authorized to perform: \
                     kms:Decrypt on resource: * with an explicit deny in a resource-based policy"
                ),
            ),
            ("no sentence at all", None, head.clone()),
            ("a sentence of whitespace", Some("   "), head.clone()),
        ];
        for (case, stated, expected) in rows {
            let message = key_use_denied_message(key_arn, stated);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
            let (before, _) = message
                .split_once(" User: ")
                .unwrap_or((message.as_str(), ""));
            assert_eq!(
                before, head,
                "case {case:?}: expected the fixed head {head:?}, got {before:?}"
            );
        }
    }
}
