// SPDX-License-Identifier: CC0-1.0

//! Retired: the rule this suite drove — that every call whose input declares `ClientToken`
//! REQUIRES the request to state it — is not this service's rule. The model marks the member
//! `@idempotencyToken` and `@required` on no operation, so its absence refuses nothing: such a
//! call is served and is simply idempotent on no token.
//!
//! The rule, and the cases that drive it over every call whose input declares the member — the
//! three creates and the rotation of a webhook credential — live in
//! `crate::a_call_omitting_the_idempotency_token_is_served`.
//!
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and the envelope a value outside them earns; what a stated token REPLAYS lives in
//! `crate::a_create_replays_only_under_the_token_it_states`.
