// SPDX-License-Identifier: CC0-1.0

//! The idempotency token a call of this service that declares one takes, and what a request
//! stating none of it is answered with.
//!
//! Every create of this service declares `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), as does the rotation of a webhook credential. The model
//! does not mark the member `@required`, so the MODEL refuses nothing for its absence and this
//! front door — which states the model's rules and no others — delegates such a request to the
//! handler that takes it. What that handler then answers is the service's own requirement: a
//! call that is idempotent on a token is refused when the request states none, with the
//! modelled `InvalidInputException` naming the member
//! ([`super::stated_client_token`]), decided from the request alone and so ahead of
//! any state and of any resource the request names. What a STATED value decides — replay — is
//! `crate::state::idempotency_token_of`, so no two handlers can disagree about either half.
//!
//! A value the member DOES state is held to the member's own constraints: one outside its
//! `@length` or its `@pattern` — the empty string among them — is refused by those constraints at
//! the input-validation front door, in the constraint envelope every other bad value is stated in
//! ([`super::validation`]).
//!
//! The token a request states then decides replay: a retry carrying the token of an earlier call
//! replays that call's resource, and one carrying it with other parameters is the mismatch the
//! model names.
