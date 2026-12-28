// SPDX-License-Identifier: CC0-1.0

//! Whether the customer managed key a job is started under may really be USED for that job,
//! and the data key its data is sealed under.
//!
//! `kmsKeyArn` is "the ARN of the KMS key used to encrypt evaluation data. If provided,
//! customer data is encrypted at rest with the specified key" (source: smithy_query
//! query="doc" shape="StartBatchEvaluationRequest" member="kmsKeyArn", whose wording
//! `StartRecommendationRequest` repeats for recommendation data). Encrypting that data is a
//! CRYPTOGRAPHIC OPERATION on somebody else's resource, so a start that names a key is a write
//! conditioned on what the KEY SERVICE says about it, and none of those facts belongs to this
//! store:
//!
//! * what state the key is in — a key no cryptographic operation can be performed under right
//!   now is one this job could never encrypt anything with, which is `DescribeKey`'s answer
//!   ([`::service_common::kms_key`], the tree's one reading of a key identifier);
//! * whether THIS SERVICE may draw a data key from it for THIS job, which the key's own policy
//!   and the grants on it decide for this service's own principal
//!   ([`AGENTCORE_SERVICE_PRINCIPAL`]) with the job it is acting for named by `aws:SourceArn`
//!   and by the encryption context;
//! * whether the CALLER may have this service use the key on its behalf, which the same
//!   authorities decide for the calling principal with `kms:ViaService` answering this
//!   service's own endpoint.
//!
//! Each question is answered where its own facts live. The key's state is `DescribeKey`'s
//! answer, asked of the key service over the in-process hop the framework documents for a
//! handler reaching another emulated service
//! ([`smithy_server_runtime::OperationContext::callback`], through
//! [`::service_common::kms_key`], the tree's one reading of a key identifier). The two
//! AUTHORITY questions are the key service's own judgement
//! ([`::service_com_amazonaws_kms_trentservice::state::authorization::authorize_use`]), taken
//! against the key policy, the grants on the key and the calling principal's identity-based
//! policies where those documents live — the same decision a call on the key would get, rather
//! than a second reading of those documents kept here.
//!
//! WHICH IDENTITY each half is judged for is what makes them different questions. The data key
//! is drawn by THIS SERVICE for one of its own resources, so that half is decided for this
//! service's own service principal ([`AGENTCORE_SERVICE_PRINCIPAL`]) acting on behalf of the
//! job — the identity a key policy statement or a grant written for Bedrock AgentCore names,
//! scoped by `aws:SourceArn` naming the job and by the encryption context. The caller's own
//! half is decided for the principal whose request this is, with `kms:ViaService` naming this
//! service's path to the key ([`via_service`]), which is how a key policy written for a caller
//! reaching a key THROUGH this service is scoped.
//!
//! THE DATA KEY ITSELF is then drawn with a real `GenerateDataKey` on the in-process hop, in a
//! forward access session ([`::service_common::forward_access_sessions`]) so the key service
//! decides that call for the caller it is made for — which is what makes the draw visible in the
//! key's own usage, where a client auditing its key reads it.
//!
//! THE ENCRYPTION CONTEXT names the job whose data the key seals ([`encryption_context`]), so
//! a key policy or grant conditioned on the context confines a key to the jobs it names: a
//! start under a key scoped to another job is refused as the start is taken and nothing is
//! persisted. The entry's key is this service's own
//! ([`BATCH_EVALUATION_ARN_CONTEXT_KEY`], [`RECOMMENDATION_ARN_CONTEXT_KEY`]) and its value is
//! that job's ARN as every reader of this service reports it.
//!
//! WHAT THE JOB KEEPS of the data key is the wrapped copy the key service answered with, which
//! is what a later read has to open again: a read of an encrypted job's report decrypts it for
//! the caller making that read, so a caller whose permission on the key has since been taken
//! away is refused there as well ([`decrypt_denial`]) rather than being served data it can no
//! longer open. The plaintext copy is never stored.
//!
//! ONLY AN ANSWER ABOUT THE OPERATION refuses anything: an emulator assembled without a key
//! service to ask, a fault, an answer that reached nothing, a key of another account and a key
//! identifier naming nothing establish nothing, so they refuse nothing and leave a start
//! exactly where it stood before any of this was asked.

