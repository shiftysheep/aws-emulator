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

/// How this gate states a key that is not a SYMMETRIC ENCRYPTION key, for every resource
/// family that words no sentence of its own ([`default_key_refusal`]).
///
/// The whole text is FIXED for the class — it names neither the key nor the kind of key it
/// is — so one sentence answers every key no data key can be drawn from.
pub const ONLY_SYMMETRIC_KEYS_SUPPORTED: &str = "Only symmetric KMS keys are supported";

/// How this gate states a key the key service holds in a state that admits no cryptographic
/// operation — a key its owner disabled, one whose deletion is scheduled, one still being
/// created.
///
/// Fixed for the class in the same way: WHICH state the key is in is the key service's to
/// report, and this sentence says only that the key is in one no operation can be performed
/// under.
pub const KEY_IN_INVALID_STATE: &str = "The specified KMS key is in an invalid state";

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

/// What the key service ANSWERED about the key a request named that withholds the use: the
/// FACT itself, never a sentence about it.
///
/// Each operation that takes a key words its own class and its own sentence for these facts —
/// this gate's own wording for the families that state none ([`default_key_refusal`]), and the
/// per-family wordings beside it ([`super::key_refusal_wording`]) — so what a caller is told is
/// what actually failed rather than one sentence standing in for every way a key can fail.
#[derive(Debug, Clone)]
pub enum KeyFault {
    /// The key service answered that this account and Region hold no key the identifier
    /// resolves to.
    Absent,
    /// No data key can be drawn from the key: its `KeyUsage` is another operation's, or its
    /// material is a key PAIR. Carries what the key service stated about it, because a
    /// sentence about the KIND of key names one of those two facts.
    WrongKind(::service_common::kms_key::DescribedKey),
    /// The key service holds the key in a `KeyState` that admits no cryptographic use, so
    /// nothing could be wrapped under it right now. Carries what it stated, that state
    /// included.
    UnusableState(::service_common::kms_key::DescribedKey),
    /// No authority in force reaches the key for this use, as the key service's own sentence
    /// states it — the sentence naming the principal it refused and the action it refused.
    UseDenied(String),
}

/// Why the key ONE request named cannot be used for the resource it named: the member that
/// carried it, the key a refusal names, and the fact that withholds it.
#[derive(Debug, Clone)]
pub struct RefusedKey {
    /// The member the request carried the key identifier in, which a validation refusal
    /// blames.
    pub member: String,
    /// The key a refusal NAMES: the ARN the key service resolved — the key the caller asked
    /// for however the identifier named it — or the key the call is reported as being about
    /// ([`KeyRequest::reported_as`]).
    pub key_arn: String,
    /// What the key service answered that withholds the use.
    pub fault: KeyFault,
}

impl RefusedKey {
    /// The `KeyState` the key service reported, for a fault that IS that state, and `None`
    /// for every other fault.
    #[must_use]
    pub fn unusable_key_state(&self) -> Option<&str> {
        match &self.fault {
            KeyFault::UnusableState(described) => described.state_that_admits_no_use(),
            KeyFault::Absent | KeyFault::WrongKind(_) | KeyFault::UseDenied(_) => None,
        }
    }

    /// The `KeySpec` the key service reported, for a fault about the KIND of key — and `None`
    /// where the fault is another one, or where the key service stated no spec, there being
    /// no spec of the key's to name then.
    #[must_use]
    pub fn wrong_key_spec(&self) -> Option<&str> {
        match &self.fault {
            KeyFault::WrongKind(described) => described.key_spec.as_deref(),
            KeyFault::Absent | KeyFault::UnusableState(_) | KeyFault::UseDenied(_) => None,
        }
    }
}

/// The sentence the KEY SERVICE itself states for a fault that is its OWN refusal of the
/// cryptographic operation this use performs — a key of a kind no data key is drawn from, and
/// a key in a state that admits no use — and `None` for a fault it words no such sentence for:
/// a key it does not hold, and an authority that does not reach one.
///
/// Both sentences are the key service's own, in the order its data-key operation decides them:
/// a `KeyUsage` that is another operation's ([`service_common::kms_key::key_usage_sentence`]),
/// then its fixed text for a key whose material is a key pair
/// ([`kms_state::NOT_SYMMETRIC_ENCRYPTION_MESSAGE`]); and the state sentence it words a key
/// state with ([`service_common::kms_key::key_state_sentence`]). An operation whose refusal
/// carries the key service's REASON rather than a sentence of its own relays this.
#[must_use]
pub fn kms_stated_reason(refused: &RefusedKey) -> Option<String> {
    match &refused.fault {
        KeyFault::WrongKind(described) => Some(
            match described
                .key_usage
                .as_deref()
                .filter(|usage| *usage != kms_state::KEY_USAGE_ENCRYPT_DECRYPT)
            {
                Some(key_usage) => ::service_common::kms_key::key_usage_sentence(
                    &refused.key_arn,
                    key_usage,
                    GENERATE_DATA_KEY_OPERATION,
                ),
                None => kms_state::NOT_SYMMETRIC_ENCRYPTION_MESSAGE.to_string(),
            },
        ),
        KeyFault::UnusableState(described) => described.state_that_admits_no_use().map(|state| {
            ::service_common::kms_key::key_state_sentence(&refused.key_arn, state)
        }),
        KeyFault::Absent | KeyFault::UseDenied(_) => None,
    }
}

