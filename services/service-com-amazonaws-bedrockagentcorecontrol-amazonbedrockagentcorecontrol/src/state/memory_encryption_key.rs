// SPDX-License-Identifier: CC0-1.0

//! The CUSTOMER MANAGED KEY a memory's data is encrypted under: whether AWS KMS would let
//! this service encrypt anything under the key a create names, and the authorization the
//! memory holds on that key.
//!
//! # The rule this module implements
//!
//! `encryptionKeyArn` is "the Amazon Resource Name (ARN) of the KMS key used to encrypt the
//! memory data"
//! (`smithy_query(query="doc",shape="CreateMemoryInput",member="encryptionKeyArn")`), so a
//! memory created under one is a resource this service ENVELOPE ENCRYPTS: it draws a data key
//! from that key for what is written into the memory and decrypts that data key to read it
//! back. Two things follow, and the member's `@pattern` answers neither — it says only that a
//! value is shaped like an ARN:
//!
//! * the key has to be one those operations can be performed WITH. Only a symmetric encryption
//!   key answers `GenerateDataKey` at all — an asymmetric key's material is a key PAIR and a
//!   MAC key authenticates rather than encrypts — and only a key whose `KeyState` admits
//!   cryptographic use answers anything right now. Both facts are KMS's
//!   ([`::service_common::kms_key`], the tree's one reading of a caller-supplied key
//!   identifier), so a create that names such a key is REFUSED with the operation's modelled
//!   validation error and nothing is written: a memory reported as created under a key its own
//!   writes could never use is a memory every later write would fail against. The refusal states
//!   what the create could not DO rather than which of the two facts stopped it
//!   ([`key_grant_missing`]): this family resolves the key by TAKING the grant below on it, so
//!   every key it cannot take that grant on is refused in the one sentence, naming the key the
//!   request carried and the permission an operator grants to repair it.
//! * this service has to be AUTHORIZED on it, and not on its own say-so: the authorization has
//!   to be one AWS KMS itself holds. So a create that names a customer managed key TAKES a
//!   grant on it before the memory exists ([`take`]) — for the Regional service principal this
//!   service's own calls on a key are made as ([`via_service`]), limited to the data-key
//!   operations that encryption needs ([`GRANT_OPERATIONS`]) and confined to the ONE memory it
//!   was taken for (`GrantConstraints$SourceArn`, "the ARN of an Amazon Web Services resource
//!   on behalf of which the request is made", whose constraint "ensures that the principal can
//!   use the KMS key only when the request is made on behalf of the specified resource"), under
//!   a name whose trailing component is that memory's own id ([`grant_name`]), so the key's
//!   grants can be attributed to the memories holding them and a retried create asks for the
//!   grant it already holds. A
//!   key KMS will not let this service take that grant on is a key the memory cannot be
//!   encrypted under, so that create is refused and nothing is written. `kms:ListGrants` on the
//!   key is then the record of what authorization this service holds on it, which is what a key
//!   owner audits, and deleting the memory RETIRES the grant again ([`retire`]), because an
//!   authorization outlives nothing it was taken for.
//!
//! # How KMS is reached
//!
//! The way every emulated service reaches another: the AWS SDK driven over the framework's
//! in-process callback ([`smithy_server_runtime::OperationContext::callback`]), through the
//! tree's one construction of that client (`service_common::kms_key`). No socket is opened, no
//! name is resolved and nothing outside this process is reachable. Every call is made with NO
//! store of this service held.
//!
//! The grant is taken ON THE CALLER'S BEHALF, so it arrives at KMS in a forward access session
//! ([`::service_common::forward_access_sessions`]): KMS decides it for the principal whose own
//! request this service is serving, with `kms:ViaService` answering this service's Regional
//! endpoint — the two things a key policy written for an AgentCore resource is scoped by.
//! RETIRING one is not made for the caller: the grant names this service as its retiring
//! principal, so withdrawing it is this service's own act, with its own credentials.
//!
//! # What an answer from KMS establishes
//!
//! Only KMS ANSWERING about the key refuses a create, and only about the two things this rule is:
//! the state the key is in and the kind of key it is. A key KMS says is NOT THERE is its own
//! definite negative — it is simply not this rule's subject, and whether a create naming a key
//! this account does not hold is refused belongs to the member's existence check rather than to
//! its usability. A key of another account, an emulator assembled with no KMS to ask, a fault and
//! an answer nothing can be read from establish nothing at all, so they refuse nothing and leave
//! the create exactly where it stood: a refusal of this service is grounded in what the owning
//! service said, never assumed.

