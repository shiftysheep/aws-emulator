// SPDX-License-Identifier: CC0-1.0

//! Retired: the rule this suite drove — that a request stating `ClientToken` not at all is SERVED
//! whatever it creates — is not this service's rule. Recorded on the wire, a create of a resource
//! ON an event bus refuses a request that states none of the member, `400`
//! `InvalidInputException`, from the request alone and ahead of the bus the request names; the
//! create of the event bus itself is served without one and pays for the absence in replay alone.
//!
//! The rule, and the cases that drive it over the creates made on a bus, live in
//! `crate::an_idempotency_token_is_required`; the bus create's own half is
//! `crate::a_bus_create_states_no_idempotency_token`.
//!
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and the envelope a value outside them earns; what a stated token REPLAYS lives in
//! `crate::a_create_replays_only_under_the_token_it_states`.
