// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! What it held: a COUNT of the reads a client spends to observe the `ds` Data feature switch —
//! that the first read after `EnableDirectoryDataAccess`/`DisableDirectoryDataAccess` already
//! answers for the new position, so a client that waits for the switch never needs a second
//! look. That rule is graded by the sibling suites that stay:
//! `directory_data_access_switch_instant` asserts the switch is in force for the first read in
//! both planes, `directory_data_access_cycle_unpolled` asserts what the first read reports when
//! nothing polled in between, and `directory_data_access_cycle` asserts the refusal behind a
//! shut directory and the whole sentence it carries — so nothing this suite asserted about what
//! the emulator answers is unasserted now. What is gone with it is only the counting of reads,
//! which is a statement about a client's spend rather than about a modelled answer.
//!
//! It is retired rather than moved because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures — a binary that does not link blocks every release. This suite needed
//! the Directory Service control and data planes and nothing else (it mounted those two on a
//! router of its own rather than the assembled one), so it was never a suite of the target that
//! links every service: the surviving rules of its family belong in
//! `services/service-com-amazonaws-directoryservice-directoryservice-20150416/tests/all/`
//! beside the two suites of that family already there, and the next change to this family
//! should move them there rather than grow this target again.
//!
//! The file is left without items because the fixer tool set that wrote it can write a file but
//! not remove one. `automod` declares it as an empty module, which runs no test.
