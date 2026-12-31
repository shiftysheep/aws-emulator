// SPDX-License-Identifier: CC0-1.0

//! Whether the CUSTOMER MANAGED key a resource of this service is written under can really be
//! used to encrypt it.
//!
//! `customerEncryptionKeyArn` is "the Amazon Resource Name (ARN) of the KMS key to encrypt the
//! prompt" (source: `smithy_query(query="doc",shape="CreatePromptRequest",
//! member="customerEncryptionKeyArn")`, whose wording every other writer of this service that
//! takes the member repeats for its own resource). Encrypting a resource under a caller's key is
//! a CRYPTOGRAPHIC OPERATION on somebody else's resource, so a write that names one is
//! conditioned on what the key service will actually do with it — and none of those facts belongs
//! to this store: the member's `@length` and `@pattern` say only that a value is SHAPED like a
//! key ARN, never that a data key can be drawn under the key it names.
//!
//! So the key is EXERCISED rather than described: this service draws the data key the resource's
//! material would be sealed under, with a real `GenerateDataKey` over the in-process hop the
//! framework documents for a handler reaching another emulated service
//! ([`smithy_server_runtime::OperationContext::callback`], through
//! [`::service_common::kms_key`], the tree's one reading of a key identifier). One call answers
//! the whole question the way the key service itself answers it — a key whose state admits no
//! cryptographic operation, a key no data key can be drawn under, and a key the authorities in
//! force on it withhold the draw from — so none of those rules is re-decided here.
//!
//! The call is one this service makes ON THE CALLER'S BEHALF, so it arrives at the key service in
//! a forward access session ([`::service_common::forward_access_sessions`]) with `kms:ViaService`
//! naming this service's own path to the key ([`via_service`]). That is how a key policy
//! confining a key to — or fencing it out of — its use through Amazon Bedrock is scoped, and it
//! is what makes the draw visible in the key's own usage, where a client auditing its key reads
//! it. The plaintext the answer carries is dropped with the call: what the write needed from the
//! key service was whether the key can seal the resource at all.
//!
//! ONLY AN ANSWER ABOUT THE KEY refuses anything ([`KEY_CANNOT_BE_USED_ANSWERS`]): an emulator
//! assembled with no key service to ask, a fault, a throttle, an answer that reached nothing, an
//! identifier naming no key of this emulator and a key of another account all establish nothing,
//! so they refuse nothing and leave the write exactly where it stood before any of this was
//! asked.

use ::aws_sdk_kms::error::ProvideErrorMetadata;

/// The service principal half of the `kms:ViaService` value a call this service makes on its
/// caller's behalf carries: the endpoint name this service signs as (`smithy_query(
/// query="service_info")` reports `sigv4Name` `bedrock` for this model), which is what a key
/// policy scoped to a key's use through Amazon Bedrock names.
const VIA_SERVICE_NAME: &str = ::service_common::bedrock::ARN_NAMESPACE;

/// The length of the data key a resource's material is sealed under: `AES_256`, the symmetric
/// data key envelope encryption of stored material asks for (source:
/// `smithy_query(query="shape",shape="DataKeySpec")` of the key service's model).
const DATA_KEY_SPEC: ::aws_sdk_kms::types::DataKeySpec = ::aws_sdk_kms::types::DataKeySpec::Aes256;

/// The error code the key service answers a cryptographic operation no authority in force reaches
/// for. It is not a modelled error of `GenerateDataKey`
/// (`smithy_query(query="operation",operation="GenerateDataKey")` of the key service's model
/// lists none), so it is read off the answer's own code rather than through a modelled class.
const ACCESS_DENIED_CODE: &str = "AccessDeniedException";

