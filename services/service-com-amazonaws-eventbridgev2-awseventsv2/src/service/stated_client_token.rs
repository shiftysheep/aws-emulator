// SPDX-License-Identifier: CC0-1.0

//! What a request that STATES no idempotency token does, and does not, cost the call it is.
//!
//! The member is `ClientToken` (`@idempotencyToken`, `@length` 1..64,
//! `@pattern ^[\u{0021}-\u{007E}]+$`), declared on the input of the three creates — of an event
//! bus, of an EventSource and of a subscriber — and of the rotation of a webhook credential
//! (`smithy_query(query="operation", operation="CreateEventBus")`). The model marks it
//! `@required` on none of them, so what a request stating the member not at all earns is not the
//! model's to say. Recorded behaviour is, and it is ONE answer for every one of them: the call is
//! SERVED. A create stating no token is idempotent on nothing, so it mints its resource and a
//! repeat of it mints a second one or collides on the name it already took; a call that creates no
//! resource — the rotation of a webhook credential — is answered by the resource it names either
//! way.
//!
//! That reading lives in one place, `crate::state::idempotency_token_of`, so no two handlers can
//! disagree about it.
//!
//! What a STATED token is required FOR is REPLAY: a retry carrying the token of an earlier call
//! replays that call's resource, and one carrying it with other parameters is the mismatch the
//! model names.
//!
//! A value the member DOES state is held to the member's own constraints: one outside its
//! `@length` or its `@pattern` — the empty string among them — is refused by those constraints at
//! the input-validation front door, in the constraint envelope every other bad value is stated in
//! ([`super::validation`]), which is the refusal a STATED value earns.