/// The class and the sentence THIS gate words a key fault with, for every resource family
/// whose own refusal states no wording of its own: what the key IS fails the member that
/// carried it, and an authority that does not reach the key is the access denial carrying this
/// service's head and the key service's sentence after it.
#[must_use]
pub fn default_key_refusal(refused: &RefusedKey) -> KeyRefusal {
    match &refused.fault {
        KeyFault::Absent => KeyRefusal::Validation(key_validation(
            &refused.member,
            &key_not_found_message(&refused.key_arn),
        )),
        KeyFault::WrongKind(_) => KeyRefusal::Validation(key_validation(
            &refused.member,
            ONLY_SYMMETRIC_KEYS_SUPPORTED,
        )),
        KeyFault::UnusableState(_) => {
            KeyRefusal::Validation(key_validation(&refused.member, KEY_IN_INVALID_STATE))
        }
        KeyFault::UseDenied(stated) => KeyRefusal::AccessDenied(AccessDeniedException {
            message: Some(key_use_denied_message(&refused.key_arn, Some(stated))),
        }),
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

/// How this service states a key the EXECUTION ROLE a resource runs as may not use: which
/// permissions the role is missing, and on which key its policy has to grant them.
///
/// This is a different question from the caller's own ([`key_use_denied_message`]): what
/// failed is a property of the resource the request asks to be WRITTEN — the role it would
/// run as cannot draw or unwrap the data keys its material is wrapped under — so the
/// sentence names the member that carries that role and the remedy, its own policy, rather
/// than relaying which principal the key service refused. The text is fixed for the class
/// and the key is the caller's own value, taken from the request.
#[must_use]
pub fn role_key_permission_message(key_arn: &str) -> String {
    format!(
        "The roleArn does not have kms:GenerateDataKey/kms:Decrypt permission on the KMS key. \
         Ensure the role's policy grants these actions on {key_arn}"
    )
}

// The member a payment manager names the execution role it runs as is the one spelling of
// it this service already states (`super::ROLE_ARN_MEMBER`), which
// [`role_key_permission_message`] blames and a refusal reports in its `fieldList`.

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
///
/// The policy plane of AgentCore carries its own entry name for the engine an operation is
/// performed for, which is the entry a grant this service takes on such a key is constrained
/// to and the one a key policy fences the key to one engine with
/// ([`super::policy_engine_key_grants`]).
pub const POLICY_ENGINE_ARN_CONTEXT_KEY: &str = "aws:bedrock-agentcore-policy:policy-engine-arn";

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

    /// The encryption context this use is performed under: one entry naming the resource
    /// the use is for, under the entry name its own resource kind carries, and nothing at
    /// all for a use that carries no entry.
    ///
    /// The entries are the ones the cryptographic operation itself carries, unprefixed —
    /// the key service names each of them under its own `kms:EncryptionContext:` condition
    /// key when it decides a statement over one, so the prefix belongs there and not here.
    fn context(&self) -> Option<HashMap<String, String>> {
        self.context_key.map(|key| {
            HashMap::from([(key.to_string(), self.resource_arn.to_string())])
        })
    }
}

/// The question for a CONFIGURATION BUNDLE version: whether the key it is wrapped under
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

/// Why the key `request` names cannot be used for the resource it names, as THIS gate's own
/// wording states it — or `None` where nothing the key service answered withholds it.
///
/// The judgement is [`key_fault`]'s; what this adds is the class and the sentence
/// [`default_key_refusal`] words those facts with, which is what a resource family that states
/// no wording of its own answers with.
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
    Some(default_key_refusal(
        &key_fault(engine, ctx, request_region, request).await?,
    ))
}

