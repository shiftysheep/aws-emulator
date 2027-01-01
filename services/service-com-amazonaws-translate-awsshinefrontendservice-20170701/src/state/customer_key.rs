// SPDX-License-Identifier: CC0-1.0

//! The CUSTOMER MANAGED KEY a request names for the data this service keeps for
//! it: the authorization this service takes on that key before it creates the
//! resource, and the server-side encryption every object it then writes for that
//! resource is sealed with.
//!
//! Three operations of this service take an `EncryptionKey` — the terminology
//! import, the parallel data create and the batch job's `OutputDataConfig` — and
//! each means the same thing by it: "the encryption key used to encrypt this
//! object" (`smithy_query shape=EncryptionKey`). Two consequences follow from
//! that one meaning, and both live here so no two operations can decide them
//! differently:
//!
//! * EVERY object written for such a resource is sealed with SSE-KMS under the
//!   key the request named ([`sealed_under`]) rather than with the store's own
//!   default encryption, so a client reading an object's encryption back sees
//!   the key the request asked for;
//! * a key this service would have to encrypt UNDER has to admit the use first,
//!   and the authorization for that use is a KMS grant ([`take_key_grant`]) —
//!   taken before the resource exists, so a key KMS will not grant on leaves no
//!   resource behind, and retired again when the resource is deleted
//!   ([`retire_key_grant`]).
//!
//! KMS is reached over the emulator's own in-process callback, through the tree's
//! ONE reading of a key identifier (`service_common::kms_key`), so the key an
//! alias or a bare key id names is resolved in the same Region every other
//! question about a key is. Only an answer KMS gave ABOUT THE KEY refuses a
//! create: an emulator with no KMS mounted beside this service, a fault and a
//! throttle each establish nothing, and a create judged on nothing is a create
//! this service lets through.

use crate::ops::types::{EncryptionKey, InvalidParameterValueException};

/// `EncryptionKeyType`'s single value, the one kind of key an `EncryptionKey`
/// names (`crate::ops::types::ENCRYPTION_KEY_TYPE_VALUES`).
pub const KMS_KEY_TYPE: &str = "KMS";

/// The key `encryption_key` names, as the request spelled it — and `None` where
/// it names none: an absent member, a type that is not [`KMS_KEY_TYPE`], and an
/// empty identifier, which names no key rather than a missing one.
#[must_use]
pub fn named_key(encryption_key: Option<&EncryptionKey>) -> Option<&str> {
    encryption_key
        .filter(|key| key.r#type == KMS_KEY_TYPE)
        .map(|key| key.id.as_str())
        .filter(|id| !id.is_empty())
}

/// One object write, sealed under the customer managed key `key` names.
///
/// The ONE place this service applies a resource's `EncryptionKey` to a write, so
/// every object it writes for one resource is sealed alike: server-side
/// encryption with KMS keys, naming that key, which is what makes a reader of the
/// object report `aws:kms` and the key rather than the store's own default
/// encryption. A write for a resource that named no key is left as it was — the
/// store then applies whatever default the bucket carries.
///
/// The identifier is passed to the store as the request spelled it: the object
/// store resolves it to the one key it names, whichever of the forms
/// `EncryptionKeyID`'s pattern admits the request used (a key ARN, a bare key id,
/// an alias), and what it reports back is that key.
#[must_use]
pub fn sealed_under(
    request: ::aws_sdk_s3::operation::put_object::builders::PutObjectFluentBuilder,
    key: Option<&str>,
) -> ::aws_sdk_s3::operation::put_object::builders::PutObjectFluentBuilder {
    match key {
        Some(key) => request
            .server_side_encryption(::aws_sdk_s3::types::ServerSideEncryption::AwsKms)
            .ssekms_key_id(key),
        None => request,
    }
}

/// How a create whose customer managed key KMS would not authorize this service
/// on is refused: the fixed sentence of the class, and the key the REQUEST named
/// as its one variable part.
///
/// The create needs a grant on the key to encrypt anything under it, so what the
/// caller is told is that the grant could not be created — the key is named as
/// the request spelled it, because that is the parameter value the caller has to
/// change.
#[must_use]
pub fn unable_to_create_grant(key: &str) -> InvalidParameterValueException {
    InvalidParameterValueException {
        message: Some(format!("Unable to create Grant for the KMS key {key}")),
    }
}

/// The grant this service holds on one resource's customer managed key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeyGrant {
    /// The key the grant was taken on, as KMS reports it: a grant names its key
    /// by that key's own ARN, which is also what retires it.
    pub key_arn: String,
    /// The id KMS minted for the grant, which is what retires it.
    pub grant_id: String,
}

/// The operations the grant permits: the two an envelope encryption of this
/// resource's data performs — a data key is minted under the key and the data is
/// sealed with it, and reading the data back decrypts that data key — as
/// `GrantOperation` names them (`smithy_query(query="shape",shape="GrantOperation",
/// model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`).
const GRANT_OPERATIONS: [&str; 2] = ["Decrypt", "GenerateDataKey"];

