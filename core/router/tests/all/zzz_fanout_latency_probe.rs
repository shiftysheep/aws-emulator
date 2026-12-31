// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a measurement run, kept only because it cannot be deleted.
//!
//! It drove the recorded four-matcher fan-out's own shape against the started emulator (a
//! warm-up barrier per queue, a thousand events from twelve publishers, then three drain
//! workers per queue long-polling to their rule's expected count) to measure how long each
//! phase takes. What it measured is now stated where the behaviour is pinned: the owning crate's
//! `services/service-com-amazonaws-eventbridge-awsevents/tests/all/bulk_fan_out.rs` holds the same
//! thousand-event partition in process, and
//! `crate::events_custom_bus_fan_out_drained_by_long_polling_subscribers` holds the four families
//! against the started emulator.
//!
//! Why it is empty rather than deleted: this one test target links every service crate of the
//! workspace, and a measurement suite of this shape is the most expensive kind of file in this
//! directory to keep. `automod` compiles every file beside it, so this one is still declared;
//! it asserts nothing, on purpose.
