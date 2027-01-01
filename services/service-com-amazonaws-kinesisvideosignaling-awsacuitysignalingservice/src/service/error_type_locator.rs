// SPDX-License-Identifier: CC0-1.0

//! WHERE a failure of this signaling endpoint names its error SHAPE, and WHICH identity each
//! layer names there.
//!
//! `restJson1` carries a failure's error shape in the `x-amzn-errortype` response header —
//! the header a client of that protocol resolves the shape from — so every failure of this
//! endpoint names one there, in the form the layer that answered names a shape in
//! ([`super::error_type_header`], which owns the FORM and nothing else), and its body carries
//! that shape's own modelled members and nothing else ([`super::rest_json_error_body`], which
//! owns that rule and the layers it is applied at).
//!
//! RULE: the identity named in that header is always a shape THIS MODEL declares, whichever
//! layer of this endpoint raised the failure, because that header is the only thing a client
//! generated from this model classifies the failure by: a name the model does not declare
//! resolves to no shape at all, so it falls through every typed branch and a caller cannot tell
//! a permanently invalid argument from throttling or an authorization failure on the same
//! status.
//!
//! Which shape each class is, then:
//!
//! * a value this service's code cannot use is [`super::channel_refusal::INVALID_ARGUMENT`];
//! * a channel the registry does not hold is the handler's `ResourceNotFoundException`;
//! * a request the framework's constraint walk refused is worded by
//!   [`super::EmulatedService::override_refusal`] in the shape this model declares for that
//!   class;
//! * a body refused by the shared validator every operation is served behind
//!   ([`super::body_rejection`]) — a member outside its modelled `@length`, a value outside an
//!   enumerated type's value set — is that same `InvalidArgumentException`, "The value for this
//!   input parameter is invalid", announced with the fixed sentence that layer states.
//!
//! So ONE logical failure — a value of a modelled member the endpoint will not accept — keeps
//! ONE shape, whichever layer of this endpoint notices it first, which is what a client
//! branching on the code needs; the layers differ in what they can SAY about the value (the
//! shared validator names neither the member nor the limit) and in the FORM they name that
//! shape in ([`super::error_type_header`]), not in what they are.
//!
//! No shape name is written out here: each is its model's, named through
//! [`super::channel_refusal`] or through the handlers' own modelled errors.
