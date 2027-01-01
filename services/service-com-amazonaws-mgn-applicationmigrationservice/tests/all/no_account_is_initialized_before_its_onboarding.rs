// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: what it asserted is the position a store comes up in, and
//! it asserted the opposite of what that position is.
//!
//! What it held — every account, the one this emulator presents credentials for included, refused
//! by the account-initialization gate until an `InitializeService` recorded it — rested on a store
//! coming up holding NO initialization at all. The service is initialized in the account this
//! emulator serves from the moment the store comes up (`crate::state::InitializedAccounts`), as
//! the recorded service is in the account its clients call, so those rows pinned a store position
//! that does not exist. The rule they were about, with the two positions an account really holds
//! no initialization in — a linked account an `accountID` member names, and the served account
//! with its record taken back out — is `onboarding_is_recorded_not_assumed.rs`, which reads the
//! same gated surface, the same front-end ordering, the same "a refused call mints nothing" and
//! the same un-gated positive control over those preconditions;
//! `account_gate_needs_onboarding.rs` reads the whole gated surface behind it. What a store that
//! has just come up answers the served account is
//! `the_served_account_is_initialized_before_any_call.rs`. So nothing it asserted truly is
//! unasserted now.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change to touch this directory should delete it.
