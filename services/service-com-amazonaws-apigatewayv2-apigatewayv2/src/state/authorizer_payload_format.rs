// SPDX-License-Identifier: CC0-1.0

//! Which `AuthorizerPayloadFormatVersion` an authorizer may carry, and the sentence each
//! refusal of that member carries.
//!
//! A module of its own under [`crate::state`], because every writer of an authorizer —
//! `CreateAuthorizer`, `UpdateAuthorizer` and `ImportApi` — holds the member to this one rule
//! through the configuration gate they share ([`super::validate_authorizer_config`]), so the
//! three cannot disagree about which versions exist or about the words a refusal carries.
//! [`crate::state`] re-exports every public item here.
//!
//! # What the member may say
//!
//! The member "specifies the format of the payload sent to an HTTP API Lambda authorizer.
//! Required for HTTP API Lambda authorizers. Supported values are 1.0 and 2.0"
//! (`CreateAuthorizer$AuthorizerPayloadFormatVersion`). So:
//!
//! * a Lambda authorizer of an HTTP api — `AuthorizerType` `REQUEST` there — has to state one,
//!   because the format is what shapes the event that authorizer is invoked with and this
//!   service has no default to send it under ([`PAYLOAD_FORMAT_VERSION_REQUIRED_MESSAGE`]);
//! * whatever api states it, the value has to NAME one of the two formats
//!   ([`AUTHORIZER_PAYLOAD_FORMAT_VERSIONS`]) — a value that names neither asks for a payload
//!   shape this service cannot send, which is refused as the unsupported version it is
//!   ([`unsupported_payload_format_version_message`]).
//!
//! The catalog is the member's own documentation rather than a modelled constraint:
//! `StringWithLengthBetween1And64` carries no pattern, so nothing but that sentence says which
//! values exist. A value is matched EXACTLY as the catalog spells it — a format written with
//! its minor part dropped, with a prefix, or with a third component added names none of the two
//! payload shapes this service knows how to build.

use super::*;

/// The `AuthorizerPayloadFormatVersion` values the service accepts, in the order the member's
/// own sentence lists them ("Supported values are 1.0 and 2.0",
/// `CreateAuthorizer$AuthorizerPayloadFormatVersion`).
pub const AUTHORIZER_PAYLOAD_FORMAT_VERSIONS: &[&str] = &["1.0", "2.0"];

/// The sentence a value naming no format at all is refused with, for the `version` the request
/// stated.
///
/// Fixed text around that one variable part, which is the value the REQUEST wrote, copied as it
/// wrote it: what the refusal reports is that THIS version has no payload this service can send
/// an authorizer, so the version asked for is the whole of what the sentence has to name — not
/// the catalog, which the member's own documentation already publishes.
pub fn unsupported_payload_format_version_message(version: &str) -> String {
    format!("AuthorizerPayloadFormatVersion {version} is not supported")
}

/// `Ok(())`, or the sentence the `AuthorizerPayloadFormatVersion` a request stated is refused
/// with — the message for the operation's `BadRequestException`.
///
/// The module header's two clauses, in the order the service applies them: the member a Lambda
/// authorizer of an HTTP api cannot be created without, then the value naming no format at all,
/// which is refused for an authorizer of any type on an api of either protocol — a member the
/// api has no use for still cannot name a format that does not exist.
pub fn validate_authorizer_payload_format_version(
    protocol_type: &str,
    authorizer_type: &str,
    payload_format_version: Option<&str>,
) -> Result<(), String> {
    if authorizer_type == AUTHORIZER_TYPE_REQUEST
        && protocol_type != WEBSOCKET_PROTOCOL_TYPE
        && payload_format_version.is_none_or(str::is_empty)
    {
        return Err(payload_format_version_required_message(protocol_type));
    }
    if let Some(version) = payload_format_version {
        if !AUTHORIZER_PAYLOAD_FORMAT_VERSIONS.contains(&version) {
            return Err(unsupported_payload_format_version_message(version));
        }
    }
    Ok(())
}

/// The sentence a Lambda authorizer created on an api of `protocol_type` with no payload format
/// at all is refused with: "Required for HTTP API Lambda authorizers"
/// (`CreateAuthorizer$AuthorizerPayloadFormatVersion`), so what the refusal states is the
/// member, the authorizer type that requires it and the protocol of the api asked to hold it.
fn payload_format_version_required_message(protocol_type: &str) -> String {
    format!(
        "AuthorizerPayloadFormatVersion is required for an authorizer of type \
         {AUTHORIZER_TYPE_REQUEST} on an API whose ProtocolType is {protocol_type}"
    )
}
