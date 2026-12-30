// SPDX-License-Identifier: CC0-1.0

//! The KMS grant a Bedrock resource encrypted under a CUSTOMER MANAGED key holds on that
//! key, and the refusal a key that cannot carry one earns.
//!
//! # The rule this module implements
//!
//! A resource whose `kmsKeyId` names a customer managed key has its contents encrypted under
//! a key the CALLER owns, and this service cannot use that key on the strength of its own
//! say-so: the authorization has to be one AWS KMS itself holds. So a create that names such
//! a key TAKES a grant on it before the resource exists — for the service principal this
//! service calls KMS as ([`via_service`]), limited to the data-key operations encrypting that
//! resource's contents needs ([`GRANT_OPERATIONS`]) and confined to the ONE resource it was
//! taken for (`GrantConstraints$SourceArn`, "the ARN of an Amazon Web Services resource on
//! behalf of which the request is made", whose constraint "ensures that the principal can use
//! the KMS key only when the request is made on behalf of the specified resource", beside the
//! encryption context that use carries) — and a key KMS will not let it take that grant on is
//! a key the resource cannot be encrypted under, so the create is REFUSED and nothing is
//! written. `kms:ListGrants` on the key is then the record of what authorization this service
//! holds on it, which is what a key owner audits, and re-keying or deleting the resource
//! RETIRES the grant again, because an authorization outlives nothing it was taken for.
//!
//! That is not the WHOLE authorization this service holds on such a key. The constraints above
//! confine a grant to one resource's cryptographic operations, and "encryption context grant
//! constraints … apply only to cryptographic operations that support an encryption context"
//! (`smithy_query(query="doc",shape="GrantConstraints",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`),
//! while this service also performs key operations on its OWN behalf, carrying no encryption
//! context and made on behalf of no resource: it READS the key to resolve the identifier a
//! request named, and it RETIRES the grants it took. Those operations
//! ([`SERVICE_GRANT_OPERATIONS`]) are therefore held in a SECOND grant to the same service
//! principal with NO constraints, which is what a key owner reading `kms:ListGrants` sees
//! beside the resource-scoped one, and which is retired with it. The modelled `CreateGrant`
//! cannot express such a grant — a grantee SERVICE principal requires a `SourceArn` constraint
//! — so it is issued through the service that owns keys
//! ([`::service_com_amazonaws_kms_trentservice::state::issue_service_grant`]), which takes the
//! same authorization decision for the same caller.
//!
//! The call is made ON THE CALLER'S BEHALF, so it arrives at KMS in a forward access session
//! ([`::service_common::forward_access_sessions`]): KMS decides it for the principal whose own
//! request this service is serving, with `kms:ViaService` answering this service's regional
//! endpoint — the two things a key policy written for an Amazon Bedrock resource is scoped by.
//! So a caller holding no KMS permission on the key, and a key whose own policy withholds
//! grant creation through this service, are both refused, and neither leaves a resource
//! behind.
//!
//! RETIRING one is not made for the caller: the grant names this service as its retiring
//! principal, so the service withdraws its own authorization, with its own credentials and no
//! session.
//!
//! # How KMS is reached
//!
//! The way every emulated service reaches another: the AWS SDK driven over the framework's
//! in-process callback ([`smithy_server_runtime::OperationContext::callback`]), through the
//! tree's one construction of that client (`service_common::kms_key`). No socket is opened, no
//! name is resolved and nothing outside this process is reachable. Every call is made with NO
//! store of this service held.
//!
//! # What an answer from KMS establishes
//!
//! Only KMS ANSWERING, with a client status, about the key itself refuses a create
//! ([`GrantRefusal`]): an authorization failure is reported as this service's own sentence for
//! a key the caller's permissions do not reach ([`INSUFFICIENT_KMS_PERMISSIONS`]), and every
//! other answer about the key — the state it is in, the kind of key it is, a key that is not
//! there — carries KMS's OWN sentence, because the reason the create failed is one only KMS
//! holds. Anything else establishes nothing: an emulator assembled with no KMS beside this one
//! (the front door's own refusal, `service_common::in_process_refusal`), a fault, an answer
//! that could not be read. Such an answer refuses nothing and holds no grant, and it is
//! logged, because a deployment with no KMS to ask is one where this half of the contract does
//! not run.

