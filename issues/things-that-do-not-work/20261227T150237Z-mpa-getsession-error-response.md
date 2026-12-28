Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 4c968defae1b088c31cad64b56580ae5c6f9370a

# INVALID_ARN_MESSAGE's census names seven ARN members on five operations — including CancelSession$SessionArn but not GetSession$SessionArn, which the very same screen_session_arn call refuses — while thirteen members on eleven operations answer it

_Filed: 2026-12-27T15:02:36Z_
_Operation: GetSession | Class: error-response_

> _Note: this issue was identified against the code base at commit `4c968defae1b088c31cad64b56580ae5c6f9370a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`INVALID_ARN_MESSAGE` is the service constant this crate refuses the malformed-ARN class with, and its own doc is the one place the crate says WHICH members answer it. That census is a closed list of seven members on five operations: `CancelSession$SessionArn`, `GetPolicyVersion$PolicyVersionArn`, and the `ResourceArn` of the tag family, `GetResourcePolicy` and `ListResourcePolicies`. It then closes the class off — "The members that ADDRESS AN APPROVAL TEAM are the one class recorded otherwise … so the sentence is this service's wording for the rest of the class rather than for all of it."

Thirteen input members on eleven operations actually answer it. The census omits six of them, and the clearest is `GetSession$SessionArn`: `GetSession` and `CancelSession` make the SAME `screen_session_arn(Self::NAME, &input.session_arn)` call, which is `screen_addressed_arn(.., is_session_arn, invalid_arn)` — one refusal, one sentence, two operations — and the census names one of the two. It also omits `ListPolicyVersions$PolicyArn` (`malformed_policy_arn`), `CreateApprovalTeam$Policies[].PolicyArn` (`malformed_policy_reference`), `CreateIdentitySource`'s `IamIdentityCenter$InstanceArn` (`malformed_idc_instance_arn`) and `PrimaryIdentitySourceArn` on both write paths (`malformed_approver_identity_source`).

The crate's own suite states the rule correctly: `tests/all/rejection_wording.rs`'s header says "every other ARN-valued member answers the one fixed sentence `state::INVALID_ARN_MESSAGE`" and that "the rows cross every ARN-carrying member of this service". Nothing behavioural follows — all thirteen answer the right sentence — but the constant's doc is what a maintainer adding an ARN-valued member reads to decide which wording that member earns, and this crate already keeps three wordings apart on exactly this axis. A closed list that names one of a pair of siblings refused by one shared call tells that reader the other sibling belongs to some other wording. Stating the membership once — as "every ARN-valued member except the documented exceptions" — leaves every response and every test unchanged.

## Evidence

The census, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:4790-4798`:
```
/// `ValidationException$Message` is `@required` and the model fixes no text for it, so
/// the rule is RECORDED behaviour: a value that is not a well-formed MPA ARN is refused
/// with 400 `ValidationException` and this one sentence on `CancelSession$SessionArn` and
/// `GetPolicyVersion$PolicyVersionArn` as much as on the `ResourceArn` of the tag family,
/// `GetResourcePolicy` and `ListResourcePolicies`. The members that ADDRESS AN APPROVAL
/// TEAM are the one class recorded otherwise — they report the constraint violation per
/// member ([`addressed_arn::malformed_approval_team_arn`]) — so the sentence is this
/// service's wording for the rest of the class rather than for all of it.
pub const INVALID_ARN_MESSAGE: &str = "Invalid Resource Arn";
```

The sibling the census omits, refused by the SAME call as the one it names — `src/state/addressed_arn.rs:317-319`:
```
pub fn screen_session_arn(action: &str, arn: &str) -> Result<(), ResourceArnRefusal> {
    screen_addressed_arn(action, arn, is_session_arn, invalid_arn)
}
```
`src/ops/cancel_session.rs:199` (NAMED) and `src/ops/get_session.rs:223` (OMITTED) make the identical call:
```
        crate::state::addressed_arn::screen_session_arn(Self::NAME, &input.session_arn).map_err(
```

The other omitted members reaching `invalid_arn()`:
- `src/state/addressed_arn.rs:406` `malformed_policy_arn` -> `src/ops/list_policy_versions.rs:197`
- `src/state/addressed_arn.rs:419` `malformed_policy_reference` -> `src/ops/create_approval_team.rs:286`
- `src/state/addressed_arn.rs:432` `malformed_idc_instance_arn` -> `src/ops/create_identity_source.rs:269`
- `src/state.rs:4433-4441` `malformed_approver_identity_source` (`.then(invalid_arn)`) -> `src/ops/create_approval_team.rs:300` and `src/ops/update_approval_team.rs:281`

The crate's own correct statement of the same rule, `tests/all/rejection_wording.rs:38-41`:
```
//!    ([`state::addressed_arn::malformed_approval_team_arn`]), while every other
//!    ARN-valued member answers the one fixed sentence [`state::INVALID_ARN_MESSAGE`],
//!    which names neither. The rows cross every ARN-carrying member of this service with
//!    values outside its grammar, …
```

And the test that pins the omitted operation answering it, `tests/all/approval_sessions.rs:875-890`:
```
    for (label, session_arn) in cases {
        let (status, body) = get_session(&harness, &session_arn).await;
        assert_eq!(
            status, 400,
…
        assert_eq!(
            message(&body),
            state::INVALID_ARN_MESSAGE,
```

Test coverage the fix must leave untouched: `tests/all/approval_sessions.rs` (GetSession), `tests/all/session_cancellation.rs:565` (CancelSession), `tests/all/policy_version_detail.rs:965`, `tests/all/approver_identity_source_arn.rs:352/379/548/574`, `tests/all/resource_arn_reads.rs:301/610`, `tests/all/resource_policies.rs:591` and `tests/all/rejection_wording.rs:818/1213` pin the sentence on these members; a documentation-only consolidation changes no response and no assertion.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/state.rs:4790-4798`: the constant's doc names the members answering it as `CancelSession$SessionArn`, `GetPolicyVersion$PolicyVersionArn` and the `ResourceArn` of the tag family, `GetResourcePolicy` and `ListResourcePolicies`, and declares the approval-team members "the one class recorded otherwise".
2. Read `src/ops/get_session.rs:223` and `src/ops/cancel_session.rs:199`: both make the identical `screen_session_arn(Self::NAME, &input.session_arn)` call, and `src/state/addressed_arn.rs:317-319` shows that call words its grammar refusal with `invalid_arn` — so both operations answer the sentence, and the census names only one.
3. Grep the crate for the other entry points to the same sentence: `src/state/addressed_arn.rs:406` (`malformed_policy_arn` -> `list_policy_versions.rs:197`), `:419` (`malformed_policy_reference` -> `create_approval_team.rs:286`), `:432` (`malformed_idc_instance_arn` -> `create_identity_source.rs:269`) and `src/state.rs:4433-4441` (`malformed_approver_identity_source` -> `create_approval_team.rs:300`, `update_approval_team.rs:281`) — six more members on five more operations, none of them named.
4. Read `tests/all/rejection_wording.rs:38-41`: the suite states the rule as "every other ARN-valued member" and claims to cross "every ARN-carrying member of this service", so the closed list in the constant's doc is the copy that has drifted.
5. Run `tests/all/approval_sessions.rs` (`:875-890`): `GetSession` answers 400 `ValidationException` with `state::INVALID_ARN_MESSAGE` for a malformed session ARN — the operation the census leaves out.
