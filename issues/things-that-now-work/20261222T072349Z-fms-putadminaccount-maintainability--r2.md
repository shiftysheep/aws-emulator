Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: ba230b9b19033a836757a0cbfcff38a56ff8636e

# The "is this account a member of the caller's organization?" decision is written three times; only its wording is single-homed

_Filed: 2026-12-22T07:23:49Z_
_Operation: PutAdminAccount | Class: maintainability_

> _Note: this issue was identified against the code base at commit `ba230b9b19033a836757a0cbfcff38a56ff8636e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state` keeps ONE helper for the rule "a request member documented to name an account of the caller's organization must resolve in that organization's roster": `non_member_account_refusal`, which reads the roster through `caller_organization_accounts`, treats `None` as "unknown, so refuse nothing", and words the refusal with `not_an_organization_member`. `AssociateAdminAccount` calls it.

Two other handlers that make the SAME documented check re-implement the decision and reuse only the message constructor:

* `PutAdminAccount` open-codes `organization_accounts.as_ref().is_some_and(|accounts| !accounts.contains(...))` — the helper's roster-contains test plus the helper's `None`-is-unknown handling — and then calls `not_an_organization_member` itself.
* `ListDiscoveredResources` open-codes `!accounts.contains(account)` and calls `not_an_organization_member` itself.

The copies have ALREADY drifted: `ListDiscoveredResources` weighs its account against the Firewall-Manager-local roster (`organization_accounts(&store, discoverable, now)`) rather than the Organizations roster the helper reads, while its own comment claims that sharing the message is what keeps it from drifting from `AssociateAdminAccount`. (That behavioural half is already filed separately as an open issue — this issue is only about the duplicated decision.)

The helper's module doc enumerates which members the class covers and does not list `PutAdminAccount$AdminAccount` at all, although `PutAdminAccount`'s own comment says it makes "the SAME resolution `AssociateAdminAccount` makes". `PutAdminAccount`'s only stated reason for not calling the helper is ORDER — the roster must be read before this store's guard is taken and the decision made after the onboarded check — which a helper variant taking an already-read roster (`Option<&BTreeSet<String>>`) preserves exactly. Routing `non_member_account_refusal` and both open-coded sites through that one predicate leaves every response and every existing test unchanged.

## Evidence

The single home of the rule — services/service-com-amazonaws-fms-awsfms-20180101/src/state/organization_roster.rs:97-107:
```rust
pub fn non_member_account_refusal<Eng: Send + Sync + 'static>(
    engine: &Eng, member: &str, account: &str,
) -> Option<InvalidInputException> {
    let accounts = caller_organization_accounts(engine)?;
    if accounts.contains(account) { return None; }
    Some(not_an_organization_member(member, account))
}
```
and its doc (organization_roster.rs:85-93): "The ONE wording this service gives the class, so two operations making the same documented check cannot word it differently." — the claim is about the WORDING only.

Copy 2 — services/service-com-amazonaws-fms-awsfms-20180101/src/ops/put_admin_account.rs:320-328:
```rust
if organization_accounts
    .as_ref()
    .is_some_and(|accounts| !accounts.contains(&input.admin_account))
{
    return Err(PutAdminAccountErrorModeled::InvalidInputException(
        crate::state::not_an_organization_member("AdminAccount", &input.admin_account),
    )
    .into());
}
```
with the comment above it (put_admin_account.rs:312-314): "the same resolution `AssociateAdminAccount` makes for the account IT writes, worded in the one place this service words the class ([`crate::state::not_an_organization_member`])".

Copy 3 — services/service-com-amazonaws-fms-awsfms-20180101/src/ops/list_discovered_resources.rs:256-264:
```rust
// words every refusal of a member documented to name an account of the
// caller's organization ([`crate::state::not_an_organization_member`]),
// so this one and `AssociateAdminAccount`'s cannot drift apart.
if !accounts.contains(account) {
    return Err(ListDiscoveredResourcesErrorModeled::InvalidInputException(
        crate::state::not_an_organization_member("MemberAccountIds", account),
    )
    .into());
}
```
and the roster it tests against — list_discovered_resources.rs:228: `crate::state::organization_accounts(&store, discoverable, now)` — is not the roster the helper reads (organization_roster.rs:57-83, `caller_organization_accounts`), which is the drift this duplication already produced.

The helper's module doc names only two covered members — organization_roster.rs:7-12: "`AssociateAdminAccount`'s `AdminAccount` … and `ListDiscoveredResources`' `MemberAccountIds`" — so `PutAdminAccount`'s copy is not even accounted for there.

Existing test coverage that must stay green and unchanged:
* tests/all/management_account_only_calls.rs:748-750 — the suite keeps ONE copy of the refusal text (`non_member_account_refusal(member, account)`) and its doc at lines 744-747 says the child suite words `PutAdminAccount`'s refusal "through these rather than keeping a second copy of them";
* tests/all/management_account_only_calls/put_admin_account_organization_membership.rs — pins the rule for `PutAdminAccount$AdminAccount`;
* tests/all/discovered_resources.rs:1118 `the_member_account_must_be_one_of_the_organizations_accounts`;
* tests/all/management_account_only_calls.rs:558 `a_member_account_is_refused_whatever_administration_the_organization_holds`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-fms-awsfms-20180101/src/state/organization_roster.rs and read `non_member_account_refusal` (lines 97-107): the roster lookup, the `None`-is-unknown handling and the refusal wording all live there, and the module doc (lines 7-12) enumerates the members the class covers.
2. Open src/ops/put_admin_account.rs lines 320-328: the same lookup and the same `None` handling are written again inline, reusing only `not_an_organization_member`.
3. Open src/ops/list_discovered_resources.rs lines 228 and 256-264: a third copy of the lookup, against a different roster (`organization_accounts`), under a comment claiming it cannot drift from `AssociateAdminAccount`'s.
4. Observe that the three copies already disagree about WHICH roster the account is resolved in, which is the drift the single home exists to prevent.
5. Fix shape: add a roster-taking variant beside `non_member_account_refusal` (e.g. `non_member_account_refusal_in(accounts: Option<&BTreeSet<String>>, member, account)`), have `non_member_account_refusal` delegate to it, and call it from `PutAdminAccount` with the roster it already read before taking the store guard — the ordering `PutAdminAccount` documents is preserved and no response or test changes.
