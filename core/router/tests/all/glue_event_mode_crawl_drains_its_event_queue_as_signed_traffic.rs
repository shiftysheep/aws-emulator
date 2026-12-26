// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: the COUNT and ORDER axis it added is tabled by the crate
//! that owns the crawl.
//!
//! It drove an event-mode crawl over what is WAITING on its target's event queue — one body, a
//! readable change behind an unreadable one, and more messages than one `ReceiveMessage` serves,
//! which is the shape that makes the drain take several receives rather than one — asserting that
//! every message is received and deleted, that one partition appears per well-formed notification,
//! and that the `DlqEventQueueArn` queue beside it is handed nothing.
//!
//! That axis now runs in the Glue crate's own
//! `services/service-com-amazonaws-glue-awsglue/tests/all/crawler_event_mode_own_clock.rs`, whose
//! rows span the same ground — nothing waiting, a change the object store itself published, a body
//! no change can be read out of, both at once, and a batch larger than one receive serves — with
//! the crawl's owed finish taken from its own clock rather than moved through the store.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