/// What the key service ANSWERED about the key `request` names that withholds the use, or
/// `None` where nothing it answered withholds it.
///
/// The FACTS, so the operation that took the key words its own class and its own sentence for
/// them ([`default_key_refusal`] and [`super::key_refusal_wording`]); `key_refusal` is this
/// same judgement under this gate's own wording.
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
pub async fn key_fault<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    request: &KeyRequest<'_>,
) -> Option<RefusedKey> {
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
        // the member naming it fails the request, naming the identifier the request itself
        // carried: there is no resolved ARN of such a key to name.
        ::service_common::kms_key::KeyAnswer::Absent => {
            return Some(RefusedKey {
                member: request.member.to_string(),
                key_arn: request.key_arn.to_string(),
                fault: KeyFault::Absent,
            });
        }
        ::service_common::kms_key::KeyAnswer::Unknown => None,
    };
    // The key a refusal names is the one the key service RESOLVED — the key the caller asked
    // for however the identifier named it — unless the call is reported as being about
    // another one ([`KeyRequest::reported_as`]).
    let refused = |key_arn: &str, fault| RefusedKey {
        member: request.member.to_string(),
        key_arn: request.reported_key_arn.unwrap_or(key_arn).to_string(),
        fault,
    };
    if let Some(described) = &described {
        // What the key IS, in the order a caller repairs it: a key of a kind no data key
        // can be drawn from could never carry the resource's material at all, while a key
        // of the right kind in an unusable state is one its owner can enable again.
        if !described.is_symmetric_encryption() {
            return Some(refused(
                &described.key_arn,
                KeyFault::WrongKind(described.clone()),
            ));
        }
        if described.state_that_admits_no_use().is_some() {
            return Some(refused(
                &described.key_arn,
                KeyFault::UnusableState(described.clone()),
            ));
        }
    }
    // The key ARN the key service RESOLVED is the one the judgement is taken on, falling back
    // to the identifier the request carried where the key service stated none.
    let key_arn = described
        .as_ref()
        .map_or(request.key_arn, |described| described.key_arn.as_str());
    let key_region = key_endpoint_region(request_region, key_arn)?;
    let denial = use_denial(engine, ctx, key_region, key_arn, request)?;
    Some(refused(key_arn, KeyFault::UseDenied(denial)))
}

/// The sentence for the first operation this use needs that the authorities in force on the
/// key do not admit any of the identities the use is made for, or `None` where they admit
/// every one of them.
///
/// The judgement is the KEY SERVICE'S OWN
/// ([`kms_state::authorization::authorize_use`]), taken over the documents that decide it
/// where those documents live — the key's own policy, the grants on the key, and the
/// identity-based policies in force on the principal — so a use of a key through this
/// service is admitted exactly where the same use asked of the key service directly would
/// be. A principal that holds `kms:Decrypt` alone is therefore refused the data-key draw a
/// create performs, which no reading of the key's policy on its own can establish.
///
/// Each operation is asked for every identity the use is made for, and the FIRST refusal is
/// the one reported:
///
/// * the CALLER whose request this is, unless the use is judged for the execution role alone
///   ([`KeyRequest::as_role_alone`]);
/// * the resource's EXECUTION ROLE where it names one, judged only where this account really
///   holds that role ([`kms_state::authorization::account_holds_principal`]) — a role no IAM
///   record of this account describes carries no document this emulator could read, so
///   nothing about its own authority is established and nothing is refused on it.
///
/// Every decision is taken as a use this service performs ON THE IDENTITY'S BEHALF, so
/// `kms:ViaService` names this service's path to the key ([`via_service`]), and under the
/// encryption context the operation carries ([`KeyRequest::context`]) — a statement
/// conditioned on either, a key confined to one service's path or one fenced to another
/// resource, is decided against what this use really carries.
///
/// `None` for everything that establishes nothing: an emulator with no key service to ask, an
/// identifier that endpoint holds no key for, and a key AWS MANAGES, whose policy AWS writes
/// for the service that uses it (see the module docs).
///
/// A READ of both stores: it asks and judges, and changes nothing in either. The principals
/// are resolved BEFORE the key service's store is locked, because resolving one reads the
/// token service's and IAM's own stores.
fn use_denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    key_region: &str,
    key_arn: &str,
    request: &KeyRequest<'_>,
) -> Option<String> {
    let keys = kms_state::service_state(engine)?;
    let mut judged: Vec<kms_state::authorization::Caller> = Vec::new();
    if request.judge_caller {
        judged.push(kms_state::authorization::caller(engine, ctx));
    }
    if let Some(role_arn) = request
        .role_arn
        .filter(|role_arn| kms_state::authorization::account_holds_principal(engine, role_arn))
    {
        judged.push(kms_state::authorization::role_caller(engine, role_arn));
    }
    if judged.is_empty() {
        return None;
    }
    let context = request.context();
    let through_this_service = via_service(key_region);
    let store = keys.lock();
    let kms_state::KeyRef::Found(key) = store.resolve(key_region, key_arn) else {
        return None;
    };
    if key.key_manager != kms_state::KEY_MANAGER_CUSTOMER {
        return None;
    }
    request.operations.iter().find_map(|operation| {
        judged.iter().find_map(|identity| {
            kms_state::authorization::authorize_use(
                identity,
                &store,
                key_region,
                key,
                kms_state::authorization::RequestedUse::through_service(
                    operation,
                    &through_this_service,
                ),
                context.as_ref(),
                None,
            )
            .err()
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
    /// resource the use is for, under the entry name its own resource kind carries — and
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
                .and_then(|context| context_key.and_then(|key| context.get(key)))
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
