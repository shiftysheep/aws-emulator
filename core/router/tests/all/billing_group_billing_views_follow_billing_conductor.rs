// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a three-service suite that MOVED into the crate
//! that owns the operations it drove.
//!
//! What it held — that the `BILLING_GROUP` billing views of an account follow the
//! billing groups a client creates and deletes through Billing Conductor's own
//! operations — needs Billing, AWS Organizations and Billing Conductor and
//! nothing else, and the Billing crate DEPENDS on both of those crates (it
//! projects the billing-group views off Billing Conductor's store and reads the
//! family's roster off Organizations' on every read), so it mounts all three on
//! one engine exactly as `core/router/src/lib.rs` does. It moved unchanged,
//! assertion for assertion, to
//! `services/service-com-amazonaws-billing-awsbilling/tests/all/billing_group_billing_views_follow_billing_conductor.rs`,
//! so nothing it asserted is unasserted now.
//!
//! It is moved rather than kept because this crate's one integration-test target
//! links every service crate of the workspace, and the x86-64 release refuses to
//! link a binary whose code reaches further than the limit the merge gate
//! measures: a suite that needs no service this target alone assembles belongs
//! beside the service it drives.
//!
//! `automod` declares it as an empty module, which runs no test; the next change
//! able to delete a file here should delete it.