use std::collections::HashMap;

use ::aws_sdk_kms::error::ProvideErrorMetadata;

/// The service principal Bedrock AgentCore's own calls on a customer managed key are made as:
/// the identity a key policy statement or a grant written for this service names, and the one
/// the key's own authorities decide a data key for a job against.
pub const AGENTCORE_SERVICE_PRINCIPAL: &str = "bedrock-agentcore.amazonaws.com";

/// The encryption-context entry a cryptographic operation for a BATCH EVALUATION job carries:
/// the ARN of the job whose data the key seals.
pub const BATCH_EVALUATION_ARN_CONTEXT_KEY: &str = "aws:bedrock-agentcore:batchEvaluationArn";

/// The same entry for a RECOMMENDATION job, whose data is sealed under its own key the same
/// way.
pub const RECOMMENDATION_ARN_CONTEXT_KEY: &str = "aws:bedrock-agentcore:recommendationArn";

/// The length of the data key a job's data is sealed under: the symmetric length every
/// envelope encryption of this tree draws.
const DATA_KEY_SPEC: ::aws_sdk_kms::types::DataKeySpec = ::aws_sdk_kms::types::DataKeySpec::Aes256;

/// The key-service operation a job's envelope encryption performs on the key, spelled as the
/// IAM action a key policy or a grant names it by: the data key the job's data is sealed under
/// is DRAWN from the customer managed key.
const DATA_KEY_OPERATION: &str = "GenerateDataKey";

/// The other operation a start performs on the key, spelled the same way: before anything is
/// drawn the key itself is READ, because what state a key is in decides whether any cryptographic
/// operation can be performed under it at all. It carries no encryption context — a read of a key
/// encrypts nothing — so a statement scoped to one does not govern it.
const DESCRIBE_KEY_OPERATION: &str = "DescribeKey";

/// The error code the key service answers a cryptographic operation no authority in force
/// reaches for, which is the one class of answer a start is refused on.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The `KeyState` a key has to be in for any cryptographic operation to be performed under it.
const STATE_ENABLED: &str = ::service_common::kms_key::STATE_ENABLED;

/// Why the key a request named cannot be used for the job it names — one class per answer, each
/// carrying the FACTS that answer is stated from rather than a sentence of its own.
///
/// The classes are three because what a caller has to repair is three different things, and a
/// caller is told which: the KEY, whose state admits no cryptographic operation; the authority
/// THIS SERVICE is missing on it, which is a `kmsKeyArn` naming a key the job could never be run
/// under and so a bad parameter; and the authority the CALLER itself is missing on it, which is
/// the request's own authorization failing rather than its parameter being wrong.
///
/// The SENTENCE belongs to the operation that answers, not to this module: AWS words a refusal
/// per operation, so each handler states its own from these facts and from the wording helpers
/// below.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyUnusable {
    /// The key service holds the key in a state that admits no cryptographic operation, so
    /// nothing this job writes could be encrypted under it: the key, and the `KeyState` the key
    /// service reported for it.
    NotEnabled {
        key_arn: String,
        key_state: String,
    },
    /// The authorities in force on the key do not let THIS SERVICE draw the data key the job's
    /// data would be sealed under.
    ServiceCannotEncrypt { key_arn: String },
    /// The authorities in force on the key do not let the CALLER have this service use the key on
    /// its behalf.
    CallerCannotUse { key_arn: String },
}

impl KeyUnusable {
    /// The key every class of this refusal is about, which every sentence stating one names.
    #[must_use]
    pub fn key_arn(&self) -> &str {
        match self {
            Self::NotEnabled { key_arn, .. }
            | Self::ServiceCannotEncrypt { key_arn }
            | Self::CallerCannotUse { key_arn } => key_arn,
        }
    }
}

/// How a BATCH EVALUATION start states a key the key service holds in a state that admits no
/// cryptographic operation: the key the request named and the state it is in.
///
/// The variable parts are the key ARN, unquoted, and the `KeyState` the key service reported;
/// the rest is fixed for the class, so a key pending deletion and a disabled key are worded the
/// same way with their own state named. Nothing else is added: a refusal states what the service
/// found, and advice a client never receives from AWS is advice it cannot match on.
#[must_use]
pub fn not_enabled_message(key_arn: &str, key_state: &str) -> String {
    format!("The KMS key {key_arn} is not in an enabled state (current state: {key_state})")
}