/// The sentence this service answers a write whose `customerEncryptionKeyArn` names a key it
/// cannot draw a data key under with.
///
/// Fixed text, with no part taken from the request: the recorded refusal names neither the key
/// nor the resource, and tells the caller to check the key's state and the permission the draw
/// needs in its key and role policies. It covers every class
/// [`answered_the_key_cannot_be_used`] reads — "you don't have access to the KMS key" and "the
/// key can't be used" are its two halves — so a disabled key and a policy that withholds the draw
/// are worded alike, exactly as the recorded answers for them are.
pub const KEY_CANNOT_BE_USED_MESSAGE: &str =
    "You don't have access to the KMS key or the key can't be used. Check the status of the key \
     and that the kms:GenerateDataKey permission is correctly configured in your key and role \
     policies. Then retry your request.";

/// The value of the `kms:ViaService` condition key for a cryptographic operation this service
/// performs on a caller's behalf in `region`: this service's own regional endpoint name.
#[must_use]
pub fn via_service(region: &str) -> String {
    format!("{VIA_SERVICE_NAME}.{region}.amazonaws.com")
}

/// Whether the key service ANSWERED that no data key can be drawn under the key
/// `customer_encryption_key_arn` names — the one question a writer of this service asks before it
/// stores a resource under a caller's key.
///
/// `false` — establish nothing, refuse nothing — for a write that names no key at all, for an
/// identifier that names nothing the key service could ever hold
/// ([`::service_common::kms_key::could_name_a_key`]), for a key of another account or a Region
/// that is no Region label, for an emulator with no key service mounted to ask, and for every
/// answer that is about the key service rather than about the key. Only the classes
/// [`answered_the_key_cannot_be_used`] names are read as the key being unusable.
///
/// `request_region` is the Region the call was signed for, which is where a key named by an
/// identifier carrying no Region of its own lives; a key named by an ARN is exercised in the
/// Region THAT ARN names, because that is the endpoint holding it.
///
/// A WRITE on the key service, deliberately: drawing a data key is the operation whose refusal
/// this question is, and the draw is what a key's owner audits. It writes nothing in this store,
/// and it must be asked with NO guard of this service's store held — the same discipline
/// [`crate::state::vector_store`] states.
pub async fn key_cannot_be_used<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    customer_encryption_key_arn: Option<&str>,
) -> bool {
    let Some(key_arn) = customer_encryption_key_arn else {
        return false;
    };
    if !::service_common::kms_key::could_name_a_key(key_arn) {
        return false;
    }
    let Some(key_region) = key_endpoint_region(request_region, key_arn) else {
        return false;
    };
    // Held for exactly as long as the call is in flight: dropping it forgets the record and
    // deletes the credential the call was signed with.
    let session =
        ::service_common::forward_access_sessions::open(engine, ctx, &via_service(key_region));
    let Some(client) =
        ::service_common::kms_key::kms_client_in_session(ctx, key_region, session.as_ref())
    else {
        return false;
    };
    match client
        .generate_data_key()
        .key_id(key_arn)
        .key_spec(DATA_KEY_SPEC)
        .send()
        .await
    {
        // The key sealed a data key for this resource, so it can seal the resource. Neither copy
        // of that data key is kept: nothing stored here is read back through it.
        Ok(_) => false,
        Err(error) => answered_the_key_cannot_be_used(key_arn, &error),
    }
}

