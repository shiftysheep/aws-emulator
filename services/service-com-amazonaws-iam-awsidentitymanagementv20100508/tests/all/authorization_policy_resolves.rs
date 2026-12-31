// SPDX-License-Identifier: CC0-1.0

//! A SUPERSEDED file, intentionally empty: the suite it carried lives beside it as
//! `denial_authorization_policy_resolves.rs`.
//!
//! Two changes relocated the same router suite into this crate at the same time, under two
//! names. The rows and assertions are the sibling's — every row that varies where the policy
//! in force comes from (inline, managed, the permissions boundary), how many are in force at
//! once and what each document holds — so keeping this copy too would state one rule twice in
//! one target, which is exactly the duplication the relocation was made to remove.
//!
//! It is left without items because `automod` declares one module per `.rs` file under
//! `tests/all/` and the fixer tool set that wrote it can write a file but not remove one; it
//! runs no test, and the next change able to delete a path should delete it.
