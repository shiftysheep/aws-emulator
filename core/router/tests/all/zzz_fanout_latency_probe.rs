// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a measurement run, kept only because it cannot be deleted.
//!
//! It drove the recorded four-matcher fan-out's own shape against the started emulator (a
//! warm-up barrier per queue, a thousand events from twelve publishers, then three drain
//! workers per queue long-polling to their rule's expected count) to measure how long each
//! phase takes. What it measured is now stated where the behaviour is pinned:
//! `crate::events_bulk_fan_out_onto_a_holding_queue` holds the same partition against the
//! started emulator, and the owning crate's `tests/all/bulk_fan_out.rs` holds it in process.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and a measurement suite of this shape is the most expensive kind of file in this
//! directory to keep. `automod` compiles every file beside it, so this one is still declared;
//! it asserts nothing, on purpose.