use ::aws_sdk_kms::error::ProvideErrorMetadata;

/// The value of the `kms:ViaService` condition key for a KMS call this service makes on a
/// caller's behalf: this service's own regional endpoint name
/// (`smithy_query(query="service_info")`: `sigv4Name` `bedrock`), which is what a key policy
/// confining a key to Amazon Bedrock's use of it names.
#[must_use]
pub fn via_service(region: &str) -> String {
    format!("bedrock.{region}.amazonaws.com")
}

/// The one encryption-context entry a cryptographic operation for a GUARDRAIL carries: the
/// guardrail's own id.
///
/// It is what a key policy — and the grant's own `EncryptionContextSubset` constraint, "allow
/// the permissions in the grant only when the encryption context in the request … includes
/// (EncryptionContextSubset) the encryption context specified in the constraint"
/// (`smithy_query(query="doc",shape="CreateGrantRequest",member="Constraints",model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`)
/// — confines a key to ONE guardrail with.
pub const GUARDRAIL_ENCRYPTION_CONTEXT_KEY: &str = "aws:bedrock:guardrail-id";

/// The KMS operations one of these grants permits, as the key's own grant list reports them.
///
/// Exactly what encrypting a resource's contents under the key needs and no more: this service
/// asks the key for a data key for the contents it stores and decrypts that data key to read
/// them back, which is envelope encryption and is the whole of a grant "that allows Amazon Web
/// Services principals to use KMS keys in cryptographic operations". Nothing that is not such a
/// use is in it — in particular no management operation, which a grant taken to encrypt one
/// resource has no reason to carry.
pub const GRANT_OPERATIONS: [&str; 2] = ["GenerateDataKey", "Decrypt"];

/// The KMS operations the SERVICE-LEVEL grant permits — the key operations this service
/// performs on its OWN behalf rather than for one resource's contents.
///
/// Reading the key's metadata is how a `kmsKeyId` is resolved to the key it names
/// ([`::service_common::kms_key::described_key`]) and retiring a grant is how an
/// authorization is given back ([`retire`]); neither is performed on behalf of the resource
/// and neither carries an encryption context, so neither can be held under the constraints
/// that confine the resource's own grant ([`GRANT_OPERATIONS`]) — see [`take`].
pub const SERVICE_GRANT_OPERATIONS: [&str; 2] = ["DescribeKey", "RetireGrant"];

/// What Amazon Bedrock answers a GUARDRAIL create or update whose key the CALLER's
/// permissions do not reach.
///
/// The FIXED text of its error class: it names neither the key, nor the resource being
/// written, nor the permission that was missing, so one sentence answers every way the
/// authorities in force fail to reach the key. RECORDED for the guardrail creates; another
/// operation words the same class as its own API does
/// ([`super::kms_key_permission::NO_KMS_KEY_PERMISSION`]), which is why the two sentences live
/// side by side.
pub const INSUFFICIENT_KMS_PERMISSIONS: &str =
    "You don't have sufficient permissions for this KMS key.";

/// The error code KMS answers an operation no authority in force reaches for.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The error codes KMS answers about the key's own LIFECYCLE STATE: the state is not one the
/// operation admits, and the key is disabled — the two answers
/// `::service_common::kms_key::STATES_THAT_ADMIT_NO_USE` names as states that admit no use.
const KEY_STATE_CODES: [&str; 2] = ["KMSInvalidStateException", "DisabledException"];

/// The error codes KMS answers about the key IDENTITY a request named: KMS holds no such key,
/// and the value names no key at all.
const ABSENT_KEY_CODES: [&str; 2] = ["NotFoundException", "InvalidArnException"];