/// Take the grant the resource `resource_arn` needs on the key `key_id` names,
/// for one resource of this service.
///
/// `Ok(Some(grant))` is the grant KMS minted; `Ok(None)` is every answer that
/// establishes nothing (see the module docs), so an emulator with no KMS beside
/// this one creates the resource as it stands rather than refusing it on evidence
/// it does not have; `Err` is the cause KMS stated, for the operator's record —
/// what the CALLER is told is [`unable_to_create_grant`], because whichever way
/// the key refused the grant the resource cannot be created.
///
/// `grant_name` makes the call IDEMPOTENT: "you can retry a `CreateGrant` request
/// with identical parameters; if the grant already exists, the original `GrantId`
/// is returned without creating a new grant"
/// (`smithy_query(query="doc",shape="CreateGrantRequest",member="Name",
/// model_path="services/service-com-amazonaws-kms-trentservice/smithy-model/com-amazonaws-kms-trentservice.json")`),
/// so re-creating one resource under one key does not pile grants onto it.
///
/// Call it with NO store of this service held: it awaits.
pub async fn take_key_grant(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    key_id: &str,
    grant_name: &str,
    resource_arn: &str,
) -> Result<Option<KeyGrant>, String> {
    // The key is RESOLVED first: a grant names the key it was taken on by that
    // key's own ARN, while the member admits an alias and a bare key id beside
    // it. The read is the tree's one reading of a key identifier, so the key is
    // resolved in the Region it lives in.
    let described = match ::service_common::kms_key::described_key(ctx, region, key_id).await {
        ::service_common::kms_key::KeyAnswer::Described(described) => described,
        // KMS stated this account and Region hold no key the identifier resolves
        // to, so there is no key to take a grant on and nothing to encrypt the
        // resource's data under.
        ::service_common::kms_key::KeyAnswer::Absent => {
            return Err(format!("KMS holds no key for {key_id}"))
        }
        ::service_common::kms_key::KeyAnswer::Unknown => return Ok(None),
    };
    let key_arn = described.key_arn;
    // The grant is taken at the endpoint HOLDING the key, which is the Region
    // that key's own ARN names.
    let key_region = ::service_common::arn::parse(&key_arn)
        .and_then(|arn| ::service_common::arn::region_label(arn.region))
        .unwrap_or(region);
    let Some(client) = ::service_common::kms_key::kms_client(ctx, key_region) else {
        return Ok(None);
    };
    let mut request = client
        .create_grant()
        .key_id(&key_arn)
        .name(grant_name)
        // The identity the grant permits is this service itself, at the endpoint
        // holding the key — it is not the caller's to choose — and "when you
        // specify a GranteeServicePrincipal, you must also specify a SourceArn
        // grant constraint. In addition, you must specify either a
        // RetiringPrincipal or a RetiringServicePrincipal"
        // (`smithy_query(query="doc",shape="CreateGrantRequest",
        // member="GranteeServicePrincipal")`). The principal that takes the
        // authorization back is the one it was taken for, since deleting the
        // resource is what retires it.
        .grantee_service_principal(service_principal(key_region))
        .retiring_service_principal(service_principal(key_region))
        .constraints(
            ::aws_sdk_kms::types::GrantConstraints::builder()
                // The resource the grant was taken for, which confines the key's
                // use to that resource and nothing else.
                .source_arn(resource_arn)
                .build(),
        );
    for operation in GRANT_OPERATIONS {
        request = request.operations(::aws_sdk_kms::types::GrantOperation::from(operation));
    }
    let created = match request.send().await {
        Ok(created) => created,
        Err(error) => {
            return match answered_about_the_key(&error) {
                Some(stated) => Err(stated),
                None => Ok(None),
            }
        }
    };
    match created.grant_id {
        Some(grant_id) if !grant_id.is_empty() => Ok(Some(KeyGrant { key_arn, grant_id })),
        // A grant KMS reported without an id is one nothing can retire, so it is
        // not recorded as one this resource holds.
        _ => {
            ::tracing::warn!(
                key_arn = ?key_arn,
                "KMS reported no GrantId for the grant this resource needs on its key"
            );
            Ok(None)
        }
    }
}

/// Retire `grant`, at the endpoint holding its key.
///
/// Best effort and reported nowhere: the resource it was taken for is gone either
/// way, and a grant KMS no longer holds — one a key owner revoked, one on a key
/// whose deletion is scheduled — is already retired as far as this service is
/// concerned.
///
/// Call it with NO store of this service held: it awaits.
pub async fn retire_key_grant(
    ctx: &smithy_server_runtime::OperationContext<'_>,
    region: &str,
    grant: &KeyGrant,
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
        ::tracing::debug!(
            key_arn = ?grant.key_arn,
            error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
            "the KMS grant this resource held could not be retired"
        );
    }
}

/// The principal this service presents to KMS, for the Region the key lives in:
/// this service's own regional endpoint name, which is the form an Amazon Web
/// Services service is named by as a grantee.
fn service_principal(region: &str) -> String {
    format!("{}.{region}.amazonaws.com", super::ARN_SERVICE)
}

