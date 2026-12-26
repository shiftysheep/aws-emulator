// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the write
//! path it reads.
//!
//! It mounted Amazon S3 beside Amazon EMR and nothing else, which is a pair the OWNING crate's
//! own test target already mounts, so every row of it now runs in
//! `services/service-com-amazonaws-emr-elasticmapreduce/tests/all/step_output_part_files_object_headers.rs`
//! — the same rule over the same discovered output directory, asserted through the same wire
//! path, beside the sibling `step_output_object_headers.rs` that moved with it.
//!
//! The file is left without items because this crate's one integration-test target links every
//! service crate and every suite of this directory, and its compiled code has to stay inside
//! the link budget: a suite that needs one service — or a pair the owning crate can mount —
//! belongs in that crate rather than here.
