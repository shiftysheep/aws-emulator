// SPDX-License-Identifier: CC0-1.0

//! How this endpoint answers a FAILURE: which document the body carries, and which class a
//! refused credential is stated in.
//!
//! Every operation of this API is an OAuth 2.0 endpoint. Two things follow for a failure, and
//! both are rules the tree already owns — this module only states that this service takes
//! them, and names the one thing that is its own (the codes below):
//!
//! * the BODY of a failure carries the error shape's own modelled members and nothing else —
//!   `error` and `error_description` for a modelled error of this service, the `message` of a
//!   failure the framework renders — because `restJson1` conveys the SHAPE in the
//!   `x-amzn-ErrorType` response header, where a client generated from this model resolves it
//!   from. [`::service_common::rest_json_error_body`] is that rule over the codec a modelled
//!   error is written by, and [`::service_common::error_type_locator::ServedErrorBodyDefinition`]
//!   over the errors the framework renders before a handler is reached, so this service holds
//!   one of each rather than a copy of either;
//! * a credential the emulator's own authentication layer refuses is stated in the classes an
//!   AWS identity endpoint names, not in that layer's generic codes
//!   ([`::service_common::authentication_refusal`], which owns the rule that turns one verdict
//!   into one class and one sentence). WHICH codes those are is the service's own, and is
//!   [`AUTHENTICATION_REFUSAL`].
//!
//! Nothing here reads a credential, a secret or any state, and nothing the caller sent is
//! echoed back.

use ::service_common::authentication_refusal::{
    AuthenticationRefusalDefinition, StatedAuthenticationRefusal,
};
use ::service_common::error_type_locator::ServedErrorBodyDefinition;

/// What this service calls the authentication failures the emulator's own layer refuses a
/// request with: the codes of the JSON-protocol identity services, which is the vocabulary
/// this `restJson1` endpoint answers in. `InvalidSignatureException` is a signature that does
/// not verify under a credential that DID resolve, `UnrecognizedClientException` a key id or
/// security token that resolves to no credential at all.
///
/// A request that presented NO credential names no class here (`missing_credential: None`):
/// which answer such a request gets is this endpoint's own question, and it keeps the one the
/// layer already gives it rather than being told the key it did not send is unknown.
pub const AUTHENTICATION_REFUSAL: StatedAuthenticationRefusal = StatedAuthenticationRefusal {
    unresolved_credential: "UnrecognizedClientException",
    signature_mismatch: "InvalidSignatureException",
    missing_credential: None,
};

/// This service's model-derived half, wrapped in the two seams above: the authentication
/// refusal stated in [`AUTHENTICATION_REFUSAL`]'s codes, and every error the framework renders
/// answered in this endpoint's own document.
pub type Definition<Eng> =
    ServedErrorBodyDefinition<AuthenticationRefusalDefinition<crate::ServiceDefinition<Eng>>>;

/// Build that definition over the generated entry, which the service's constructor holds.
pub fn definition<Eng: Send + Sync + 'static>(
    entry: crate::ServiceDefinition<Eng>,
) -> Definition<Eng> {
    ServedErrorBodyDefinition::new(AuthenticationRefusalDefinition::new(
        entry,
        AUTHENTICATION_REFUSAL,
    ))
}
