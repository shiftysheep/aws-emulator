// SPDX-License-Identifier: CC0-1.0

//! Retired: the rule this suite drove — that this service REQUIRES `ClientToken` on every call
//! whose input declares it, refusing a request that states that member not at all with the
//! modelled `InvalidInputException` and the whole `Message` "ClientToken is required" — is NOT
//! this service's rule. The recorded wire SERVES such a request: the model does not mark the
//! member `@required` and documents it as one a code-generated client fills in, so a call that
//! states none is simply idempotent on no token.
//!
//! The rule, and the cases that drive it over every call whose input declares the member — the
//! three creates and the rotation of a webhook credential — live in
//! `crate::a_call_omitting_the_idempotency_token_is_served`.
//!
//! `crate::idempotency_token_value_boundary` keeps the values the member may carry while it IS
//! stated and the envelope a value outside them earns; and `crate::modelled_input_refusal` keeps
//! the refusals the model's own constraints declare.