/// One grant a Bedrock resource holds on the customer managed key its contents are encrypted
/// under.
///
/// Both members are what KMS answered: the key's own ARN as `kms:DescribeKey` reports it
/// (`KeyMetadata$Arn`) and the `GrantId` `kms:CreateGrant` minted. They are kept together
/// because retiring the grant names both — "to identify the grant to retire, use a grant token,
/// or both the grant ID and a key identifier of the KMS key" — and a grant token is a
/// credential, so none is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyGrant {
    /// The ARN of the key the grant is on, as KMS reports the key.
    pub key_arn: String,
    /// The `GrantId` KMS minted for the grant.
    pub grant_id: String,
}

/// Why a resource could not be encrypted under the key a request named: the error class AWS
/// KMS answered under and the sentence it worded, relayed verbatim.
///
/// Both travel together because what the ASKING operation answers is built from both: the class
/// decides which of this service's own fixed sentences words the refusal
/// ([`GrantRefusal::unauthorized`], [`GrantRefusal::stated_by_this_service`]), and KMS's
/// sentence is what is left to say for a class this service words none of its own for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GrantRefusal {
    /// The error class KMS answered under (`AccessDeniedException`,
    /// `KMSInvalidStateException`, `DisabledException`).
    pub code: String,
    /// The sentence KMS worded, relayed verbatim.
    pub stated: String,
}

impl GrantRefusal {
    /// Whether KMS answered that no authority in force reaches the key for this caller, which
    /// is an authorization answer rather than a report about the key itself.
    #[must_use]
    pub fn unauthorized(&self) -> bool {
        self.code == ACCESS_DENIED_CODE
    }

    /// The sentence THIS service words the refusal with, for a request that is not an
    /// authorization failure — the class of a key refusal decides the sentence, and the
    /// sentence is this service's own.
    ///
    /// The key's own lifecycle state and the key IDENTITY a request named each have a fixed
    /// sentence of this service's ([`super::INCOMPATIBLE_KMS_KEY_STATE`],
    /// [`super::INVALID_KMS_KEY_ID`]). For an answer in any OTHER class this service words no
    /// sentence of its own for, what KMS stated is the only account of what is wrong with the
    /// key, so it is relayed.
    #[must_use]
    pub fn stated_by_this_service(&self) -> String {
        if KEY_STATE_CODES.contains(&self.code.as_str()) {
            return super::INCOMPATIBLE_KMS_KEY_STATE.to_string();
        }
        if ABSENT_KEY_CODES.contains(&self.code.as_str()) {
            return super::INVALID_KMS_KEY_ID.to_string();
        }
        self.stated.clone()
    }
}

