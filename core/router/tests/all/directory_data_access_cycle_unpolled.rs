// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! What it held: what the FIRST read of a leg reports when nothing polled while that leg fell
//! due — the directory's create chain and each leg of the DS Data feature switch, read once,
//! late. That is the materialisation rule every reporting operation of Directory Service
//! obeys, and it stays graded where it is decided: the sibling `directory_data_access_cycle`
//! keeps the switch's own cycle and the refusal behind a shut directory, the sibling
//! `directory_data_access_switch_instant` keeps that the first read after a toggle already
//! answers for the new position, and
//! `services/service-com-amazonaws-directoryservice-directoryservice-20150416/tests/all/stage_settles_at_a_clients_poll_cadence.rs`
//! and its neighbours keep that a read taken an hour or a day late reports the stage the clock
//! had made due, at the instant its step fell due.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate of the workspace, and its compiled code has to stay inside the link budget the
//! merge gate measures — a binary that does not link blocks every release. This suite needed
//! the Directory Service control and data planes and nothing else (it used the harness that
//! mounts those two on a router of its own rather than the assembled one), so it was never a
//! suite of the target that links every service: the surviving suites of this family belong
//! beside the two already in that service's own crate, and the next change to the family should
//! move them there rather than grow this target again.
//!
//! The file is left without items because the fixer tool set that wrote it can write a file but
//! not remove one. `automod` declares it as an empty module, which runs no test.
