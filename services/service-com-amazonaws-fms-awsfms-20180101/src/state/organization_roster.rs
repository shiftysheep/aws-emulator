// SPDX-License-Identifier: CC0-1.0

//! The accounts AWS Organizations records as belonging to the caller's
//! organization, and the refusal of a request member that names an account
//! outside them.
//!
//! Several members of this service's API are documented as naming an account of
//! the caller's organization in Organizations: `AssociateAdminAccount`'s
//! `AdminAccount` ("This account must be a member account of the organization in
//! Organizations whose resources you want to protect"), `PutAdminAccount`'s
//! `AdminAccount` ("The account must be a member of the organization that was
//! onboarded to Firewall Manager by AssociateAdminAccount") and
//! `ListDiscoveredResources`' `MemberAccountIds` ("The account must be a member
//! of your organization"). Who belongs to an organization is Organizations' own
//! state, so an account such a member names is resolved THERE — the same shared
//! engine this crate already reads the organization's management account out of
//! ([`super::organization_management_account`]) — and an account that
//! organization does not hold is refused with the modelled
//! `InvalidInputException` ("The parameters of the request were invalid") rather
//! than written into this service's state.
//!
//! Every one of those members takes that decision through ONE predicate
//! ([`non_member_account_refusal_in`]): the membership test, the stance that an
//! unknown membership refuses nothing, and the wording of the refusal are one
//! piece of code, so two operations making the same documented check cannot come
//! to different answers. An operation that must read the membership set at a
//! point of its own — before this store's guard is taken, or together with what
//! this service itself records — hands that set in, while one with nothing to
//! order around the read reaches the roster through
//! [`non_member_account_refusal`].
//!
//! What Organizations holds about the caller's organization depends on how the
//! caller belongs to it, and this reads exactly that and no more
//! ([`caller_organization_accounts`]):
//!
//! * an organization the caller MANAGES: that store holds the organization's
//!   whole account roster, so the roster is the answer;
//! * an organization ANOTHER account manages: a member account cannot read that
//!   organization's roster, so Organizations holds just the two accounts it
//!   records as belonging to it — the calling account, which belongs to the
//!   organization it is recorded in, and that organization's management account;
//! * no organization at all, and no Organizations control plane on this engine:
//!   there is no organization to resolve an account against, so nothing is known
//!   and nothing is refused — the same stance
//!   [`super::organization_management_account`] takes when it falls back to the
//!   account this emulator presents.
//!
//! An account that roster holds is one of the organization's whatever this
//! service was told about it, so a surface that also has records of its own of
//! who is in the organization ([`super::organization_accounts`], which
//! `ListMemberAccounts` reports) weighs an account against the two together
//! ([`organization_member_accounts`]) rather than against either alone. That
//! includes the scope of a stored POLICY, whose "all accounts" base is the same
//! membership ([`policy_scope_in_organization`]): a policy naming no
//! `IncludeMap` "applies the policy to all accounts except for those specified
//! by the ExcludeMap" (`Policy$IncludeMap`), and which accounts those are is
//! Organizations' state too.
//!
//! LOCK ORDER: the read takes the Organizations store's lock and hands back an
//! owned set, so it is made with NO Firewall Manager store guard held — the
//! one-directional cross-service read this crate's other readers of another
//! service's store keep to.

use std::collections::BTreeSet;
use std::time::SystemTime;

use super::ComAmazonawsFmsAwsfms20180101State;
use crate::ops::types::{InvalidInputException, Policy};

