// SPDX-License-Identifier: CC0-1.0

//! Whether the Key Management Service key a `kmsKeyId` names EXISTS — the question the one
//! operation that accepts that member asks before it mints a workspace under it.
//!
//! `KmsKeyId` is constrained only by length and pattern (`@length(1, 2048)`,
//! `^[a-zA-Z0-9:/_-]+$`, `smithy_query(query="shape",shape="KmsKeyId")`), and the member is
//! "The ID or ARN of the Key Management Service key to use for encrypting workspace data"
//! (`smithy_query(query="doc",shape="CreateWorkspaceRequest",member="kmsKeyId")`) — so whether
//! the value names a key at all is not a boundary check. It is resolved against AWS KMS, the
//! component that OWNS keys, and a value KMS holds no key for is refused with the modelled
//! `ValidationException` BEFORE the workspace is minted: a workspace reported as encrypting its
//! data under a key that does not exist could never be served, and the refusal belongs on the
//! call that can still be corrected rather than on every later read of the workspace.
//!
//! The resolution itself is [`::service_common::kms_key::key_is_absent`], the tree's one
//! reading of a key identifier against KMS, so what this service refuses on is grounded in what
//! KMS ANSWERED: a key of another account, an answer that is about KMS rather than about the
//! key, an answer this emulator could not read and an emulator with no KMS mounted to ask
//! establish nothing, and the create goes through. That is the bar the rest of this service's
//! cross-service resolutions are held to.

use crate::ops::types::ValidationException;

/// The `ValidationExceptionReason` this refusal states.
///
/// Source: `smithy_query(query="shape", shape="ValidationExceptionReason")` — the value set is
/// `["CANNOT_PARSE", "FIELD_VALIDATION_FAILED", "OTHER", "UNKNOWN_OPERATION"]`, and
/// `ValidationException$reason`, which carries one of them, is `@required`. `OTHER` is the one
/// that fits a value no declared constraint refused: the member's own `@length` and `@pattern`
/// are satisfied and the fault is that the key is not there.
const VALIDATION_REASON_OTHER: &str = "OTHER";

/// The fixed text the sentence a `kmsKeyId` naming no key is refused with opens with; the
/// identifier the request supplied follows it, and [`KMS_KEY_NOT_FOUND_SUFFIX`] closes it.
pub const KMS_KEY_NOT_FOUND_PREFIX: &str = "KMS key";

/// The fixed text that sentence closes with.
pub const KMS_KEY_NOT_FOUND_SUFFIX: &str = "not found";

/// The sentence a `kmsKeyId` naming a key KMS holds none of is refused with.
///
/// Fixed text for the error class around the ONE variable part — the key identifier exactly as
/// the request supplied it, in whichever of the forms the member admits it was written (a key
/// id, a key ARN, an alias, an alias ARN).
#[must_use]
pub fn kms_key_not_found_message(identifier: &str) -> String {
    format!("{KMS_KEY_NOT_FOUND_PREFIX} {identifier} {KMS_KEY_NOT_FOUND_SUFFIX}")
}

/// The refusal a request naming a key that does not exist earns, or `None` when the value names
/// a key KMS answered for (or the request names no key at all).
///
/// `request_region` is the Region the call was signed for; which Region the key is looked for in
/// is [`::service_common::kms_key::key_is_absent`]'s reading of the identifier — an id or an
/// alias is resolved where the call was signed for, an ARN at the endpoint it names.
///
/// `reason` is `OTHER` rather than `FIELD_VALIDATION_FAILED`, and there is no `fieldList`: the
/// value satisfies every constraint the member declares and the fault is that it resolves to
/// nothing, which is not a member whose value failed a declared constraint.
pub async fn unresolved_kms_key(
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    request_region: &str,
    kms_key_id: Option<&str>,
) -> Option<ValidationException> {
    let identifier = kms_key_id.filter(|value| !value.is_empty())?;
    if !::service_common::kms_key::key_is_absent(ctx, request_region, identifier).await {
        return None;
    }
    Some(ValidationException {
        message: kms_key_not_found_message(identifier),
        reason: VALIDATION_REASON_OTHER.to_string(),
        field_list: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: the sentence is the class's fixed text around the identifier the request
    /// supplied, whichever form it was written in.
    ///
    /// The rows span the forms `KmsKeyId` admits — a key id, a key ARN, an alias and an alias
    /// ARN — since the variable part is the value verbatim and nothing of it is re-rendered.
    #[test]
    fn the_sentence_names_the_identifier_the_request_supplied() {
        let rows: [(&str, &str); 4] = [
            ("a key id", "12345678-1234-1234-1234-123456789012"),
            (
                "a key ARN",
                "arn:aws:kms:eu-west-1:123456789012:key/12345678-1234-1234-1234-123456789012",
            ),
            ("an alias", "alias/dashboards"),
            (
                "an alias ARN",
                "arn:aws:kms:eu-west-1:123456789012:alias/dashboards",
            ),
        ];
        for (case, identifier) in rows {
            let stated = kms_key_not_found_message(identifier);
            assert_eq!(
                stated,
                format!("KMS key {identifier} not found"),
                "case {case:?}: expected the class's sentence, got {stated:?}"
            );
        }
    }
}