/// Take the grants the resource `resource_arn` needs on the key `kms_key_id` names, for the
/// caller of `ctx`.
///
/// TWO grants, because an encryption-context constraint governs only the operations that carry
/// an encryption context (see the module docs): the resource's own data-key operations
/// ([`GRANT_OPERATIONS`]), confined to that one resource, and the key operations this service
/// performs on its own behalf ([`SERVICE_GRANT_OPERATIONS`]) — reading the key's metadata and
/// giving an authorization back — which are made by the service rather than on behalf of the
/// resource and so are held with no constraints at all
/// ([`::service_com_amazonaws_kms_trentservice::state::issue_service_grant`]).
///
/// `encryption_context` is the one entry the cryptographic operations for that resource carry,
/// which the first grant's `EncryptionContextSubset` constraint is written against, and `None`
/// for a resource family this emulator records no encryption context for — such a grant is
/// confined to its resource by `SourceArn` alone.
///
/// An empty list for a request that names no key (the member is optional, and a resource
/// created without one is encrypted under a key AWS manages, which is no key of this account to
/// take a grant on) and for every answer that establishes nothing (see the module docs).
///
/// Call it with NO store of this service held: it awaits.
pub async fn take<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    kms_key_id: Option<&str>,
    resource_arn: &str,
    encryption_context: Option<(&str, &str)>,
) -> Result<Vec<KeyGrant>, GrantRefusal> {
    let Some(requested) = kms_key_id.filter(|value| !value.is_empty()) else {
        return Ok(Vec::new());
    };
    // The key is RESOLVED first: a grant names the key it was taken on by the key's own ARN,
    // which is also the identifier it is retired by, while the member admits an alias and a
    // bare key id beside that ARN. The read is the tree's one reading of a key identifier
    // (`service_common::kms_key`), so it is resolved in the same Region every other question
    // this service puts to KMS about a key is.
    let described = match ::service_common::kms_key::described_key(ctx, region, requested).await {
        ::service_common::kms_key::KeyAnswer::Described(described) => described,
        // A key KMS said is not there is the question the create answered before this one, and
        // an answer nothing can be read from establishes nothing about the key.
        ::service_common::kms_key::KeyAnswer::Absent
        | ::service_common::kms_key::KeyAnswer::Unknown => return Ok(Vec::new()),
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
        return Ok(Vec::new());
    };
    let mut constraints = ::aws_sdk_kms::types::GrantConstraints::builder()
        // The resource the grant was taken for: the key may be used on behalf of that one
        // resource and of nothing else. It is not the caller's to choose — it is the ARN this
        // service minted for the resource being created.
        .source_arn(resource_arn);
    if let Some((key, value)) = encryption_context {
        constraints = constraints.encryption_context_subset(key, value);
    }
    let mut request = client
        .create_grant()
        .key_id(&key_arn)
        .grantee_service_principal(via_service(key_region))
        // "When you specify a GranteeServicePrincipal, you must also specify a SourceArn grant
        // constraint. In addition, you must specify either a RetiringPrincipal or a
        // RetiringServicePrincipal" — and the principal that retires this grant is the one that
        // took it, since re-keying or deleting the resource is what retires it.
        .retiring_service_principal(via_service(key_region))
        .constraints(constraints.build());
    for operation in GRANT_OPERATIONS {
        request = request.operations(::aws_sdk_kms::types::GrantOperation::from(operation));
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
    let resource_grant = match created.grant_id {
        Some(grant_id) if !grant_id.is_empty() => KeyGrant {
            key_arn: key_arn.clone(),
            grant_id,
        },
        // A grant KMS reported without an id is one nothing can retire, so it is not recorded
        // as one this resource holds — and neither is the service-level one beside it, since
        // the authorization this resource needs on the key was not taken.
        _ => {
            ::tracing::warn!(
                key_arn = ?key_arn,
                "KMS reported no GrantId for the grant this resource needs on its key"
            );
            return Ok(Vec::new());
        }
    };
    // The grant has been taken on the key, so the key admits this service's authorization: the
    // SERVICE-LEVEL half is taken beside it, for the key operations this service performs
    // itself. The session above is dropped with this function; the decision below is KMS's own,
    // taken for the same caller.
    let mut grants = vec![resource_grant];
    grants.extend(service_grant(engine, ctx, key_region, &key_arn));
    Ok(grants)
}

/// The SERVICE-LEVEL grant on `key_arn`: the one this service holds for the key operations it
/// performs on its own behalf, with no constraints
/// ([`::service_com_amazonaws_kms_trentservice::state::issue_service_grant`] says why the
/// modelled `CreateGrant` cannot express it).
///
/// `None` when nothing could be minted — an emulator with no AWS KMS mounted beside this one,
/// a key whose authorities do not reach this far, a key already holding every grant it can —
/// which is logged and leaves the resource holding the authorization it did take: the same bar
/// every cross-service decision of this service is held to (see the module docs).
fn service_grant<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    key_region: &str,
    key_arn: &str,
) -> Option<KeyGrant> {
    let state = ::service_com_amazonaws_kms_trentservice::state::service_state(engine)?;
    // The principal the decision is about, resolved BEFORE the key store is locked: it reads
    // the STS and IAM stores, which are never reached while another service's guard is held.
    let caller = ::service_com_amazonaws_kms_trentservice::state::authorization::caller(engine, ctx);
    let minted = ::service_com_amazonaws_kms_trentservice::state::issue_service_grant(
        &mut state.lock(),
        &caller,
        key_region,
        key_arn,
        &via_service(key_region),
        &SERVICE_GRANT_OPERATIONS,
    );
    match minted {
        Ok(grant_id) => Some(KeyGrant {
            key_arn: key_arn.to_string(),
            grant_id,
        }),
        Err(stated) => {
            ::tracing::warn!(
                key_arn = ?key_arn,
                stated = ?stated,
                "AWS KMS issued no service-level grant on this key, so this service holds only \
                 the resource's own"
            );
            None
        }
    }
}

