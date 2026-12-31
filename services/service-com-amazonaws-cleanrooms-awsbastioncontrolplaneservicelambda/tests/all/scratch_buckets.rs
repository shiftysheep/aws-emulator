// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a throwaway probe, kept because `automod` declares one module
//! per `.rs` file under `tests/all/` and nothing in this checkout can remove a file.
//!
//! What it held was a one-off print of the hash bucket each recorded refusal clause of this
//! service falls in, used to settle which table this API states its clauses in the order of.
//! That answer now lives where the rule does, asserted rather than printed:
//! `src/service/stated_order.rs`. This file asserts nothing, on purpose; the next change to
//! touch this directory should delete it.
