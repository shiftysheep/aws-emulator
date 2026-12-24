// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of one addressing of a chain whose rule is pinned in process,
//! kept because `automod` declares one module per `.rs` file under `tests/all/`.
//!
//! What it held: the CodeCommit reference-event chain driven from the position a client POINTED
//! at this emulator is in — the started binary addressed at the authority it answers on, the way
//! a stock SDK configured with an `endpoint_url` addresses it. It owned no rule and no legs of
//! its own: it called the routine of
//! [`crate::codecommit_repository_state_change_on_a_started_emulator`], now retired with it for
//! the reason that file states.
//!
//! Who holds the rule now:
//! [`crate::codecommit_reference_write_publishes_a_repository_state_change`], over a router
//! assembled inside this test process.
//!
//! Why it is empty: this one test target links every service crate of the workspace, and the
//! x86-64 release refuses to link a binary whose code reaches further than the limit the merge
//! gate measures — a binary that does not link blocks every release. It asserts nothing, on
//! purpose.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a file
//! but not remove one. `automod` declares it as an empty module, which runs no test; the next
//! change that can delete a path should remove it.