/// How it states a key whose own authorities do not let this service ENCRYPT a job's data under
/// it: the key the request named, the encryption its policy does not reach, and the permission
/// that has to be added for the service to perform it.
///
/// The key ARN, unquoted, is the one variable part, taken from the request.
#[must_use]
pub fn cannot_encrypt_message(key_arn: &str) -> String {
    format!(
        "The KMS key {key_arn} key policy does not grant the service permission to encrypt. Add \
         kms:GenerateDataKey permission for the service role."
    )
}

/// How it states a key the CALLER may not have this service use on its behalf — the start's own
/// use of the key, and the opening of a job's data key a read of an encrypted job has to perform.
///
/// The key is the one variable part and the whole of what the sentence carries: the key-service
/// layer's own account of the refusal — the principal it refused, the action, the document that
/// withheld it — belongs to a call the caller did not make, so it is traced for an operator
/// rather than relayed to the client.
#[must_use]
pub fn key_use_denied_message(key_arn: &str) -> String {
    format!("The caller does not have permission to use the KMS key: {key_arn}")
}

/// The encryption context one cryptographic operation for the job `resource_arn` names is
/// performed under: the one entry naming that job, under the context key its own resource kind
/// carries ([`BATCH_EVALUATION_ARN_CONTEXT_KEY`], [`RECOMMENDATION_ARN_CONTEXT_KEY`]).
#[must_use]
pub fn encryption_context(context_key: &str, resource_arn: &str) -> HashMap<String, String> {
    HashMap::from([(context_key.to_string(), resource_arn.to_string())])
}

/// The value of the `kms:ViaService` condition key for a cryptographic operation this service
/// performs on a caller's behalf: this service's own regional endpoint name (source:
/// smithy_query query="service_info", `sigv4Name` `bedrock-agentcore`), which is what a key
/// policy confining a key to Bedrock AgentCore's use of it names.
#[must_use]
pub fn via_service(region: &str) -> String {
    format!("bedrock-agentcore.{region}.amazonaws.com")
}

/// Draw the data key the job `resource_arn` names seals its data with, from the customer
/// managed key `key_arn`, and judge that key for the job as it is drawn.
///
/// `Ok(Some(wrapped))` is the data key's WRAPPED copy, which the job keeps so a later read can
/// open it again; `Ok(None)` says nothing was established about the key — no key service to ask,
/// an identifier naming no key of this emulator, an answer that is not about the operation — in
/// which case the job is started exactly as it was before any of this was asked. `Err` is a key
/// this job may not be started under at all ([`KeyUnusable`]), and nothing has been drawn.
///
/// `request_region` is the Region the request was signed for, which is where a key named by an
/// identifier carrying no Region of its own lives.
pub async fn data_key_for<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    key_arn: &str,
    context_key: &str,
    resource_arn: &str,
) -> Result<Option<Vec<u8>>, KeyUnusable> {
    if !::service_common::kms_key::could_name_a_key(key_arn) {
        return Ok(None);
    }
    let Some(key_region) = key_endpoint_region(request_region, key_arn) else {
        return Ok(None);
    };
    // What the key IS: a key in a state that admits no cryptographic operation is refused before
    // any operation is attempted on it, because what a caller repairs is the key itself.
    if let ::service_common::kms_key::KeyAnswer::Described(described) =
        ::service_common::kms_key::described_key(ctx, request_region, key_arn).await
    {
        if let Some(state) = described
            .key_state
            .as_deref()
            .filter(|state| *state != STATE_ENABLED)
        {
            return Err(KeyUnusable::NotEnabled {
                key_arn: described.key_arn.clone(),
                key_state: state.to_string(),
            });
        }
    }
    let context = encryption_context(context_key, resource_arn);
    // Whether the key may be USED for this job at all, by this service acting for the job and by
    // the caller having it do so: the key's own authorities decide both, where those documents
    // live.
    if let Some(unusable) = key_use_violation(engine, ctx, key_region, key_arn, resource_arn, &context)
    {
        return Err(unusable);
    }
    // ...and then the data key itself, drawn on the in-process hop so the draw is visible in the
    // key's own usage.
    Ok(drawn_data_key(engine, ctx, key_region, key_arn, &context).await)
}