use super::*;

/// The member a create names the key in, as a refusal of the value it carried names it.
pub const ENCRYPTION_KEY_ARN_MEMBER: &str = "encryptionKeyArn";

/// The value of the `kms:ViaService` condition key for a KMS call this service makes on a
/// caller's behalf, and the principal a grant written for this service names: this service's own
/// REGIONAL endpoint name (`smithy_query(query="service_info")`: `sigv4Name`
/// `bedrock-agentcore`).
///
/// An AWS service principal is `<service>.amazonaws.com`, and the regional form
/// `<service>.<region>.amazonaws.com` names the service in ONE Region — which is the Region the
/// grant belongs to, since the memory and the key it is encrypted under both answer at that
/// Region's endpoint, and it is what a key policy confining a key to AgentCore's use of it on a
/// caller's behalf names.
#[must_use]
pub fn via_service(region: &str) -> String {
    format!("bedrock-agentcore.{region}.amazonaws.com")
}

/// The KMS operations the grant a memory holds on its key permits, as the key's own grant list
/// reports them.
///
/// Exactly what encrypting the memory's data needs and no more: this service asks the key for a
/// data key for what the memory stores and decrypts that data key to read it back, which is
/// envelope encryption and the whole of a grant "that allows Amazon Web Services principals to
/// use KMS keys in cryptographic operations". No management operation is in it — a grant taken
/// to encrypt one resource has no reason to carry one.
pub const GRANT_OPERATIONS: [&str; 2] = ["GenerateDataKey", "Decrypt"];

/// The error code KMS answers an operation no authority in force reaches for.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The error classes KMS answers an operation refused for the KEY'S OWN STATE under: a key whose
/// use its owner turned off, and a key whose state admits no cryptographic operation at all.
const INVALID_STATE_CODES: [&str; 2] = ["DisabledException", "KMSInvalidStateException"];

/// Why a create naming a key the memory cannot be encrypted under failed, as the MEMORY family
/// states it: the grant that create had to take on the key was not to be had.
///
/// ONE sentence for every such key, because taking the grant is HOW this family resolves the key
/// a create names (see the module docs): whatever KMS answered — a key no data key is drawn
/// from, a key in a state that admits no cryptographic use — what the create could not do is
/// take `kms:CreateGrant` on it, and that is what the caller is told, so a client matching on the
/// refusal has one string to match and one remedy to act on. The only variable part is the key
/// the REQUEST named, carried verbatim: it is the caller's own value, and the key an operator
/// has to repair.
#[must_use]
pub fn key_grant_missing(requested_key_arn: &str) -> String {
    format!(
        "Provided encryption key {requested_key_arn} is missing required \
         {KMS_CREATE_GRANT_ACTION} permission."
    )
}

/// The KMS action a memory's authorization on its key is TAKEN with, spelled as a key policy or
/// an identity policy names it — the permission a refusal above points an operator at.
const KMS_CREATE_GRANT_ACTION: &str = "kms:CreateGrant";

/// The prefix the grant a memory holds on its key is NAMED under, which the memory's own id
/// follows ([`grant_name`]).
///
/// `GrantName`'s own `^[a-zA-Z0-9:/_-]+$`
/// (`smithy_query(query="shape",shape="CreateGrantRequest",member="Name",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`)
/// admits it, as it admits every `MemoryId`.
const MEMORY_GRANT_NAME_PREFIX: &str = "bedrock-agentcore-memory";

/// The `Name` the grant a memory holds on its key is minted under: this service's memory family,
/// then the memory's OWN id as its trailing component.
///
/// A grant on a key is attributed to the resource that holds it by its name — `kms:ListGrants`
/// is what a key's owner audits, and a key shared by many memories carries one grant each — so
/// the name ENDS in the id `CreateMemory` answered with: a reader splits it off to map a grant
/// back to its memory, and a per-memory retirement is targeted by it. It is also what makes a
/// retried create ask for the grant it already holds rather than a second one
/// ([`GrantFor::name`]).
#[must_use]
pub fn grant_name(memory_id: &str) -> String {
    format!("{MEMORY_GRANT_NAME_PREFIX}-{memory_id}")
}