/// Whether a refused data-key draw is the key service answering that THE KEY cannot be used —
/// and the one place an answer nothing can be read from is reported to an operator.
///
/// Four of the five classes are modelled errors of `GenerateDataKey`
/// (`smithy_query(query="operation",operation="GenerateDataKey")` of the key service's model), so
/// each is read as the class it is rather than by its spelling: `DisabledException`, the key's
/// owner turned it off; `KMSInvalidStateException`, the key is in another state that admits no
/// cryptographic operation (its deletion is scheduled, its material is not imported yet);
/// `KeyUnavailableException`, the key exists but its material cannot be reached;
/// `InvalidKeyUsageException`, the key is not one a data key can be drawn under at all (a key
/// pair, or a key reserved for another cryptographic use). The fifth is the access denial
/// ([`ACCESS_DENIED_CODE`]).
///
/// Named rather than taken as "any refusal": a class this emulator does not know, and every answer
/// that is about the KEY SERVICE rather than about the key — a fault, a throttle, a dependency
/// timeout, an answer that reached nothing, and an identifier it holds no key for — says nothing
/// about the key being unusable and so refuses nothing.
fn answered_the_key_cannot_be_used(
    key_arn: &str,
    error: &::aws_sdk_kms::error::SdkError<
        ::aws_sdk_kms::operation::generate_data_key::GenerateDataKeyError,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> bool {
    let answered = error.as_service_error().is_some_and(|refusal| {
        refusal.is_disabled_exception()
            || refusal.is_kms_invalid_state_exception()
            || refusal.is_key_unavailable_exception()
            || refusal.is_invalid_key_usage_exception()
            || ProvideErrorMetadata::code(refusal) == Some(ACCESS_DENIED_CODE)
    });
    if !answered {
        // Visible to an operator: an answer nothing can be read from refuses nothing, so without
        // this line it would be indistinguishable from a key the draw succeeded under. The
        // caller's own value is rendered in its escaped `Debug` form, so an identifier carrying a
        // newline cannot forge a log line.
        ::tracing::debug!(
            kms_key = ?key_arn,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
            "the key service stated nothing about this key, so nothing is refused on it"
        );
    }
    answered
}

/// The Region of the key-service endpoint holding the key `identifier` names: the Region its own
/// ARN names, because that is the endpoint holding it, and the Region the request was signed for
/// for an identifier that carries none.
///
/// `None` where there is no endpoint of this emulator to ask — a key of another account, which is
/// not this emulator's to hold, and a Region that is no Region LABEL, which would name an
/// authority the caller chose — in which case no call is made and nothing is said about the key.
/// The same reading [`::service_common::kms_key`]'s own lookups make of an identifier.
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

    /// RULE: a cryptographic operation this service performs on a caller's behalf names this
    /// service's own regional endpoint as `kms:ViaService`, which is what a key policy scoped to
    /// a key's use through Amazon Bedrock names.
    ///
    /// The rows differ along the one thing the value varies with: the Region the operation is
    /// performed in.
    #[test]
    fn the_via_service_value_names_this_services_endpoint_in_its_region() {
        for (case, region, expected) in [
            ("the Region of the recorded calls", "us-east-1", "bedrock.us-east-1.amazonaws.com"),
            ("another commercial Region", "eu-west-1", "bedrock.eu-west-1.amazonaws.com"),
            (
                "a Region whose name carries three parts",
                "ap-southeast-4",
                "bedrock.ap-southeast-4.amazonaws.com",
            ),
        ] {
            let actual = via_service(region);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the key is exercised at the endpoint HOLDING it — the Region its own ARN names, the
    /// signed Region for an identifier carrying none — and at no endpoint at all for a key this
    /// emulator does not hold.
    ///
    /// The rows differ along what the rule generalises over: whether the identifier carries a
    /// Region, whose account it names, and whether its Region is a Region label at all.
    #[test]
    fn a_key_is_exercised_at_the_endpoint_that_holds_it() {
        let account = ::engine::emulator_account_id();
        let key = |region: &str, account: &str| {
            format!("arn:aws:kms:{region}:{account}:key/1234abcd-12ab-34cd-56ef-1234567890ab")
        };
        let rows: Vec<(&str, String, Option<&str>)> = vec![
            (
                "an ARN of this account naming its own Region",
                key("eu-west-1", account),
                Some("eu-west-1"),
            ),
            (
                "an ARN whose Region is empty, which the signed Region answers for",
                key("", account),
                Some("us-east-1"),
            ),
            (
                "a bare key id, which carries no Region",
                "1234abcd-12ab-34cd-56ef-1234567890ab".to_string(),
                Some("us-east-1"),
            ),
            (
                "an ARN of another account, which this emulator does not hold",
                key("eu-west-1", "210987654321"),
                None,
            ),
            (
                "an ARN whose Region is no Region label, which the signed Region answers for",
                key("eu-west-1/../x", account),
                Some("us-east-1"),
            ),
        ];
        for (case, identifier, expected) in rows {
            let actual = key_endpoint_region("us-east-1", &identifier);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
