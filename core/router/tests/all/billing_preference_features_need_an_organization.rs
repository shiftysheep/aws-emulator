// SPDX-License-Identifier: CC0-1.0

//! An EMPTY suite — the husk of a two-service suite that MOVED into the crate
//! that owns the operations it drove.
//!
//! What it held — that `Organizations:CreateOrganization`, sent by a client that
//! speaks only HTTP, opens the billing features whose preferences are an
//! organization-wide setting, over every gated feature, both preference
//! operations, every `OrganizationFeatureSet` value and the write rows behind the
//! opened gate — needs Billing and AWS Organizations and nothing else, and the
//! Billing crate DEPENDS on the Organizations crate (its per-feature gate reads
//! the organization out of that service's store on every decision), so it mounts
//! both on one engine exactly as `core/router/src/lib.rs` does. It moved
//! unchanged, assertion for assertion, to
//! `services/service-com-amazonaws-billing-awsbilling/tests/all/billing_preference_features_need_an_organization.rs`,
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