/// Why the authorities in force on the key `key_arn` do not let this job's data be encrypted
/// under it, or `None` where they do — and `None` for everything that establishes nothing: no key
/// service on this engine to ask, an identifier that endpoint holds no key for (which the draw
/// itself then answers for), and a key AWS MANAGES, whose policy AWS writes for the service that
/// owns it so a job needs no grant of its own on it.
///
/// TWO judgements, both the key service's own
/// ([`::service_com_amazonaws_kms_trentservice::state::authorization::authorize_use`]) over the
/// key policy, the grants on the key and the identity-based policies in force — and each its OWN
/// refusal, because the two are missing permissions of different parties:
///
/// * for THIS SERVICE acting for the job — the identity a statement or a grant written for
///   Bedrock AgentCore names, with `aws:SourceArn` naming the job it is acting for, so a key
///   that grants this service nothing and one whose grant is scoped to another job both withhold
///   the encryption ([`KeyUnusable::ServiceCannotEncrypt`]);
/// * for the CALLER having this service use the key, with `kms:ViaService` naming this service's
///   path to it, over EVERY operation the start performs on the caller's behalf — the read of the
///   key and the draw of the data key — so a key policy that denies the caller any one of them
///   withholds the start ([`KeyUnusable::CallerCannotUse`]).
///
/// The read of the key carries no encryption context, because reading a key encrypts nothing; the
/// draw carries the one naming the job.
///
/// A READ of both stores: it asks and judges, and changes nothing in either.
fn key_use_violation<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    key_region: &str,
    key_arn: &str,
    resource_arn: &str,
    context: &HashMap<String, String>,
) -> Option<KeyUnusable> {
    let kms = ::service_com_amazonaws_kms_trentservice::state::service_state(engine)?;
    // The caller is resolved BEFORE the key service's store is locked, because resolving it reads
    // the STS and IAM stores.
    let caller = ::service_com_amazonaws_kms_trentservice::state::authorization::caller(engine, ctx);
    let acting_for_the_job =
        ::service_com_amazonaws_kms_trentservice::state::authorization::Caller::service_principal(
            AGENTCORE_SERVICE_PRINCIPAL,
            resource_arn,
        );
    let store = kms.lock();
    let key = match store.resolve(key_region, key_arn) {
        ::service_com_amazonaws_kms_trentservice::state::KeyRef::Found(key) => key,
        _ => return None,
    };
    if key.key_manager != ::service_com_amazonaws_kms_trentservice::state::KEY_MANAGER_CUSTOMER {
        return None;
    }
    let judge = |judged, requested, context: Option<&HashMap<String, String>>| {
        ::service_com_amazonaws_kms_trentservice::state::authorization::authorize_use(
            judged,
            &store,
            key_region,
            key,
            requested,
            context,
            None,
        )
        .err()
    };

    // This service drawing the data key for the job.
    if let Some(denial) = judge(
        &acting_for_the_job,
        ::service_com_amazonaws_kms_trentservice::state::authorization::RequestedUse::direct(
            DATA_KEY_OPERATION,
        ),
        Some(context),
    ) {
        // HOW the authority fell short is diagnostic: what a caller repairs is the key's own
        // policy or a grant on it, which is what the refusal states.
        ::tracing::debug!(
            kms_key = %key_arn,
            denial = %denial,
            "the authorities on this key do not let this service encrypt a job's data under it"
        );
        return Some(KeyUnusable::ServiceCannotEncrypt {
            key_arn: key_arn.to_string(),
        });
    }

    // ...and the CALLER having this service perform each of those operations on its behalf.
    let through_this_service = via_service(key_region);
    let caller_performs = [
        (DESCRIBE_KEY_OPERATION, None),
        (DATA_KEY_OPERATION, Some(context)),
    ];
    let withheld = caller_performs
        .into_iter()
        .find_map(|(operation, carried)| {
            judge(
                &caller,
                ::service_com_amazonaws_kms_trentservice::state::authorization::RequestedUse::through_service(
                    operation,
                    &through_this_service,
                ),
                carried,
            )
        });
    withheld.map(|denial| {
        ::tracing::debug!(
            kms_key = %key_arn,
            denial = %denial,
            "the authorities on this key do not let the caller have this service use it"
        );
        KeyUnusable::CallerCannotUse {
            key_arn: key_arn.to_string(),
        }
    })
}

