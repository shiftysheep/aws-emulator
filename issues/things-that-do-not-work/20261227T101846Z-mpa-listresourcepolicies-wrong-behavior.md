Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 4fe709437c13a9436fe2da4f0447925938735ef5

# The not-found census is written three times in state.rs and all three disagree: "every ARN-addressed resource lookup", then "four" named operations, then five — while nine handlers answer it

_Filed: 2026-12-27T10:18:46Z_
_Operation: ListResourcePolicies | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `4fe709437c13a9436fe2da4f0447925938735ef5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`resource_not_found()` is the service constant every ARN-addressed lookup of this service refuses an ARN that resolves to nothing with. Which operations those are is stated THREE times in `src/state.rs`, and no two of the three statements agree — nor does any of them agree with the handlers that actually call the constructor.

1. The module header calls it "the one message every ARN-addressed resource lookup in this service answers with" — unbounded.
2. `RESOURCE_NOT_FOUND_MESSAGE`'s own doc narrows that to a closed list of FOUR: `GetApprovalTeam`, `StartActiveApprovalTeamDeletion`, `ListPolicyVersions`, `GetResourcePolicy`.
3. Thirty lines further down, `required_resource_not_found`'s doc — which exists precisely to say which operations answer the OTHER sentence and which answer this one — names FIVE: the same four plus `ListSessions`.

Nine handlers call `crate::state::resource_not_found()`. Both closed lists omit `ListResourcePolicies`, `GetIdentitySource`, `GetPolicyVersion` and `UpdateApprovalTeam`, and the four-item list additionally omits `ListSessions` that the five-item list names. `ListResourcePolicies` is the clearest case: its own handler header points the reader at that shared decision ("The one sentence every ARN-addressed lookup of this service answers with (`crate::state::resource_not_found`)") and the census it points at does not list the operation doing the pointing.

Nothing behavioural follows — all nine answer the same correct sentence — but the census is what a maintainer reads before adding or moving a not-found refusal, and the crate has already split this sentence from a second one (`required_resource_not_found`) and a third (`tagged_resource_not_found`) on exactly this axis. Two drifted copies of the membership list, disagreeing with each other, tell that reader that four (or five) of the nine refusals belong to somebody else. The fix is to state the membership once (or state it as "every ARN-addressed lookup", naming only the two documented exceptions), leaving every response and every test unchanged.

## Evidence

Statement 1 — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:239-241`:
```
//! * [`resource_not_found`] — the one message every ARN-addressed resource lookup in
//!   this service answers with ([`RESOURCE_NOT_FOUND_MESSAGE`]), for the resources whose
//!   existence it does report.
```

Statement 2 — `src/state.rs:4724-4729` (FOUR, named):
```
/// `ResourceNotFoundException$Message` is `@required` with `@length(max: 1000)` and the
/// model fixes no text for it, so the rule is RECORDED behaviour: four ARN-addressed
/// operations (`GetApprovalTeam`, `StartActiveApprovalTeamDeletion`, `ListPolicyVersions`,
/// `GetResourcePolicy`) answer one and the same sentence for an ARN that resolves to
/// nothing, independent of the operation and of the ARN supplied.
```

Statement 3 — `src/state.rs:4762-4764` (FIVE, named, adding `ListSessions`):
```
/// operation is recorded wording it so. An operation that merely LOOKS a resource up —
/// `GetApprovalTeam`, `ListSessions`, `StartActiveApprovalTeamDeletion`,
/// `ListPolicyVersions`, `GetResourcePolicy` — answers [`resource_not_found`] instead.
```

The code — NINE handlers construct it (`grep -rn 'resource_not_found()' src/`):
- `src/ops/list_resource_policies.rs:239`  `crate::state::resource_not_found(),`
- `src/ops/get_identity_source.rs:253`     `crate::state::resource_not_found(),`
- `src/ops/get_policy_version.rs:211`      `crate::state::resource_not_found(),`
- `src/ops/update_approval_team.rs:347`    `crate::state::resource_not_found(),`
- `src/ops/get_approval_team.rs:223`, `src/ops/list_sessions.rs:290`, `src/ops/start_active_approval_team_deletion.rs:229`, `src/ops/list_policy_versions.rs:233`, `src/ops/get_resource_policy.rs:213`

The omitted operation pointing AT the census, `src/ops/list_resource_policies.rs:238-241`:
```
            // The one sentence every ARN-addressed lookup of this service answers with
            // (`crate::state::resource_not_found`); the tag family's verbatim-ARN
            // message is that family's, not this read's.
            return Err(ListResourcePoliciesErrorModeled::ResourceNotFoundException(
                crate::state::resource_not_found(),
```

Test coverage the fix must leave untouched: `tests/all/resource_arn_reads.rs`, `tests/all/resource_policies.rs`, `tests/all/arn_addressed_resource_inventory.rs` and `tests/all/approval_team_lifecycle.rs` pin the 404 sentence on these reads; a documentation-only consolidation changes no response and no assertion.

## Steps to Reproduce

1. Read `src/state.rs:239-241`: the shared constant is "the one message every ARN-addressed resource lookup in this service answers with".
2. Read `src/state.rs:4724-4729`: the same rule is now a closed list of "four ARN-addressed operations (GetApprovalTeam, StartActiveApprovalTeamDeletion, ListPolicyVersions, GetResourcePolicy)".
3. Read `src/state.rs:4762-4764`: the sibling constructor's doc states the same membership as FIVE operations, adding `ListSessions` — so the two closed lists already contradict each other.
4. Run `grep -rn 'resource_not_found()' services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/`: nine handlers construct it, including `list_resource_policies.rs:239`, `get_identity_source.rs:253`, `get_policy_version.rs:211` and `update_approval_team.rs:347`, none of which either list names.
5. Read `src/ops/list_resource_policies.rs:238-241`: that handler cites the census as "the one sentence every ARN-addressed lookup of this service answers with", while the census it cites does not list it.
