Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.fms#AWSFMS_20180101
Issue-Commit: 0fad34ea1fafbcb00cf40738437c61326f678a22

# An ORG_UNIT entry in a policy's IncludeMap/ExcludeMap scopes nothing, although the crate already reads the Organizations store that holds the OU hierarchy

_Filed: 2026-12-25T21:52:20Z_
_Operation: ListComplianceStatus | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0fad34ea1fafbcb00cf40738437c61326f678a22`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

A policy's `IncludeMap` / `ExcludeMap` may key its scope by `ACCOUNT` or by `ORG_UNIT`, and the model states what an `ORG_UNIT` entry means: specifying an OU IS specifying every account in it. This crate resolves only the `ACCOUNT` key: `policy_scope_accounts_within`'s private `scoped_accounts` reads `map.get(SCOPE_ID_TYPE_ACCOUNT)` and nothing else, so an `ORG_UNIT` entry contributes no account at all.

Because `included` is true as soon as ANY id list in the `IncludeMap` is non-empty, a policy whose `IncludeMap` is `{"ORG_UNIT": ["ou-..."]}` is stored (PutPolicy accepts it — `validate_policy_document` only refuses a document that scopes with BOTH maps) and then applies to ZERO accounts. The same omission runs the other way for `ExcludeMap`: an OU the policy excludes is not excluded at all, so every account in it stays in scope.

Since `policy_scope_in_organization` is the one resolution every (policy, member account) surface of this crate answers from, the whole compliance/protection plane goes silent for an OU-scoped policy:

* `ListComplianceStatus` reports an EMPTY `PolicyComplianceStatusList`;
* `GetComplianceDetail` answers `ResourceNotFoundException` for every account in the OU;
* `GetViolationDetails` answers `ResourceNotFoundException` for the same pairs;
* `GetProtectionStatus` answers `ResourceNotFoundException` for a `MemberAccountId` in the OU, and serves no attack of it when none is named.

The reason the crate gives for this is that the OU membership is "membership Organizations holds and this emulator stands in for no Organizations". That reason is false in this repository: this very crate already reads the Organizations emulator's store through the shared engine — `caller_organization_accounts` for the account roster and `caller_organization_management_account` for the management account — and that store holds the whole OU hierarchy (`organizational_units`, the parent->child `children` edges, and `accounts`). So this is not a service the emulator lacks; it is a sibling cross-service read this one path skips.

This is NOT the already-fixed `AccountScope` gap (20261202T143605Z-fms-listcompliancestatus-wrong-behavior, "A delegated administrator's AccountScope governs nothing") nor the already-fixed roster gap (20261224T175559Z-fms-getcompliancedetail-wrong-behavior): both of those are about the ACCOUNT-keyed half. This one is the `ORG_UNIT`-keyed half of the same two maps, which is still unresolved.

## Evidence

MODEL (`com.amazonaws.fms#Policy$IncludeMap`, verbatim via smithy_query): "Specifies the Amazon Web Services account IDs and Organizations organizational units (OUs) to include in the policy. Specifying an OU is the equivalent of specifying all accounts in the OU and in any of its child OUs, including any child OUs and accounts that are added at a later time." … "Specify OUs by setting the key to ORG_UNIT. For example, the following is a valid map: {"ORG_UNIT" : ["ouid111", "ouid112"]}." `Policy$ExcludeMap` carries the identical sentence pair.

CODE that does the opposite — services/service-com-amazonaws-fms-awsfms-20180101/src/state.rs:1830-1843:
```rust
/// The account ids a scope map names, or none when it names no account.
fn scoped_accounts(
    map: Option<&HashMap<String, Vec<String>>>,
) -> BTreeSet<String> {
    map.and_then(|map| map.get(SCOPE_ID_TYPE_ACCOUNT))
        .map(|scoped| {
            scoped.iter().filter(|id| is_account_id(id)).map(String::clone).collect()
        })
        .unwrap_or_default()
}
```
and state.rs:1849-1861, where an ORG_UNIT-only map still counts as an inclusion and therefore yields an EMPTY scope:
```rust
let included = policy.include_map.as_ref()
    .is_some_and(|map| map.values().any(|ids| !ids.is_empty()));
let policy_scope: BTreeSet<String> = if included {
    scoped_accounts(policy.include_map.as_ref())
} else { /* organization minus excluded ACCOUNT ids */ };
```
(`SCOPE_ID_TYPE_ACCOUNT` is "ACCOUNT" — state.rs:414, whose own doc says "the only other key, `ORG_UNIT`, holds organizational-unit ids".)

