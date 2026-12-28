// SPDX-License-Identifier: CC0-1.0

//! Moved: what this service's creates do with `ClientToken` is pinned by
//! `crate::an_idempotency_token_is_required`, which is where the rule lives, beside
//! `crate::idempotency_token_value_boundary` for the values that member may carry.
//!
//! A create of a resource ON an event bus is REFUSED when the request states the member not at
//! all — recorded behaviour requires it on the wire there, whatever the model's optional marking
//! and its client-side default say — while the create of the event bus itself is served without
//! one (`crate::a_bus_create_states_no_idempotency_token`). A value the member DOES state is
//! refused in the constraint envelope its own `@length` 1..64 and `@pattern` put a value they
//! exclude in.
