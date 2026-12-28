// SPDX-License-Identifier: CC0-1.0

//! Retired: this suite's cases live in `crate::an_idempotency_token_is_required` and
//! `crate::idempotency_token_value_boundary`, which pin the whole rule about this service's
//! `ClientToken` member.
//!
//! A create of a resource ON an event bus is REFUSED when the request states the member not at
//! all — recorded behaviour requires it on the wire there — while the create of the event bus
//! itself is served without one (`crate::a_bus_create_states_no_idempotency_token`). A request
//! stating a value the member cannot carry — one of zero length among them, which its own
//! `@length` 1..64 and `@pattern` exclude — is refused in AWS's constraint envelope instead.
//! `crate::modelled_input_refusal` keeps the refusals the model's own constraints declare.
