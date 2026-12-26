// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it now lives in the crate that owns what it tests,
//! as `services/service-com-amazonaws-sfn-awsstepfunctions/tests/all/
//! distributed_map_redrive_repeats_only_the_failed_items.rs`, unchanged row for row,
//! together with the harness it owned and the sibling that drives it.
//!
//! What a Distributed `Map` state leaves behind, and what a redrive of its parent repeats,
//! spans Step Functions and S3 — and that crate's own test target already links both, so
//! nothing it reads needs the assembled emulator. The file is left without items because
//! this crate's one integration-test target links every service crate, and its compiled
//! code has to stay inside the link budget the x86-64 release is measured against.