/// Every account AWS Organizations records as belonging to the organization the
/// CALLING account belongs to, or `None` when it records no organization for
/// this caller at all (and when no Organizations control plane is mounted on
/// this engine, which is the same absence of an organization from this service's
/// point of view).
///
/// `None` is "unknown", not "empty": a caller that belongs to no organization
/// has no roster an account could be weighed against, so a caller of this
/// answers such a request from its own state instead of refusing it.
///
/// A `BTreeSet` so membership is a key lookup and the set is total — two
/// accounts Organizations records twice are one account.
pub fn caller_organization_accounts<Eng: Send + Sync + 'static>(
    engine: &Eng,
) -> Option<BTreeSet<String>> {
    let state =
        ::service_com_amazonaws_organizations_awsorganizationsv20161128::state::service_state(
            engine,
        )?;
    let store = state.lock();
    let organization = store.caller_organization()?;
    // The organization the caller MANAGES is the one whose roster this store
    // holds; the roster of an organization another account manages is not state
    // a member account can read, so only the accounts Organizations records as
    // belonging to it are known.
    let managed = store
        .organization
        .as_ref()
        .is_some_and(|managed| managed.id == organization.id);
    let mut accounts = BTreeSet::new();
    // The management account belongs to the organization it manages, and the
    // calling account to the organization Organizations records it in.
    accounts.insert(organization.master_account_id.clone());
    accounts.insert(::engine::emulator_account_id().to_string());
    if managed {
        accounts.extend(store.accounts.keys().cloned());
    }
    Some(accounts)
}

/// Every account the caller's organization holds, as a request member documented
/// to name one of them is weighed against: the accounts AWS Organizations records
/// as belonging to it (`roster`, [`caller_organization_accounts`]) TOGETHER WITH
/// the accounts this service's own control plane records as the organization's
/// (`recorded`, [`super::organization_accounts`] — the set `ListMemberAccounts`
/// reports plus the accounts the discovered-resource inventory holds resources
/// in).
///
/// Who belongs to an organization is Organizations' own state, so an account it
/// records as belonging to the caller's organization IS one of the organization's
/// whatever this service has been told about it — it needs no administrator
/// record, no policy scope map naming it and no resource of its own here. And
/// where Organizations records no organization for this caller at all (`roster`
/// `None`, which is "unknown" rather than "empty") there is no roster to resolve
/// an account against, so what this service itself records is the whole answer —
/// the same stance [`non_member_account_refusal`] takes.
///
/// LOCK ORDER: `roster` is read with NO Firewall Manager store guard held and
/// `recorded` under it, so this takes the two as values and holds neither lock.
pub fn organization_member_accounts(
    roster: Option<BTreeSet<String>>,
    recorded: BTreeSet<String>,
) -> BTreeSet<String> {
    let mut accounts = recorded;
    if let Some(roster) = roster {
        accounts.extend(roster);
    }
    accounts
}

/// The accounts of the caller's organization the stored `policy` applies to:
/// [`ComAmazonawsFmsAwsfms20180101State::policy_scope_accounts_within`] resolved
/// against the organization's MEMBERSHIP — what this service itself records
/// about the organization ([`super::organization_accounts`]'s store half, the
/// set `ListMemberAccounts` reports) together with the roster AWS Organizations
/// holds ([`organization_member_accounts`]).
///
/// This is the resolution every reader narrowed by a (policy, member account)
/// pair answers from. `Policy$IncludeMap` documents that a policy naming no
/// `IncludeMap` applies "to all accounts except for those specified by the
/// ExcludeMap", and who those accounts are is Organizations' own state — so an
/// account it records as belonging to the caller's organization is one of the
/// organization's however little this service has been told about it, exactly as
/// it is for every other member documented to name an account of that
/// organization.
///
/// `organizational_units` is the other half of what Organizations holds about
/// that organization: which of its units hold which of its accounts
/// ([`super::caller_organization_account_units`]), which is what the
/// `OrganizationalUnitScope` of the administrative scope in force is read
/// against.
///
/// LOCK ORDER: `roster` is [`caller_organization_accounts`] and
/// `organizational_units` [`super::caller_organization_account_units`], both read
/// by the caller BEFORE this store's guard is taken, so this takes them as
/// values and holds only the guard it was handed `store` under.
pub fn policy_scope_in_organization(
    store: &ComAmazonawsFmsAwsfms20180101State,
    policy: &Policy,
    roster: Option<BTreeSet<String>>,
    organizational_units: &super::AccountOrganizationalUnits,
    now: SystemTime,
) -> BTreeSet<String> {
    store.policy_scope_accounts_within(
        policy,
        organization_member_accounts(roster, store.member_accounts(now)),
        organizational_units,
        now,
    )
}