/// The encryption-context entry a cryptographic operation for a MEMORY carries: the ARN of the
/// memory whose data the key seals.
///
/// It is what a key policy — and the grant's own `EncryptionContextSubset` constraint, "allow
/// the permissions in the grant only when the encryption context in the request … includes
/// (EncryptionContextSubset) the encryption context specified in the constraint"
/// (`smithy_query(query="doc",shape="CreateGrantRequest",member="Constraints",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`)
/// — confines a key to ONE memory with. The entry's key is this service's own, named for the
/// resource it carries, as the entries its data plane's jobs carry are.
pub const MEMORY_ARN_CONTEXT_KEY: &str = "aws:bedrock-agentcore:memoryArn";

/// What ONE resource's grant on a customer managed key is taken FOR: the name it is minted
/// under, the resource it is confined to, the encryption-context entry the operations under it
/// carry that resource in, and the principal it is issued to.
///
/// The four travel together because they are what differs between two resources of this control
/// plane holding a grant on a key of their own — a memory and a policy engine — while the call
/// that takes it, the constraints it is taken under and the reading of what KMS answered are
/// the same for both ([`take`]).
#[derive(Debug, Clone, Copy)]
pub struct GrantFor<'a> {
    /// The `Name` the grant is minted under, so a retried create of the same resource asks for
    /// the grant it already holds rather than a second one.
    pub name: &'a str,
    /// The ARN of the resource the grant is confined to (`GrantConstraints$SourceArn`), which
    /// is also the value its encryption-context constraint carries.
    pub resource_arn: &'a str,
    /// The encryption-context entry the cryptographic operations for that resource carry it in.
    pub context_key: &'a str,
    /// The principal the grant is ISSUED to and which retires it, and `None` for a grant issued
    /// to this service's own regional endpoint name at the key's Region ([`via_service`]) —
    /// which a caller that cannot know that Region in advance leaves to the call.
    pub grantee_service_principal: Option<&'a str>,
    /// The KMS operations the grant permits: what the resource's own use of the key needs and
    /// no more, which differs by resource family — a memory's data is wrapped and unwrapped
    /// ([`GRANT_OPERATIONS`]), while a policy engine's holder of the key also reads the key
    /// and re-encrypts under it
    /// ([`super::policy_engine_key_grants::POLICY_ENGINE_GRANT_OPERATIONS`]).
    pub operations: &'a [&'a str],
}

/// One grant a memory holds on the customer managed key its data is encrypted under.
///
/// Both members are what KMS answered: the key's own ARN as `kms:DescribeKey` reports it
/// (`KeyMetadata$Arn`) and the `GrantId` `kms:CreateGrant` minted. They are kept together
/// because retiring the grant names both — "to identify the grant to retire, use a grant token,
/// or both the grant ID and a key identifier of the KMS key" — and a grant token is a
/// credential, so none is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryKeyGrant {
    /// The ARN of the key the grant is on, as KMS reports the key.
    pub key_arn: String,
    /// The `GrantId` KMS minted for the grant.
    pub grant_id: String,
}

/// Why a memory could not be encrypted under the key a create named, as AWS KMS answered it:
/// the error class and the sentence it worded, relayed verbatim.
///
/// The two travel together because WHICH modelled error words the refusal is this service's —
/// a caller whose own permissions do not reach the key is an authorization refusal, everything
/// else KMS said about the key fails the request's own value — while the sentence is KMS's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyGrantRefusal {
    /// The error class KMS answered under (`AccessDeniedException`,
    /// `KMSInvalidStateException`, `DisabledException`).
    pub code: String,
    /// The sentence KMS worded, relayed verbatim.
    pub stated: String,
}

impl KeyGrantRefusal {
    /// Whether KMS answered that no authority in force reaches the key for this caller, which
    /// is an authorization answer rather than a report about the key itself.
    #[must_use]
    pub fn unauthorized(&self) -> bool {
        self.code == ACCESS_DENIED_CODE
    }

    /// What a resource family that relays KMS's own answer states for it, where that answer is
    /// NOT an authorization one: the fixed sentence of the class when KMS answered about the
    /// key's own STATE ([`super::KEY_IN_INVALID_STATE`]), and KMS's own sentence for every other
    /// answer about the key, there being no class of this service's to word it.
    ///
    /// The MEMORY family words none of these: it states what the create could not do
    /// ([`key_grant_missing`]) whatever KMS answered about the key.
    #[must_use]
    pub fn stated_message(&self) -> &str {
        if INVALID_STATE_CODES.contains(&self.code.as_str()) {
            KEY_IN_INVALID_STATE
        } else {
            &self.stated
        }
    }
}

