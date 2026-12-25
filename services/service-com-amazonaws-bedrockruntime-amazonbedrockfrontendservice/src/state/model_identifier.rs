// SPDX-License-Identifier: CC0-1.0

//! What a `modelId` this service reads ITSELF has to be spelled like, and why that
//! member's own constraints are not checked at the request boundary.
//!
//! `CountTokens` is the one operation of this model whose `modelId` targets
//! `FoundationModelVersionIdentifier` (`smithy_query(query="operation",
//! operation="CountTokens")`), and AWS refuses a value outside that member's modelled
//! form with the SAME fixed identifier sentence an identifier naming no model earns
//! (`super::INVALID_MODEL_IDENTIFIER_MESSAGE`) — a sentence that names neither the
//! submitted value nor the requirement it broke. The per-member constraint envelope the
//! request boundary renders names both, so the member is excluded from the boundary's
//! check (`skip_validation` on `CountTokensInput`) and read here instead, which is also
//! where the identifier's MEANING is read.

/// The most characters a foundation-model identifier carries: the `@length` maximum of
/// the member's own shape
/// (`smithy_query(query="shape",shape="FoundationModelVersionIdentifier")`).
pub const MAX_FOUNDATION_MODEL_IDENTIFIER_LENGTH: usize = 256;

/// Whether `value` READS as a foundation-model identifier at all: it is inside the
/// length and the character set `FoundationModelVersionIdentifier` publishes
/// (`@length 1..256`, `@pattern ^[a-zA-Z_\.\-/0-9:]+$`,
/// `smithy_query(query="shape",shape="FoundationModelVersionIdentifier")`).
///
/// The SPELLING is all this answers, exactly as
/// `super::reads_as_guardrail_identifier` answers it for a guardrail reference: WHICH
/// model a readable identifier names is the inventory's answer
/// (`super::ComAmazonawsBedrockruntimeAmazonbedrockfrontendserviceState::recognise_model`),
/// and both failures carry the same sentence, so a client cannot tell a malformed
/// identifier from one naming nothing — which is what AWS keeps opaque here.
#[must_use]
pub fn reads_as_foundation_model_identifier(value: &str) -> bool {
    !value.is_empty()
        && value.chars().count() <= MAX_FOUNDATION_MODEL_IDENTIFIER_LENGTH
        && value.chars().all(is_identifier_character)
}

/// Whether `character` is one the identifier's published character set admits.
fn is_identifier_character(character: char) -> bool {
    character.is_ascii_alphanumeric() || matches!(character, '_' | '.' | '-' | '/' | ':')
}