/// Whether the stored `policy` applies to the member account `account`, resolved
/// against the organization's membership ([`policy_scope_in_organization`]).
///
/// The ONE resolution an operation that reports about a (policy, member account)
/// pair makes: Firewall Manager evaluates a policy only against the accounts it
/// applies to, so an account outside that scope has no evaluation of this policy
/// to report — the modelled not-found rather than an empty report.
///
/// LOCK ORDER: as [`policy_scope_in_organization`].
pub fn policy_applies_to_organization_account(
    store: &ComAmazonawsFmsAwsfms20180101State,
    policy: &Policy,
    account: &str,
    roster: Option<BTreeSet<String>>,
    organizational_units: &super::AccountOrganizationalUnits,
    now: SystemTime,
) -> bool {
    policy_scope_in_organization(store, policy, roster, organizational_units, now)
        .contains(account)
}

/// The refusal of a request member documented to name an account of the caller's
/// organization that names an account the organization does not hold — or `None`
/// when the account belongs to it, and when Organizations records no
/// organization for this caller ([`caller_organization_accounts`]).
///
/// `member` is the member the account was sent in, so the caller is told which
/// value of its request to correct; `account` is that value, echoed back.
///
/// The decision itself is [`non_member_account_refusal_in`], against the roster
/// this reads for its caller; an operation that reads the membership set itself
/// calls that predicate directly.
///
/// LOCK ORDER: as [`caller_organization_accounts`] — called with no Firewall
/// Manager store guard held.
pub fn non_member_account_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng,
    member: &str,
    account: &str,
) -> Option<InvalidInputException> {
    non_member_account_refusal_in(
        caller_organization_accounts(engine).as_ref(),
        member,
        account,
    )
}

/// [`non_member_account_refusal`] against a membership set the caller has
/// ALREADY read: the refusal of a request member documented to name an account of
/// the caller's organization that names an account `accounts` does not hold, or
/// `None` when it holds it and when `accounts` is `None`.
///
/// The ONE decision this service makes for that class of member — the membership
/// test, the stance that `None` is "unknown" rather than "empty" and so refuses
/// nothing, and the wording ([`not_an_organization_member`]) — so no operation
/// making the same documented check has to re-derive any part of it.
///
/// The set is taken as a parameter because WHICH accounts the organization is
/// known to hold, and WHEN that is read, differ by operation: the roster AWS
/// Organizations holds, read before this store's guard is taken
/// ([`caller_organization_accounts`]), or that roster together with what this
/// service itself records about the organization
/// ([`organization_member_accounts`], which is a membership that is always
/// known). The decision taken over it does not.
///
/// LOCK ORDER: none — this holds no lock and reads no store, so it is called at
/// whatever point in an operation its own preconditions put the decision at.
pub fn non_member_account_refusal_in(
    accounts: Option<&BTreeSet<String>>,
    member: &str,
    account: &str,
) -> Option<InvalidInputException> {
    if accounts?.contains(account) {
        return None;
    }
    Some(not_an_organization_member(member, account))
}

/// The modelled `InvalidInputException` for a request member that names an
/// account the caller's organization does not hold.
///
/// Built from the request: the member's own name and the account id it carried,
/// never a literal account id — an account id is per-environment.
pub fn not_an_organization_member(member: &str, account: &str) -> InvalidInputException {
    InvalidInputException {
        message: Some(format!(
            "{member} names account {account}, which is not a member of your organization"
        )),
    }
}
