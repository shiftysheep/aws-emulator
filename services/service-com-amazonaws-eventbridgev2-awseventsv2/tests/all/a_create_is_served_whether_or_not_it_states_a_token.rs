// SPDX-License-Identifier: CC0-1.0

//! Retired: the rule this suite drove — that whether a request states `ClientToken` decides
//! nothing about whether a create is SERVED — is not this service's rule. Recorded on the wire,
//! whether the member is stated decides the answer to a create of a resource ON an event bus,
//! which is refused `400` `InvalidInputException` for the member when the request states none of
//! it, from the request alone and ahead of the bus it names; the create of the event bus itself is
//! served without one.
//!
//! The rule and the cases that drive it live in `crate::an_idempotency_token_is_required`, with
//! the bus create's own half in `crate::a_bus_create_states_no_idempotency_token`.
//!
//! What the token a create DOES state decides — replay — lives in
//! `crate::a_create_replays_only_under_the_token_it_states`, and the whole success body a served
//! create answers in `crate::a_tokenless_create_reports_the_whole_minted_bus`.