/// Retire every grant in `grants`, at the endpoint holding each one's key.
///
/// Best effort and reported nowhere: the resource they were taken for no longer uses the key
/// either way, and a grant KMS no longer holds — one a key owner revoked, one on a key whose
/// deletion is scheduled — is already retired as far as this service is concerned.
///
/// Made with this service's OWN credentials and no forward access session: the grant names this
/// service as its retiring principal, so withdrawing it is this service's own act rather than
/// one performed on a caller's behalf.
///
/// Call it with NO store of this service held: it awaits.
pub async fn retire(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    grants: &[KeyGrant],
) {
    for grant in grants {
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
                "the KMS grant this resource held on its key could not be retired"
            );
        }
    }
}

/// How one failed `kms:CreateGrant` is read: an answer KMS gave with a CLIENT status is its
/// judgement of a request that is entirely about the key, and `None` for everything that
/// establishes nothing about it (see the module docs). A 5xx is about KMS rather than about
/// the key, whatever code travels with it.
fn answered_about_the_key(
    error: &::aws_sdk_kms::error::SdkError<
        ::aws_sdk_kms::operation::create_grant::CreateGrantError,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> Option<GrantRefusal> {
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
            return Some(GrantRefusal {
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

    /// RULE: the value of `kms:ViaService` for a KMS call this service makes on a caller's
    /// behalf is this service's own regional endpoint name, in the Region the key lives in.
    /// The rows differ along that Region.
    #[test]
    fn a_call_on_a_callers_behalf_arrives_through_this_services_endpoint() {
        for (case, region, expected) in [
            ("the signing region", "us-west-2", "bedrock.us-west-2.amazonaws.com"),
            ("another region", "eu-central-1", "bedrock.eu-central-1.amazonaws.com"),
            ("a region of another partition", "cn-north-1", "bedrock.cn-north-1.amazonaws.com"),
        ] {
            let stated = via_service(region);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }

    /// RULE: an answer KMS gave about the key is relayed with the class it came under and the
    /// sentence it worded, and only the authorization class is read as an authorization answer.
    ///
    /// The rows differ along the class KMS answered under and the sentence it carried.
    #[test]
    fn a_refusal_carries_the_class_and_the_sentence_kms_answered() {
        let key_arn = "arn:aws:kms:us-west-2:000000000000:key/\
                       1234abcd-12ab-34cd-56ef-1234567890ab";
        let rows: Vec<(&str, &str, String, bool)> = vec![
            (
                "no authority in force reaches the key",
                ACCESS_DENIED_CODE,
                format!(
                    "User: arn:aws:sts::000000000000:assumed-role/caller/session is not \
                     authorized to perform: kms:CreateGrant on resource: {key_arn}"
                ),
                true,
            ),
            (
                "the key's deletion is scheduled",
                "KMSInvalidStateException",
                format!("{key_arn} is pending deletion."),
                false,
            ),
            (
                "the key is disabled",
                "DisabledException",
                format!("{key_arn} is disabled."),
                false,
            ),
        ];
        for (case, code, stated, unauthorized) in rows {
            let refusal = GrantRefusal {
                code: code.to_string(),
                stated: stated.clone(),
            };
            assert_eq!(
                refusal.unauthorized(),
                unauthorized,
                "case {case:?}: expected unauthorized={unauthorized}, got {:?}",
                refusal.unauthorized()
            );
            assert_eq!(
                refusal.stated, stated,
                "case {case:?}: expected {stated:?}, got {:?}",
                refusal.stated
            );
        }
    }
}