/// The data key this service DRAWS for the job, as the wrapped copy the key service answered
/// with — and `None` where nothing was drawn: no key service to ask, and an answer that was not
/// a data key, neither of which is a judgement of the key (that is [`key_use_violation`]'s, taken
/// before anything is drawn).
///
/// The call is one this service makes ON THE CALLER'S BEHALF, so it arrives at the key service in
/// a forward access session ([`::service_common::forward_access_sessions`]) with `kms:ViaService`
/// answering this service's endpoint, exactly as the judgement above was taken. Only the WRAPPED
/// copy is kept; the plaintext the answer also carries is dropped with this call.
async fn drawn_data_key<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    key_region: &str,
    key_arn: &str,
    context: &HashMap<String, String>,
) -> Option<Vec<u8>> {
    // Held for exactly as long as the call is in flight: dropping it forgets the record and
    // deletes the credential the call was signed with.
    let session =
        ::service_common::forward_access_sessions::open(engine, ctx, &via_service(key_region));
    let client =
        ::service_common::kms_key::kms_client_in_session(ctx, key_region, session.as_ref())?;
    match client
        .generate_data_key()
        .key_id(key_arn)
        .key_spec(DATA_KEY_SPEC)
        .set_encryption_context(Some(context.clone()))
        .send()
        .await
    {
        Ok(answered) => answered
            .ciphertext_blob()
            .map(|wrapped| wrapped.as_ref().to_vec()),
        Err(error) => {
            // The judgement above already decided whether the key may be used, so an answer here
            // is not a judgement of the key: it is reported and the job keeps no data key.
            ::tracing::debug!(
                kms_key = %key_arn,
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "no data key was drawn for this job, so its report holds none to open"
            );
            None
        }
    }
}

/// Whether the key service refuses the CALLER opening the data key `wrapped` holds, which is what
/// a read of an encrypted job's report has to do before it can report anything — answered as the
/// KEY that refusal is about, which is the one class of refusal a read can meet: the caller's own
/// use of the key, never the key's state and never this service's own authority on it.
///
/// The same forward access session the start's own question was put in, so the read is decided for
/// the principal making THAT read: a caller whose permission on the key has been taken away since
/// the job was started is refused here, and a job whose key still admits it is reported as before.
/// `None` for everything that is not the key service refusing the operation, and for a job holding
/// no wrapped data key to open at all.
pub async fn decrypt_denial<Eng: ::std::marker::Send + ::std::marker::Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    key_arn: &str,
    context_key: &str,
    resource_arn: &str,
    wrapped: &[u8],
) -> Option<String> {
    if wrapped.is_empty() || !::service_common::kms_key::could_name_a_key(key_arn) {
        return None;
    }
    let key_region = key_endpoint_region(request_region, key_arn)?;
    let session =
        ::service_common::forward_access_sessions::open(engine, ctx, &via_service(key_region));
    let client =
        ::service_common::kms_key::kms_client_in_session(ctx, key_region, session.as_ref())?;
    let answered = client
        .decrypt()
        .key_id(key_arn)
        .ciphertext_blob(::aws_smithy_types::Blob::new(wrapped.to_vec()))
        .set_encryption_context(Some(encryption_context(context_key, resource_arn)))
        .send()
        .await;
    match answered {
        // The data key is opened for this one read and dropped with it: what the job keeps is the
        // wrapped copy, exactly as the start left it.
        Ok(_) => None,
        Err(error) => refused_sentence(&error, "open a job's data key").map(|stated| {
            // The key service's own account of the refusal is traced rather than relayed: it
            // names a call the caller did not make.
            ::tracing::debug!(
                kms_key = %key_arn,
                denial = %stated,
                "the authorities on this key no longer let the caller open a job's data key"
            );
            key_arn.to_string()
        }),
    }
}

