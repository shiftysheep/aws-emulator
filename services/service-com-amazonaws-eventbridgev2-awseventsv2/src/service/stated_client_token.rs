// SPDX-License-Identifier: CC0-1.0

//! What a request that STATES no idempotency token does, and does not, cost the call it is.
//!
//! The member is `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), declared on the input of the three creates — of an event
//! bus, of an EventSource and of a subscriber — and of the rotation of a webhook credential
//! (`smithy_query(query="operation", operation="CreateEventBus")`). The model marks it
//! `@required` on none of them, so what a request stating the member not at all earns is not the
//! model's to say. Recorded behaviour is, and it splits by the resource the call is about:
//!
//! * a create of a resource ON an event bus — an EventSource, a subscriber — is REFUSED for the
//!   member: `InvalidInputException` (`@httpError` 400) stating the member's own name, decided
//!   from the request alone and therefore ahead of the bus the request names, so such a create
//!   naming a bus that is not there is refused for the member rather than for the bus;
//! * a create of the event bus ITSELF is SERVED without one, and mints the bus it would have
//!   minted with a token.
//!
//! Both readings live in one place, `crate::state::absent_idempotency_token_fault` beside
//! `crate::state::idempotency_token_of`, so no two handlers can disagree about either.
//!
//! What the absence costs a call that IS served is REPLAY, and nothing else. A resource minted
//! under no token carries no token to be matched against, so no later call replays it: a repeat of
//! a tokenless create is the name collision the model declares (`ResourceAlreadyExistsException`)
//! rather than the earlier resource handed back again.
//!
//! A value the member DOES state is held to the member's own constraints: one outside its
//! `@length` or its `@pattern` — the empty string among them — is refused by those constraints at
//! the input-validation front door, in the constraint envelope every other bad value is stated in
//! ([`super::validation`]), which is the refusal a STATED value earns.
