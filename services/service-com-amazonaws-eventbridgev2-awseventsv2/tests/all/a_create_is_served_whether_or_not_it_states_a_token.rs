// SPDX-License-Identifier: CC0-1.0

//! Retired: the rule this suite drove — that whether a request states `ClientToken` decides
//! nothing about whether a create is SERVED — is this service's rule, and lives in
//! `crate::a_call_omitting_the_idempotency_token_is_served`, which drives it over every call
//! whose input declares the member: the three creates and the rotation of a webhook credential.
//!
//! What the token a create DOES state decides — replay — lives in
//! `crate::a_create_replays_only_under_the_token_it_states`, and the whole success body a served
//! create answers in `crate::a_tokenless_create_reports_the_whole_minted_bus`.
