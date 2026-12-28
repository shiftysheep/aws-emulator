// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — superseded by the sibling that carries the same rows.
//!
//! It held the IAM gate on a storage-session join: a join served only to a caller the
//! account's policies allow, refused `403` `AccessDeniedException` otherwise, in the sentence
//! IAM words such a refusal with. Those rows arrived here as part of buying back the reach of
//! the router crate's one test target, and the whole of the router suite they came from has
//! since moved into this crate's `tests/all/storage_session_joins.rs` — which carries the same
//! rows, assertion for assertion, as `a_join_is_served_only_to_a_caller_iam_permits`, beside
//! the session, quota, not-found, refused-body and media-storage rows of the same suite.
//!
//! So the rows are read once rather than twice: a second copy of them here would be a second
//! harness and a second set of expectations to keep in step. `automod` declares this file as an
//! empty module, which runs no test, and the next change able to delete a path should delete
//! it; the fixer tool set that wrote this can write a file but not remove one.
