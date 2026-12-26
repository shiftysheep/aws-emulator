// SPDX-License-Identifier: CC0-1.0

//! Retired: the rule this suite drove — that a request stating the idempotency token not at all
//! is SERVED, the call being idempotent on no token — is NOT this service's rule. The recorded
//! wire REFUSES such a call: every call whose input declares `ClientToken` requires the request
//! to state it, and one that states none earns the modelled `InvalidInputException` and the whole
//! `Message` "ClientToken is required", decided from the request alone and so ahead of any
//! resource the request names.
//!
//! The rule, and the cases that drive it over every call whose input declares the member — the
//! three creates and the rotation of a webhook credential — live in
//! `crate::an_idempotency_token_is_required`.
//!
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and the envelope a value outside them earns; and `crate::modelled_input_refusal` keeps
//! the refusals the model's own constraints declare.