THE COMMENT ADMITTING THE GAP, and the reason it gives — state.rs:1762-1767:
```
/// An `ORG_UNIT` key contributes no accounts: specifying an OU "is the
/// equivalent of specifying all accounts in the OU and in any of its child
/// OUs", which is membership Organizations holds and this emulator stands in
/// for no Organizations — so those accounts are UNKNOWN here rather than
/// guessed at, and a policy scoped only to OUs applies to no account this
/// store can name.
```

THE SAME CRATE CONTRADICTING THAT REASON — services/service-com-amazonaws-fms-awsfms-20180101/src/state/organization_roster.rs:70-96:
```rust
pub fn caller_organization_accounts<Eng: Send + Sync + 'static>(engine: &Eng) -> Option<BTreeSet<String>> {
    let state = ::service_com_amazonaws_organizations_awsorganizationsv20161128::state::service_state(engine)?;
    let store = state.lock();
    let organization = store.caller_organization()?;
    ...
    if managed { accounts.extend(store.accounts.keys().cloned()); }
```
and src/state/management_account.rs:97-108 (`caller_organization_management_account`), which reads the same store. The store those two read HOLDS the hierarchy — services/service-com-amazonaws-organizations-awsorganizationsv20161128/src/state.rs:86-96:
```rust
pub organizational_units: BTreeMap<String, OrganizationalUnitRecord>,
/// The hierarchy edges, keyed by parent id (a root id or an OU id) ...
...
pub accounts: BTreeMap<String, AccountRecord>,
```
with `child_organizational_unit_ids(parent_id)` (organizations state.rs:907) and `parent_exists` (:900) already exposed for walking it.

TEST COVERAGE that pins the current answer, and whose stated reason is the one refuted above — services/service-com-amazonaws-fms-awsfms-20180101/tests/all/compliance_status.rs:549-556:
```rust
ScopeRow {
    name: "organizational-units-only",
    // An OU is "the equivalent of specifying all accounts in the OU",
    // which is membership Organizations holds and this emulator does not.
    include: Some(json!({ "ORG_UNIT": ["ou-abc1-12345678"] })),
    exclude: None,
    expected: &[],
},
```
Same row in tests/all/compliance_detail.rs:353, tests/all/member_accounts.rs:309, tests/all/member_account_policy_scope.rs:150 and tests/all/member_account_policy_scope/organizations_roster_scope.rs:167 — all of them assert the empty scope on the strength of that same sentence. tests/all/policy_document_validation.rs:635 confirms an ORG_UNIT-only `IncludeMap` is ACCEPTED by PutPolicy, so the policy really is stored with a scope that resolves to nothing.

## Steps to Reproduce

1. In the Organizations emulator: CreateOrganization, then CreateOrganizationalUnit to get `ou-abc1-12345678`, then create (or MoveAccount) a member account B so that B's parent is that OU.
2. In FMS: AssociateAdminAccount with the organization's management account so the administrator gate is open.
3. PutPolicy with `Policy.IncludeMap = {"ORG_UNIT": ["ou-abc1-12345678"]}` — observe HTTP 200 and note the minted `PolicyId` P (src/ops/put_policy.rs:542 `validate_policy_document` accepts it; only a document scoping with BOTH maps is refused).
4. POST ListComplianceStatus `{"PolicyId": P}`. Observed: `PolicyComplianceStatusList` is empty. Expected per `Policy$IncludeMap`: one `PolicyComplianceStatus` per account in the OU, i.e. one for B.
5. POST GetComplianceDetail `{"PolicyId": P, "MemberAccount": B}`. Observed: `ResourceNotFoundException` (src/ops/get_compliance_detail.rs:217-228 refuses because `policy_applies_to_organization_account` is false). Expected: the compliance detail of B.
6. Repeat with GetViolationDetails and with GetProtectionStatus `{"PolicyId": P, "MemberAccountId": B}` for a SHIELD_ADVANCED policy — both answer `ResourceNotFoundException` for the same reason.
7. Now the inverse: PutPolicy with no `IncludeMap` and `ExcludeMap = {"ORG_UNIT": ["ou-abc1-12345678"]}`. POST ListComplianceStatus. Observed: B is still reported. Expected: B is excluded, because the OU it sits in is excluded.
8. Read src/state.rs:1830-1843 and 1849-1861 — only `SCOPE_ID_TYPE_ACCOUNT` is consulted — then src/state/organization_roster.rs:70-96, which already reads the Organizations store the comment at src/state.rs:1762-1767 says this emulator does not have.
