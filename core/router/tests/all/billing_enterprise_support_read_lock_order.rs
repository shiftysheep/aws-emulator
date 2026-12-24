// SPDX-License-Identifier: CC0-1.0

//! A RELOCATED suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links, so it is read there now.
//!
//! What it held — Billing's three Enterprise Support reads refusing a caller that is not a
//! designated primary payer of the Enterprise Support profile, and doing so WITHOUT holding
//! Billing's own store while they resolve the account's subscription out of the Amazon Web
//! Services Support store — is read row for row, over the same table of reads, requests and
//! account classes, by
//! `services/service-com-amazonaws-billing-awsbilling/tests/all/enterprise_support_read_lock_order.rs`.
//! That crate's test target links the Support service crate already (its `billing_views.rs`
//! harness writes the subscription into that service's own store), so both stores are reached
//! from ONE engine there exactly as they are here, and nothing the file asserted is unasserted
//! now.
//!
//! Why it is empty rather than absent: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite whose services the owning crate already links is where that reach is
//! bought without losing coverage. `automod` declares one module per `.rs` file under
//! `tests/all/`, and the fixer tool set can write a file but not remove one, so this file stays
//! and asserts nothing, on purpose; the next change that can delete a path should remove it.
