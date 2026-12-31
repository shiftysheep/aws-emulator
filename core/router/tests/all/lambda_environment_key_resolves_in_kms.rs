// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the service
//! that ASKS — `services/service-com-amazonaws-lambda-awsgirapiservice/tests/all/
//! environment_key_resolved_in_kms.rs`, unchanged row for row.
//!
//! What it held — a function's `KMSKeyArn` resolved through KMS before anything is stored, the
//! refusal relaying KMS's own class and sentence for a reference it holds nothing under, and
//! the accepted write for a key it does hold — needs Lambda and the key service, and that
//! crate's own test target already mounts both on one engine (its
//! `tests/all/kms_key_state_at_configuration.rs` drives the key-STATE half of the same rule
//! against that same mounted KMS). So nothing it asserted is unasserted now, and it is read
//! beside the service that asks rather than in this target.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget.