/// How one failed `kms:CreateGrant` is read: an answer KMS gave with a CLIENT
/// status is its judgement of a request that is entirely about the key, reported
/// as the class and the sentence it answered, and `None` for everything that
/// establishes nothing about the key (see the module docs). A 5xx is about KMS
/// rather than about the key, whatever code travels with it.
fn answered_about_the_key(
    error: &::aws_sdk_kms::error::SdkError<
        ::aws_sdk_kms::operation::create_grant::CreateGrantError,
        ::aws_smithy_runtime_api::client::orchestrator::HttpResponse,
    >,
) -> Option<String> {
    use ::aws_sdk_kms::error::ProvideErrorMetadata;

    let answered = error
        .raw_response()
        .is_some_and(|response| response.status().is_client_error());
    // The front door's OWN refusal of a call that reached no service — an
    // emulator with no KMS mounted beside this one — is not KMS answering about
    // the key, whatever status it carries.
    let reached_nothing = error
        .raw_response()
        .and_then(|response| response.body().bytes())
        .is_some_and(::service_common::in_process_refusal::is_transport_refusal);
    let code = ProvideErrorMetadata::code(error).unwrap_or_default();
    if answered && !reached_nothing && !code.is_empty() {
        let stated = ProvideErrorMetadata::message(error).unwrap_or_default();
        return Some(format!("{code}: {stated}"));
    }
    // Visible to an operator: an answer nothing can be read from is not a
    // judgement about the key, so without this line it would be
    // indistinguishable from a key that was granted on.
    ::tracing::warn!(
        error = %::aws_smithy_types::error::display::DisplayErrorContext(error),
        "KMS gave no answer about this key, so no grant was taken for this resource"
    );
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: an `EncryptionKey` names a customer managed key only when it
    /// declares the one type the model admits and carries an identifier; the
    /// identifier is then taken as the request spelled it, in any of the forms
    /// `EncryptionKeyID`'s pattern admits.
    ///
    /// The rows differ along what the rule generalises over: whether the member
    /// is there at all, the TYPE it declares, and the FORM and emptiness of the
    /// identifier.
    #[test]
    fn only_a_kms_encryption_key_with_an_identifier_names_a_key() {
        let key = |r#type: &str, id: &str| EncryptionKey {
            r#type: r#type.to_string(),
            id: id.to_string(),
        };
        // (case, the member, the key it names)
        let rows: Vec<(&str, Option<EncryptionKey>, Option<&str>)> = vec![
            ("no encryption key at all", None, None),
            (
                "a key ARN",
                Some(key(
                    KMS_KEY_TYPE,
                    "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab",
                )),
                Some("arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab"),
            ),
            (
                "a bare key id",
                Some(key(KMS_KEY_TYPE, "1234abcd-12ab-34cd-56ef-1234567890ab")),
                Some("1234abcd-12ab-34cd-56ef-1234567890ab"),
            ),
            (
                "an alias",
                Some(key(KMS_KEY_TYPE, "alias/translate-terms")),
                Some("alias/translate-terms"),
            ),
            (
                "an empty identifier",
                Some(key(KMS_KEY_TYPE, "")),
                None,
            ),
            (
                "a type this service does not encrypt under",
                Some(key("AES256", "1234abcd-12ab-34cd-56ef-1234567890ab")),
                None,
            ),
        ];
        for (case, encryption_key, expected) in rows {
            let named = named_key(encryption_key.as_ref());
            assert_eq!(
                named, expected,
                "case {case:?}: expected {expected:?}, got {named:?}"
            );
        }
    }

    /// RULE: the refusal of a create whose key KMS would not grant on states the
    /// class's fixed sentence with the key the request named as its one variable
    /// part. The rows differ along the FORM that identifier took.
    #[test]
    fn the_grant_refusal_names_the_key_the_request_asked_for() {
        for (case, key) in [
            (
                "a key ARN",
                "arn:aws:kms:us-east-1:000000000000:key/1234abcd-12ab-34cd-56ef-1234567890ab",
            ),
            ("a bare key id", "1234abcd-12ab-34cd-56ef-1234567890ab"),
            ("an alias", "alias/translate-terms"),
        ] {
            let refusal = unable_to_create_grant(key);
            let expected = format!("Unable to create Grant for the KMS key {key}");
            assert_eq!(
                refusal.message.as_deref(),
                Some(expected.as_str()),
                "case {case:?}: expected {expected:?}, got {:?}",
                refusal.message
            );
        }
    }

    /// RULE: the principal this service presents to KMS is its own regional
    /// endpoint name, in the Region the key lives in. The rows differ along that
    /// Region.
    #[test]
    fn the_grantee_is_this_services_endpoint_in_the_keys_region() {
        for (case, region, expected) in [
            ("the signing region", "us-east-1", "translate.us-east-1.amazonaws.com"),
            ("another region", "eu-west-2", "translate.eu-west-2.amazonaws.com"),
            (
                "a region of another partition",
                "cn-north-1",
                "translate.cn-north-1.amazonaws.com",
            ),
        ] {
            let stated = service_principal(region);
            assert_eq!(
                stated, expected,
                "case {case:?}: expected {expected:?}, got {stated:?}"
            );
        }
    }
}
