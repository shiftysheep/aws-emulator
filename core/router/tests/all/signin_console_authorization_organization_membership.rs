// SPDX-License-Identifier: CC0-1.0

//! Relocated suite, intentionally empty: it needed only services the OWNING crate's own test
//! target links, and this crate's one integration-test target links every service crate of the
//! workspace, whose compiled code has to stay inside the link budget the merge gate measures.
//!
//! What it read — that the AWS Organizations entity an AWS SignIn console-authorization call is
//! authorized for is the entity that control plane's OWN API reports, a record that exists only
//! once a `CreateOrganization` request created it, so every Organizations-form target is
//! refused until then (and a well-formed id naming no entity of this account's organization
//! stays refused after), while the account-form target, which names no Organizations entity, is
//! served throughout — needed AWS SignIn and AWS Organizations, and those two are mounted on one
//! engine by `services/service-com-amazonaws-signin-signin`'s own test target, which depends on
//! that control plane (`tests/all/signin_harness.rs::emulator_with_organizations_mounted`).
//!
//! Its rows are carried there, in `tests/all/console_authorization_lifecycle.rs`: the
//! per-operation denial of every Organizations-form target with no organization created and the
//! served account-form target by
//! `an_organizations_target_is_denied_until_the_organization_is_created`, the same denial with
//! no control plane mounted at all by `an_organizations_target_is_denied_when_no_organization_is_recorded`,
//! the lifecycle over the created organization's own id by
//! `the_configuration_of_a_target_is_what_the_writes_left_there`, and the two halves only a
//! cross-service reading reaches — what the Organizations control plane answers before and after
//! the create, and that both services agree on which account the caller is — by
//! `the_authority_over_an_organizations_target_is_the_record_organizations_holds`.
//!
//! What is left is this file, and only because the fixer tool set that wrote it can write a
//! file but not remove one. `automod` declares it as an empty module, which runs no test; the
//! next change to touch this directory should delete it.
