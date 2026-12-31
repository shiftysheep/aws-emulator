// SPDX-License-Identifier: CC0-1.0

//! A RELOCATED suite, intentionally empty: it needed only services the OWNING crate's own test
//! target already links, so it is read there now.
//!
//! What it held — the organization-wide billing features refused until an organization exists,
//! and the preference plane of each opening up behind an organization a client established over
//! the wire with `Organizations:CreateOrganization`, over every value the modelled
//! `OrganizationFeatureSet` declares and every write row behind the opened gate — is read row
//! for row, over both wires and one shared engine exactly as here, by
//! `services/service-com-amazonaws-billing-awsbilling/tests/all/billing_preference_features_need_an_organization.rs`.
//! That crate depends on the AWS Organizations crate itself (its handlers read that service's
//! store for this very gate), so its test target mounts that control plane the same way, and
//! nothing the file asserted is unasserted now. The one fixture it took from a neighbour here
//! (leaving the membership a mount presents) moved with it, into that crate's own
//! `tests/all/organization_family_fixtures.rs`.
//!
//! Why it is empty rather than absent: this crate's one integration-test target links every
//! service crate of the workspace, and the x86-64 release refuses to link a binary whose code
//! reaches further than the limit the merge gate measures — a binary that does not link blocks
//! every release. A suite whose services the owning crate already links is where that reach is
//! bought without losing coverage. `automod` declares one module per `.rs` file under
//! `tests/all/`, and the fixer tool set can write a file but not remove one, so this file stays
//! and asserts nothing, on purpose; the next change that can delete a path should remove it.
