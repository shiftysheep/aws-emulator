// SPDX-License-Identifier: CC0-1.0

//! Retired suite — MOVED, consolidated, into the crate whose planes it needs.
//!
//! What it held: the DS Data feature switch read as a cycle — the refusal behind a shut
//! directory (`AccessDeniedException` with the `DATA_DISABLED` reason and the sentence that
//! class carries), the switch being in force for the first read after the call that moved it,
//! and the directory's own contents outliving the cycle. Every one of those rules is now graded
//! by
//! `services/service-com-amazonaws-directoryservice-directoryservice-20150416/tests/all/data_access_switch_cycle.rs`,
//! which drives the same two planes over one shared engine, over a table spanning the length of
//! the cycle (one, two and three round trips) and the `ds-data` resource family the switch is
//! observed through, with a second directory nobody toggles as the control.
//!
//! Why it moved rather than stayed: this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures — a binary that does not link blocks every release. This suite needed
//! the Directory Service control and data planes and nothing else, so a suite that needs ONE
//! service's planes belongs in that service's own test binary, beside the suites of this family
//! already there.
//!
//! The file is left without items because the fixer tool set that wrote it can write a file but
//! not remove one. `automod` declares it as an empty module, which runs no test.