/// The modelled validation error a create naming a key memory data cannot be encrypted under is
/// refused with: the grant this family could not take on the key the request named
/// ([`key_grant_missing`]), inside the envelope every validation refusal of the memory family
/// opens with the operation that asked ([`super::memory_validation_failed`]).
///
/// `operation` is the operation the caller asked for, and `requested_key_arn` the value its
/// `encryptionKeyArn` carried, verbatim.
///
/// `reason` is [`VALIDATION_REASON_FIELD_VALIDATION_FAILED`] — a member of the request names a
/// key that cannot serve it — and the member that failed is reported in the `fieldList` the
/// shape declares for exactly that.
#[must_use]
pub fn memory_key_rejected(operation: &str, requested_key_arn: &str) -> ValidationException {
    let why = key_grant_missing(requested_key_arn);
    ValidationException {
        field_list: Some(vec![ValidationExceptionField {
            name: ENCRYPTION_KEY_ARN_MEMBER.to_string(),
            message: why.clone(),
        }]),
        ..super::memory_validation_failed(operation, &why)
    }
}

/// Whether the key KMS DESCRIBED is one a memory's data can be encrypted under: a symmetric
/// encryption key whose state admits cryptographic use.
///
/// Grounded in what KMS ANSWERED: a member it stated none of disqualifies nothing, which is how
/// [`::service_common::kms_key::DescribedKey`] reads the same metadata — so a key it reported
/// neither a spec nor a usage for, and a state this emulator does not know, are not read as
/// evidence against the key.
#[must_use]
pub fn is_usable_for_memory_data(described: &::service_common::kms_key::DescribedKey) -> bool {
    described.state_that_admits_no_use().is_none() && described.is_symmetric_encryption()
}

/// Why the key KMS described cannot encrypt a memory's data, as the operation's modelled
/// validation error — and `None` for a key that can ([`is_usable_for_memory_data`]).
///
/// ONE refusal for both facts: a key in a state that admits no use and a key no data key is
/// drawn from are equally keys this family could not take the memory's grant on, which is what
/// the refusal states ([`memory_key_rejected`]), so the caller reads the same sentence for either
/// and a key that fails both is not worded two ways.
#[must_use]
pub fn refusal_for(
    operation: &str,
    requested_key_arn: &str,
    described: &::service_common::kms_key::DescribedKey,
) -> Option<ValidationException> {
    (!is_usable_for_memory_data(described))
        .then(|| memory_key_rejected(operation, requested_key_arn))
}

/// Why the key a create's `encryption_key_arn` names cannot encrypt that memory's data, as the
/// operation's modelled validation error — and `None` where nothing KMS answered says it
/// cannot.
///
/// Asked BEFORE anything is written, with no store of this service held, and `None` for a create
/// that names no key at all (the member is optional, and a memory created without one is
/// encrypted under a key AWS owns, which is no key of this account to judge).
///
/// A READ: it asks and judges, and changes nothing in KMS.
pub async fn memory_key_refusal(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    operation: &str,
    region: &str,
    encryption_key_arn: Option<&str>,
) -> Option<ValidationException> {
    let requested = encryption_key_arn.filter(|value| !value.is_empty())?;
    let described =
        match ::service_common::kms_key::described_key(ctx, region, requested).await {
            ::service_common::kms_key::KeyAnswer::Described(described) => described,
            // A key KMS says is not there is a question this rule does not answer (see the module
            // docs), and an answer nothing can be read from establishes nothing at all.
            ::service_common::kms_key::KeyAnswer::Absent
            | ::service_common::kms_key::KeyAnswer::Unknown => return None,
        };
    refusal_for(operation, requested, &described)
}

