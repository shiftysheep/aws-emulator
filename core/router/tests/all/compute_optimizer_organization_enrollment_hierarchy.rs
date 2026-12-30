// SPDX-License-Identifier: CC0-1.0

//! Moved suite, intentionally empty.
//!
//! It drove Compute Optimizer Automation's ORGANIZATION ENROLLMENT CONFIGURATIONS over the
//! organization hierarchy AWS Organizations owns — a configuration `Applied` on its node,
//! `Inherited` by the nodes below it and `Default` where none covers them, the member
//! accounts a covered node auto-enrolls, the delete that hands its target to the closest
//! remaining parent, the management account that cannot be a target, the
//! `organizationalUnitIds` restriction of the four organization-wide listings, and an
//! organization rule's scope — over Compute Optimizer Automation and AWS Organizations
//! mounted on one engine.
//!
//! Both services it mounts are dependencies of the Compute Optimizer Automation crate, so
//! the suite now runs in the crate that owns the rule, at
//! `services/service-com-amazonaws-computeoptimizerautomation-computeoptimizerautomationservice/tests/all/organization_enrollment_hierarchy_on_the_assembled_emulator.rs`:
//! the same rows and the same assertions over the same two services on one engine, with the
//! one fixture it took from this test crate ([`super::organizations_presented_membership`])
//! inlined there through the same definition the Organizations crate owns.
//!
//! The file is left without items because this crate's one integration-test target links
//! every service crate, and its compiled code has to stay inside the link budget the merge
//! gate holds it to: a suite whose services its owning crate already depends on costs that
//! budget nothing where it belongs.
