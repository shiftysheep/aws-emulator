// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty.
//!
//! It drove the SETUP SEQUENCE an SES send-event-publication scenario performs across the
//! three services it spans — the SQS queue, the SNS topic that queue is subscribed to, and
//! the SESv2 sending identity plus configuration set whose event destination names that
//! topic — asserting each leg on the values the other service minted, and that a setup call
//! the owning service refuses is answered in that service's own envelope rather than the
//! router's.
//!
//! The six services it needs are mounted on one engine, and the same rows are driven over the
//! same in-process transport, in the crate that owns the v2 surface:
//! `services/service-com-amazonaws-sesv2-simpleemailservice-v2/tests/all/
//! sns_event_destination_setup_across_services.rs`, whose test target links those crates
//! alone — every one of them is a dependency of it already, and the suite takes its XML
//! readers and its query-component encoder from the ones that crate's own test binary states
//! once (beside its relocated Firehose sibling), so the move grew no second copy of them. The
//! routing resolution across all four wire forms of the `ses` signing-name family stays here,
//! in `ses_family_signing_name_routing`, which needs every mounted service.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the x86-64 link budget a release is
//! refused past: a suite a single service crate's target can run belongs in that crate.
