// SPDX-License-Identifier: CC0-1.0

//! Retired: the rule this suite drove — that whether a request states `ClientToken` decides
//! nothing about whether a create is SERVED — is NOT this service's rule. The recorded wire
//! refuses a create that states the member not at all, with the modelled `InvalidInputException`
//! and the whole `Message` "ClientToken is required".
//!
//! That rule, over every call whose input declares the member, lives in
//! `crate::an_idempotency_token_is_required`. What the token a create DOES state decides —
//! replay — lives in `crate::a_create_replays_only_under_the_token_it_states`, and the whole
//! success body a served create answers in
//! `crate::a_tokenless_create_reports_the_whole_minted_bus`.