/// Take the grant the memory `memory_arn` names needs on the key `encryption_key_arn` names, for
/// the caller of `ctx`.
///
/// `memory_id` is the identity the grant is NAMED after, so a retried create of the same memory
/// asks for the grant it already holds rather than a second one.
///
/// An empty list for a create that names no key, and for every answer that establishes nothing
/// (see the module docs). `Err` is KMS refusing this service the authorization the memory needs,
/// in which case the create is refused and nothing is written.
///
/// Call it with NO store of this service held: it awaits.
pub async fn take<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    encryption_key_arn: Option<&str>,
    grant_for: GrantFor<'_>,
) -> Result<Vec<MemoryKeyGrant>, KeyGrantRefusal> {
    let Some(requested) = encryption_key_arn.filter(|value| !value.is_empty()) else {
        return Ok(Vec::new());
    };
    // The key is RESOLVED first: a grant names the key it was taken on by the key's own ARN,
    // which is also the identifier it is retired by, while the member admits an alias and a bare
    // key id beside that ARN. The read is the tree's one reading of a key identifier, so it is
    // resolved in the same Region every other question this service puts to KMS about a key is.
    let described = match ::service_common::kms_key::described_key(ctx, region, requested).await {
        ::service_common::kms_key::KeyAnswer::Described(described) => described,
        ::service_common::kms_key::KeyAnswer::Absent
        | ::service_common::kms_key::KeyAnswer::Unknown => return Ok(Vec::new()),
    };
    let key_arn = described.key_arn;
    // The grant is taken at the endpoint HOLDING the key, which is the Region that key's own ARN
    // names; a key ARN whose Region segment is no Region label leaves the Region the request was
    // signed for, the same reading the lookup above made.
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
        return Ok(Vec::new());
    };
    let grantee = grant_for
        .grantee_service_principal
        .map_or_else(|| via_service(key_region), str::to_string);
    let mut request = client
        .create_grant()
        .key_id(&key_arn)
        // A grant NAMED after the resource is the same grant on a retried create: "you can retry
        // a CreateGrant request with identical parameters; if the grant already exists, the
        // original GrantId is returned without creating a new grant"
        // (`smithy_query(query="doc",shape="CreateGrantRequest",member="Name")`). The creates
        // that take one are `@idempotent`, so their authorization is idempotent too rather than
        // one grant per attempt.
        .name(grant_for.name)
        .grantee_service_principal(&grantee)
        // "When you specify a GranteeServicePrincipal, you must also specify a SourceArn grant
        // constraint. In addition, you must specify either a RetiringPrincipal or a
        // RetiringServicePrincipal" — and the principal that retires this grant is the one that
        // took it, since deleting the resource is what retires it.
        .retiring_service_principal(&grantee)
        .constraints(
            ::aws_sdk_kms::types::GrantConstraints::builder()
                // The resource the grant was taken for: the key may be used on behalf of that
                // one resource and of nothing else. It is not the caller's to choose — it is the
                // ARN this service minted for the resource being created.
                .source_arn(grant_for.resource_arn)
                // And the encryption context those operations carry, which names the same
                // resource: a key policy or a grant conditioned on the context confines the key
                // to the resource it names.
                .encryption_context_subset(grant_for.context_key, grant_for.resource_arn)
                .build(),
        );
    for operation in grant_for.operations {
        request = request.operations(::aws_sdk_kms::types::GrantOperation::from(*operation));
    }
    let created = match request.send().await {
        Ok(created) => created,
        Err(error) => {
            return match answered_about_the_key(&error) {
                Some(refusal) => Err(refusal),
                None => Ok(Vec::new()),
            };
        }
    };
    match created.grant_id {
        Some(grant_id) if !grant_id.is_empty() => Ok(vec![MemoryKeyGrant { key_arn, grant_id }]),
        // A grant KMS reported without an id is one nothing can retire, so it is not recorded as
        // one this memory holds.
        _ => {
            ::tracing::warn!(
                key_arn = ?key_arn,
                grant_name = ?grant_for.name,
                "KMS reported no GrantId for the grant this resource needs on its key"
            );
            Ok(Vec::new())
        }
    }
}

/// Retire every grant in `grants`, at the endpoint holding each one's key.
///
/// Best effort and reported nowhere: the memory they were taken for no longer uses the key
/// either way, and a grant KMS no longer holds — one a key owner revoked, one on a key whose
/// deletion is scheduled — is already retired as far as this service is concerned.
///
/// Made with this service's OWN credentials and no forward access session: the grant names this
/// service as its retiring principal, so withdrawing it is this service's own act rather than
/// one performed on a caller's behalf.
///
/// Call it with NO store of this service held: it awaits.
pub async fn retire(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    grants: &[MemoryKeyGrant],
) {
    for grant in grants {
        let key_region = ::service_common::arn::parse(&grant.key_arn)
            .and_then(|arn| ::service_common::arn::region_label(arn.region))
            .unwrap_or(region);
        let Some(client) = ::service_common::kms_key::kms_client(ctx, key_region) else {
            // No endpoint of this emulator holds that key, so there is nothing to withdraw there
            // — which says nothing about the next grant, held on a key of its own.
            continue;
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
                "the KMS grant this memory held on its key could not be retired"
            );
        }
    }
}