/// The sentence the key service answered when it REFUSED an operation for want of authority, which
/// is the one answer anything is refused on — and `None` for every other answer.
///
/// `None` for everything that is not such an answer: a call that reached no key service at all
/// because this emulator carries none (the in-process transport's own refusal, which names no
/// `kms:` action), a fault, an answer about the key rather than about the authority over it, the
/// dry-run refusal that says the request would have been served, and an error that reached no
/// answer — none of which establishes anything about the operation. `attempted` names the
/// operation in the one line an operator is told about an answer nothing could be read from.
fn refused_sentence<E, R>(
    error: &::aws_sdk_kms::error::SdkError<E, R>,
    attempted: &str,
) -> Option<String>
where
    E: ProvideErrorMetadata + ::std::error::Error + 'static,
    R: ::std::fmt::Debug,
{
    let Some(answered) = error.as_service_error() else {
        ::tracing::debug!(
            attempted,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
            "the key service did not answer the operation a job's key would be used for, so the \
             key is not judged against its authorities"
        );
        return None;
    };
    if answered.code() != Some(ACCESS_DENIED_CODE) {
        return None;
    }
    Some(answered.message().unwrap_or_default().to_string())
}

/// The Region of the key-service endpoint holding the key `identifier` names: the Region its own
/// ARN names, because that is the endpoint holding it, and the Region the request was signed for
/// for an identifier that carries none.
///
/// `None` where there is no endpoint of this emulator to ask — a key of another account, which is
/// not this emulator's to hold, and a Region that is no Region LABEL, which would name an
/// authority the caller chose — in which case no call is made and nothing is said about the
/// operation. The same reading [`::service_common::kms_key`]'s own lookup makes of an identifier.
fn key_endpoint_region<'value>(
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

    /// RULE: a cryptographic operation for a job carries exactly one encryption-context entry and
    /// that entry is the job's own ARN under the context key its resource kind carries — which is
    /// what a key policy or a grant conditioned on the context confines a key to one job with.
    ///
    /// The rows differ along what the rule generalises over: the KIND of job (a batch evaluation,
    /// a recommendation) and the job itself, which is what two jobs sharing one key differ by.
    #[test]
    fn each_operation_names_the_job_it_encrypts() {
        let region = "eu-central-1";
        let rows = [
            (
                "a batch evaluation job",
                BATCH_EVALUATION_ARN_CONTEXT_KEY,
                super::super::batch_evaluation_arn(region, "nightly-ABCDEFGHIJ"),
            ),
            (
                "a sibling batch evaluation job",
                BATCH_EVALUATION_ARN_CONTEXT_KEY,
                super::super::batch_evaluation_arn(region, "nightly_two-ABCDEFGHIJ"),
            ),
            (
                "a recommendation job",
                RECOMMENDATION_ARN_CONTEXT_KEY,
                super::super::recommendation_arn(region, "prompts-ABCDEFGHIJ"),
            ),
        ];
        for (case, context_key, resource_arn) in rows {
            let context = encryption_context(context_key, &resource_arn);
            let carried = context.get(context_key).map(String::as_str);
            assert_eq!(
                carried,
                Some(resource_arn.as_str()),
                "case {case:?}: expected the context entry {context_key:?} to carry \
                 {resource_arn:?}, got {carried:?}"
            );
            assert_eq!(
                context.len(),
                1,
                "case {case:?}: expected exactly one context entry, got {context:?}"
            );
        }
    }

    /// RULE: the operation is performed at the endpoint holding the key — the Region the key's own
    /// ARN names, and the Region the request was signed for for an identifier carrying none or an
    /// ARN whose Region segment is no Region label — and at no endpoint at all for a key this
    /// emulator does not hold.
    ///
    /// The rows differ along the FORM of the identifier, along the Region it carries, and along
    /// whose account it names.
    #[test]
    fn the_operation_is_performed_where_the_key_lives() {
        let account = ::engine::emulator_account_id();
        let key_id = "1234abcd-12ab-34cd-56ef-1234567890ab";
        let rows: Vec<(&str, String, Option<&str>)> = vec![
            ("a bare key id", key_id.to_string(), Some("us-west-2")),
            (
                "a key ARN of the signing region",
                format!("arn:aws:kms:us-west-2:{account}:key/{key_id}"),
                Some("us-west-2"),
            ),
            (
                "a key ARN of another region",
                format!("arn:aws:kms:ap-south-1:{account}:key/{key_id}"),
                Some("ap-south-1"),
            ),
            (
                "a key ARN of another account",
                format!("arn:aws:kms:us-west-2:111122223333:key/{key_id}"),
                None,
            ),
            (
                "a key ARN whose region is no region label",
                format!("arn:aws:kms:../../etc:{account}:key/{key_id}"),
                Some("us-west-2"),
            ),
        ];
        for (case, identifier, expected) in rows {
            let endpoint = key_endpoint_region("us-west-2", &identifier);
            assert_eq!(
                endpoint, expected,
                "case {case:?}: expected the endpoint region {expected:?}, got {endpoint:?}"
            );
        }
    }

    /// RULE: each refusal states the fixed sentence of its own class with only its variable parts
    /// filled in from the request and from what the key service reported — the key, unquoted, and
    /// the state it is in — and nothing else: no advice, and no account of a key-service call the
    /// caller never made.
    ///
    /// The rows differ along the CLASS of refusal, along the state reported, and along the key
    /// named.
    #[test]
    fn each_refusal_states_the_key_and_nothing_a_client_never_receives() {
        let account = ::engine::emulator_account_id();
        let first = format!("arn:aws:kms:us-west-2:{account}:key/1234abcd-12ab-34cd-56ef-1234567890ab");
        let second = format!("arn:aws:kms:eu-west-1:{account}:key/abcd1234-12ab-34cd-56ef-1234567890ab");
        for (case, key_arn, state, expected) in [
            (
                "a disabled key",
                first.as_str(),
                "Disabled",
                format!("The KMS key {first} is not in an enabled state (current state: Disabled)"),
            ),
            (
                "a key pending deletion",
                second.as_str(),
                "PendingDeletion",
                format!(
                    "The KMS key {second} is not in an enabled state (current state: \
                     PendingDeletion)"
                ),
            ),
        ] {
            let stated = not_enabled_message(key_arn, state);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }

        for (case, key_arn, expected) in [
            (
                "the service's encryption withheld",
                first.as_str(),
                format!(
                    "The KMS key {first} key policy does not grant the service permission to \
                     encrypt. Add kms:GenerateDataKey permission for the service role."
                ),
            ),
            (
                "the same for another key",
                second.as_str(),
                format!(
                    "The KMS key {second} key policy does not grant the service permission to \
                     encrypt. Add kms:GenerateDataKey permission for the service role."
                ),
            ),
        ] {
            let stated = cannot_encrypt_message(key_arn);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }

        for (case, key_arn) in [
            ("the caller's own use withheld", first.as_str()),
            ("the same for another key", second.as_str()),
        ] {
            let expected =
                format!("The caller does not have permission to use the KMS key: {key_arn}");
            let message = key_use_denied_message(key_arn);
            assert_eq!(
                message, expected,
                "case {case:?}: expected {expected:?}, got {message:?}"
            );
        }
    }

    /// RULE: every class of refusal is about ONE key — the key the request named — which is what
    /// the operation answering it words its sentence from, whichever class it is.
    ///
    /// The rows differ along the CLASS and along the key named.
    #[test]
    fn every_refusal_is_about_the_key_the_request_named() {
        let account = ::engine::emulator_account_id();
        let first =
            format!("arn:aws:kms:us-west-2:{account}:key/1234abcd-12ab-34cd-56ef-1234567890ab");
        let second =
            format!("arn:aws:kms:eu-west-1:{account}:key/abcd1234-12ab-34cd-56ef-1234567890ab");
        let rows = [
            (
                "a key in a state admitting nothing",
                KeyUnusable::NotEnabled {
                    key_arn: first.clone(),
                    key_state: "Disabled".to_string(),
                },
                first.as_str(),
            ),
            (
                "a key withholding the encryption from this service",
                KeyUnusable::ServiceCannotEncrypt {
                    key_arn: second.clone(),
                },
                second.as_str(),
            ),
            (
                "a key withholding the caller's own use",
                KeyUnusable::CallerCannotUse {
                    key_arn: first.clone(),
                },
                first.as_str(),
            ),
        ];
        for (case, unusable, expected) in rows {
            let named = unusable.key_arn();
            assert_eq!(
                named, expected,
                "case {case:?}: expected the refusal to be about {expected:?}, got {named:?}"
            );
        }
    }
}
