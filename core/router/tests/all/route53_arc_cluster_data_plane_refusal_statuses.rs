// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty: every rule it read is read in the crate that owns the
//! service it drove, over a SUPERSET of its rows.
//!
//! What it held — that on this `awsJson1_0` API the class of a failure travels in the body's
//! `__type` at the status the SERVICE answers, with the fixed invalid-ARN sentence for a value
//! that is not the ARN of the documented resource and the not-found wording for a well-formed
//! ARN that names nothing, while a class this API has not been observed to restate keeps its
//! shape's modelled status — is pinned by the cluster data-plane crate's own suites:
//!
//! * `tests/all/malformed_arn_refusal.rs` drives the invalid-ARN refusal over every
//!   ARN-bearing member of every operation, each character class the modelled pattern
//!   excludes, each published length bound and one past it, each field of the ARN grammar, an
//!   ARN of another resource kind and an absent member — the rows this suite's two
//!   invalid-value cases were a subset of;
//! * `tests/all/control_plane_registry.rs` pins both not-found sentences
//!   (`Routing Control '<arn>' not found` and `Control panel not found: '<arn>'`) across the
//!   operations that answer them, as do `state_read_agrees_with_listing.rs`,
//!   `update_agrees_with_listing.rs` and `cluster_scoped_listing.rs`;
//! * `tests/all/batch_quota_refusal.rs` pins the batch-quota refusal — the class that keeps
//!   its modelled status — over entry counts from one over the cap to twice it.
//!
//! Both planes it mounted are mounted by that crate's own harness
//! (`tests/all/common.rs::emulator`), which depends on the config-plane crate, so none of that
//! reading needs the assembled router.
//!
//! It is retired rather than kept because this crate's one integration-test target links every
//! service crate, and its compiled code has to stay inside the link budget. `automod` declares
//! it as an empty module, which runs no test.