/// How one failed `kms:CreateGrant` is read: an answer KMS gave with a CLIENT status is its
/// judgement of a request that is entirely about the key, and `None` for everything that
/// establishes nothing about it (see the module docs). A 5xx is about KMS rather than about the
/// key, whatever code travels with it.
fn answered_about_the_key(
    error: &::aws_sdk_kms::error::SdkError<
        ::aws_sdk_kms::operation::create_grant::CreateGrantError,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> Option<KeyGrantRefusal> {
    use ::aws_sdk_kms::error::ProvideErrorMetadata;

    let answered = error
        .raw_response()
        .filter(|response| response.status().is_client_error());
    // The front door's OWN refusal of a call that reached no service — an emulator with no KMS
    // mounted beside this one — is not KMS answering about the key, whatever status it carries.
    let reached_nothing = error
        .raw_response()
        .and_then(|response| response.body().bytes())
        .is_some_and(::service_common::in_process_refusal::is_transport_refusal);
    let code = ProvideErrorMetadata::code(error).unwrap_or_default();
    if answered.is_some() && !reached_nothing && !code.is_empty() {
        let stated = ProvideErrorMetadata::message(error).unwrap_or_default();
        if !stated.is_empty() {
            return Some(KeyGrantRefusal {
                code: code.to_string(),
                stated: stated.to_string(),
            });
        }
    }
    // Visible to an operator: an answer nothing can be read from is not a judgement about the
    // key, so without this line it would be indistinguishable from a key that was granted on.
    ::tracing::warn!(
        error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
        "KMS gave no answer about this key, so no grant was taken on it"
    );
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `DescribedKey` carrying what KMS stated about one key, for the rows below.
    fn described(
        key_state: &str,
        key_spec: Option<&str>,
        key_usage: Option<&str>,
    ) -> ::service_common::kms_key::DescribedKey {
        ::service_common::kms_key::DescribedKey {
            key_arn: format!(
                "arn:aws:kms:us-west-2:{}:key/1234abcd-12ab-34cd-56ef-1234567890ab",
                ::engine::emulator_account_id()
            ),
            key_state: Some(key_state.to_string()),
            key_spec: key_spec.map(str::to_string),
            key_usage: key_usage.map(str::to_string),
            key_manager: None,
        }
    }

    /// What KMS stated about one key, and what a create naming it must answer: one row of the
    /// table below, as a struct rather than a tuple so no row's shape has to be read positionally.
    struct Row {
        case: &'static str,
        /// The `KeyState` KMS reports the key in.
        key_state: &'static str,
        /// The `KeySpec` and `KeyUsage` KMS stated, each `None` where it stated none.
        key_spec: Option<&'static str>,
        key_usage: Option<&'static str>,
        /// Whether a create naming the key is refused, as against served under it.
        refused: bool,
    }

    /// RULE: a memory's data can be encrypted only under a SYMMETRIC ENCRYPTION key whose state
    /// admits cryptographic use; a key that fails either test is refused in the ONE sentence this
    /// family states a key it could not take the memory's grant on, naming the key the request
    /// carried, and nothing KMS stated none of disqualifies a key.
    ///
    /// The rows differ along what the rule generalises over: the KIND of key material (RSA and
    /// elliptic-curve pairs, a post-quantum pair, a MAC key, the symmetric encryption key
    /// itself), what the key may be USED for, and the `KeyState` KMS reports it in. The spec and
    /// state values are the key service's own (`smithy_query(query="shape",shape="KeySpec")` and
    /// `shape="KeyState"`, read through `service_common::kms_key`), and the rows include values
    /// this issue never cited.
    #[test]
    fn only_a_usable_symmetric_encryption_key_can_encrypt_a_memory() {
        let enabled = ::service_common::kms_key::STATE_ENABLED;
        let rows: Vec<Row> = vec![
            Row {
                case: "the symmetric encryption key",
                key_state: enabled,
                key_spec: Some("SYMMETRIC_DEFAULT"),
                key_usage: Some("ENCRYPT_DECRYPT"),
                refused: false,
            },
            Row {
                case: "a key KMS stated no spec or usage for",
                key_state: enabled,
                key_spec: None,
                key_usage: None,
                refused: false,
            },
            Row {
                case: "a state this emulator does not know",
                key_state: "SomeStateNobodyPublished",
                key_spec: Some("SYMMETRIC_DEFAULT"),
                key_usage: Some("ENCRYPT_DECRYPT"),
                refused: false,
            },
            Row {
                case: "an RSA key pair",
                key_state: enabled,
                key_spec: Some("RSA_2048"),
                key_usage: Some("ENCRYPT_DECRYPT"),
                refused: true,
            },
            Row {
                case: "an elliptic-curve key pair",
                key_state: enabled,
                key_spec: Some("ECC_NIST_P384"),
                key_usage: Some("SIGN_VERIFY"),
                refused: true,
            },
            Row {
                case: "a post-quantum signing key pair",
                key_state: enabled,
                key_spec: Some("ML_DSA_65"),
                key_usage: Some("SIGN_VERIFY"),
                refused: true,
            },
            Row {
                case: "a MAC key, which is symmetric but authenticates rather than encrypts",
                key_state: enabled,
                key_spec: Some("HMAC_256"),
                key_usage: Some("GENERATE_VERIFY_MAC"),
                refused: true,
            },
            Row {
                case: "a symmetric key reserved for another use",
                key_state: enabled,
                key_spec: Some("SYMMETRIC_DEFAULT"),
                key_usage: Some("GENERATE_VERIFY_MAC"),
                refused: true,
            },
            Row {
                case: "a key its owner turned off",
                key_state: "Disabled",
                key_spec: Some("SYMMETRIC_DEFAULT"),
                key_usage: Some("ENCRYPT_DECRYPT"),
                refused: true,
            },
            Row {
                case: "a key whose deletion is scheduled",
                key_state: "PendingDeletion",
                key_spec: Some("SYMMETRIC_DEFAULT"),
                key_usage: Some("ENCRYPT_DECRYPT"),
                refused: true,
            },
            Row {
                case: "a key whose state admits no use and whose material cannot encrypt",
                key_state: "PendingImport",
                key_spec: Some("RSA_4096"),
                key_usage: None,
                refused: true,
            },
        ];
        // The value the request carried, which the refusal names verbatim: an alias rather than
        // the key's own ARN, so the sentence cannot be read off the key KMS resolved.
        let requested = "alias/the-memory-key";
        let expected = format!(
            "Validation failed during CreateMemory: Provided encryption key {requested} is \
             missing required kms:CreateGrant permission."
        );
        for row in rows {
            let described = described(row.key_state, row.key_spec, row.key_usage);
            let usable = is_usable_for_memory_data(&described);
            assert_eq!(
                usable, !row.refused,
                "case {:?}: expected usable={}, got {usable}",
                row.case, !row.refused
            );
            if !row.refused {
                assert!(
                    refusal_for("CreateMemory", requested, &described).is_none(),
                    "case {:?}: expected no refusal of a usable key",
                    row.case
                );
                continue;
            }
            let refusal = refusal_for("CreateMemory", requested, &described)
                .unwrap_or_else(|| panic!("case {:?}: expected a refusal", row.case));
            assert_eq!(
                (
                    refusal.message.as_str(),
                    refusal.reason.as_str(),
                    refusal
                        .field_list
                        .as_ref()
                        .and_then(|fields| fields.first())
                        .map(|field| field.name.as_str())
                ),
                (
                    expected.as_str(),
                    VALIDATION_REASON_FIELD_VALIDATION_FAILED,
                    Some(ENCRYPTION_KEY_ARN_MEMBER)
                ),
                "case {:?}: expected the refusal to state {expected:?} against the member that \
                 failed, got {refusal:?}",
                row.case
            );
        }
    }

    /// RULE: every `KeyState` that admits no cryptographic use refuses a create, in the one
    /// sentence this family states a key it could not take the memory's grant on — no state has a
    /// sentence of its own, and a state this emulator does not know says nothing about the key.
    ///
    /// The rows are every such state the key service publishes (source: its `KeyState` enum,
    /// read through `service_common::kms_key::STATES_THAT_ADMIT_NO_USE`), each under more than
    /// one operation name, since the refusal opens by naming the operation that asked.
    #[test]
    fn every_state_that_admits_no_use_refuses_a_create() {
        for operation in ["CreateMemory", "SomeOtherMemoryCall"] {
            for state in ::service_common::kms_key::STATES_THAT_ADMIT_NO_USE {
                let key_arn = described(state, None, None).key_arn;
                let described =
                    described(state, Some("SYMMETRIC_DEFAULT"), Some("ENCRYPT_DECRYPT"));
                let refusal = refusal_for(operation, &key_arn, &described).unwrap_or_else(|| {
                    panic!("case {operation} under the state {state:?}: expected a refusal")
                });
                let expected = format!(
                    "Validation failed during {operation}: Provided encryption key {key_arn} is \
                     missing required kms:CreateGrant permission."
                );
                assert_eq!(
                    refusal.message, expected,
                    "case {operation} under the state {state:?}: expected {expected:?}, got \
                     {refusal:?}"
                );
            }
        }
    }

    /// RULE: the grant a memory holds on its key is named after the memory — the name's trailing
    /// component is the memory's own id, so a reader of the key's grants attributes each to the
    /// memory holding it — and that name is inside `GrantName`'s own pattern.
    ///
    /// The rows differ along the shape of the id: the minted `<name>-<suffix>`, a name carrying
    /// the underscores and hyphens `MemoryId`'s pattern admits, and the longest id that pattern
    /// allows (100 characters of stem plus the 11 the suffix contributes).
    #[test]
    fn a_memorys_grant_is_named_after_the_memory() {
        let longest = format!("{}-0123456789", "M".repeat(100));
        for (case, memory_id) in [
            ("a minted id", "CustomerKeyMemory-a1b2c3d4e5".to_string()),
            (
                "an id whose name carries separators",
                "My_memory-name-f6g7h8i9j0".to_string(),
            ),
            ("the longest id the pattern admits", longest),
        ] {
            let name = grant_name(&memory_id);
            assert!(
                name.ends_with(&format!("-{memory_id}")),
                "case {case:?}: expected the grant name to end in -{memory_id}, got {name:?}"
            );
            assert_ne!(
                name, memory_id,
                "case {case:?}: expected the memory's id to be the name's trailing component, \
                 got {name:?}"
            );
            // `GrantName`'s own `^[a-zA-Z0-9:/_-]+$`, read off the key service's model.
            assert!(
                !name.is_empty()
                    && name.len() <= 256
                    && name
                        .chars()
                        .all(|one| one.is_ascii_alphanumeric() || ":/_-".contains(one)),
                "case {case:?}: expected a name GrantName admits, got {name:?}"
            );
        }
    }

    /// RULE: a KMS call this service makes on a caller's behalf arrives through this service's
    /// own REGIONAL endpoint, in the Region the key lives in, which is also the principal the
    /// grant it takes names. The rows differ along that Region.
    #[test]
    fn a_call_on_a_callers_behalf_arrives_through_this_services_endpoint() {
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

    /// RULE: an answer KMS gave about the key decides WHICH refusal a create answers — only the
    /// authorization class is read as an authorization answer, and every answer about the key is
    /// relayed in the sentence KMS worded for it.
    ///
    /// The rows differ along the class KMS answered under and the sentence it carried.
    #[test]
    fn a_grant_refusal_is_read_by_the_class_kms_answered() {
        let key_arn = "arn:aws:kms:us-west-2:000000000000:key/\
                       1234abcd-12ab-34cd-56ef-1234567890ab";
        let denied = format!(
            "User: arn:aws:sts::000000000000:assumed-role/caller/session is not authorized to \
             perform: kms:CreateGrant on resource: {key_arn}"
        );
        // Each row: the case, the class KMS answered under, the sentence it carried, whether that
        // is an authorization answer, and what a refusal of the create then states.
        struct Answer {
            case: &'static str,
            code: &'static str,
            stated: String,
            unauthorized: bool,
            refused_with: String,
        }
        let rows: Vec<Answer> = vec![
            Answer {
                case: "no authority in force reaches the key",
                code: ACCESS_DENIED_CODE,
                stated: denied.clone(),
                unauthorized: true,
                refused_with: denied,
            },
            Answer {
                case: "the key's deletion is scheduled",
                code: "KMSInvalidStateException",
                stated: format!("{key_arn} is pending deletion."),
                unauthorized: false,
                refused_with: KEY_IN_INVALID_STATE.to_string(),
            },
            Answer {
                case: "the key is disabled",
                code: "DisabledException",
                stated: format!("{key_arn} is disabled."),
                unauthorized: false,
                refused_with: KEY_IN_INVALID_STATE.to_string(),
            },
            Answer {
                case: "an answer about the key this service has no class for",
                code: "InvalidArnException",
                stated: format!("Invalid keyId {key_arn}"),
                unauthorized: false,
                refused_with: format!("Invalid keyId {key_arn}"),
            },
        ];
        for row in rows {
            let refusal = KeyGrantRefusal {
                code: row.code.to_string(),
                stated: row.stated.clone(),
            };
            assert_eq!(
                refusal.unauthorized(),
                row.unauthorized,
                "case {:?}: expected unauthorized={}, got {:?}",
                row.case,
                row.unauthorized,
                refusal.unauthorized()
            );
            assert_eq!(
                refusal.stated_message(),
                row.refused_with,
                "case {:?}: expected {:?}, got {:?}",
                row.case,
                row.refused_with,
                refusal.stated_message()
            );
        }
    }
}
