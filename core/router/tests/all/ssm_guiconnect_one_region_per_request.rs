// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: it MOVED, in full, into the crate that owns the rule
//! it reads.
//!
//! It drove ONE request of SSM GUI Connect through every gate that reads a Region from the
//! request's credential scope, and it mounted only services that crate already depends on —
//! IAM and STS for the principal its decision is taken about, and Systems Manager for the
//! account's just-in-time node access enrollment. The whole suite now lives beside the code
//! it reads, as that crate's own
//! `src/state/one_region_per_request.rs`, where the same table of scope texts is driven over
//! the same four services on one engine.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget: a rule one
//! crate's own test can read costs that budget nothing when it is read there.
