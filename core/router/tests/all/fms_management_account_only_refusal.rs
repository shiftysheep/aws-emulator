// SPDX-License-Identifier: CC0-1.0

//! Retired suite, intentionally empty.
//!
//! Every rule it read is read beside it, and this test target links every service crate and
//! every suite of this directory and stands at its link ceiling, so the rules are read once
//! rather than twice:
//!
//! * that an organization which is NOT onboarded to Firewall Manager holds no administration
//!   for its own management account to enumerate or write — both management-account-only
//!   calls answering the modelled `InvalidOperationException` that names the account
//!   Organizations reports as the management account — moved, in full, into
//!   `fms_organization_administration_enumeration`
//!   (`an_organization_that_is_not_onboarded_holds_no_administration_to_enumerate`), beside
//!   the caller-standing refusal of the same two operations;
//! * that the scope read is answered from its OWN lookup of the account it names, so an
//!   organization holding no Firewall Manager administration answers that read's modelled
//!   `ResourceNotFoundException` naming no account, is read by
//!   `fms_admin_scope_is_the_management_accounts_read`
//!   (`the_management_account_reads_every_accounts_admin_scope_from_its_own_lookup`);
//! * that an onboarded organization is enumerated for its management account and reports the
//!   administrator that was associated, is read — over every page and both Regions — by
//!   `fms_organization_administration_enumeration`
//!   (`the_management_account_is_served_the_organizations_administrators`).
