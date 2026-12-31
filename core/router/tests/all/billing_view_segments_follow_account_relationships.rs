// SPDX-License-Identifier: CC0-1.0

//! A RELOCATED suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links, so it is read there now.
//!
//! What it held — a billing view's segments cut at the instant an account joined the
//! organization a client created over Organizations' own wire, and again at the billing period
//! a Billing Conductor group's membership is in force from, with the domain and the two account
//! ids each piece reports — is read row for row, over the same three wires and one shared
//! engine, by
//! `services/service-com-amazonaws-billing-awsbilling/tests/all/billing_view_segments_follow_account_relationships.rs`.
//! That crate depends on the AWS Organizations and Billing Conductor crates itself (its
//! handlers read their stores for this very composition), so its test target mounts both the
//! same way, and nothing the file asserted is unasserted now. The two fixtures it took from
//! neighbours here (leaving the membership a mount presents, and linking a member account into
//! the family) moved with it, into that crate's own `tests/all/organization_family_fixtures.rs`.
//!
//! Why it is empty rather than absent: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite whose services the owning crate already links is where that reach is
//! bought without losing coverage. `automod` declares one module per `.rs` file under
//! `tests/all/`, and the fixer tool set can write a file but not remove one, so this file stays
//! and asserts nothing, on purpose; the next change that can delete a path should remove it.
