Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 3aa86b4dcde90d58a66aaeeab6c169a83e0384e6

# GetIdentitySource's header says the framework boundary refuses and `service.rs` words the malformed-ARN class for GetApprovalTeam$Arn and GetPolicyVersion$PolicyVersionArn — both members carry skip_validation and both handlers raise it themselves

_Filed: 2026-12-27T11:40:15Z_
_Operation: GetIdentitySource | Class: error-response_

> _Note: this issue was identified against the code base at commit `3aa86b4dcde90d58a66aaeeab6c169a83e0384e6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`get_identity_source.rs`'s header explains why `IdentitySourceArn`'s malformed-ARN refusal is this handler's, and contrasts it with two named sibling members: "on the ARN-addressed reads whose member DOES carry one (`GetApprovalTeam$Arn`, `GetPolicyVersion$PolicyVersionArn`) the framework's boundary refuses it and [`crate::service`] words it".

Both halves of that contrast are false, and the crate states the opposite rule in capitals two files away:

* `src/state/addressed_arn.rs`'s header opens with "RULE: a value that is not a well-formed MPA ARN of the kind its member carries is refused by the OPERATION, on its modelled error channel — `ValidationException` (400) — and never by the framework's constraint boundary", and says each such member is taken OFF the boundary with `skip_validation`.
* `GetApprovalTeamInput` carries `skip_validation = ["Arn"]` and `GetPolicyVersionInput` carries `skip_validation = ["PolicyVersionArn"]`, so the boundary validator does not see either pattern at all; each handler raises the class itself (`screen_approval_team_arn` in `get_approval_team.rs`, `malformed_policy_version_arn` in `get_policy_version.rs`).
* `crate::service`'s `override_refusal` returns `None` and says so explicitly: "This service rewords NOTHING here, and the malformed Amazon Resource Name … is deliberately not reworded here either, because this seam cannot publish it where the model says it goes." So `crate::service` words no ARN refusal for any member.

The sentence therefore describes the arrangement this crate deliberately moved away from — a boundary-rendered refusal writes the message under a key that is not a member of `ValidationException`, which is the exact defect the `skip_validation` split exists to prevent and which an already-fixed issue in this crate was filed for. Nothing behavioural follows today: all three members are refused by their own handlers. The defect is that a maintainer reading this header is told the two patterned ARN members are the boundary's business, which is the one conclusion that would undo the split. The fix is to state the rule as `addressed_arn.rs` states it, leaving every response and every test unchanged.

## Evidence

The claim, `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/get_identity_source.rs:23-28`:
```
//!   `ValidationException` (400), decided before the account boundary and before anything
//!   is looked up. The member carries no ARN `@pattern` of its own here
//!   (`length(max: 1000)` only), so this handler is where that class is refused; on the
//!   ARN-addressed reads whose member DOES carry one (`GetApprovalTeam$Arn`,
//!   `GetPolicyVersion$PolicyVersionArn`) the framework's boundary refuses it and
//!   [`crate::service`] words it, so this service answers one ARN that names no resource
//!   of the kind asked for one way.
```

The rule it contradicts, `src/state/addressed_arn.rs:6-8` and `:26-30`:
```
//! RULE: a value that is not a well-formed MPA ARN of the kind its member carries is
//! refused by the OPERATION, on its modelled error channel — `ValidationException` (400)
//! — and never by the framework's constraint boundary.
```
```
//! member absent and reads no message. So every member that carries an ARN is taken OFF
//! the boundary — `skip_validation` for that member on its input shape in
//! `crate::ops::types` — and judged here, which also makes the malformed-ARN class ONE
//! rule for the whole service
```

The two named members are off the boundary — `src/ops/types/get_approval_team_types.rs:19-22`:
```
#[smithy_macros::smithy(
    shape = "com.amazonaws.mpa#GetApprovalTeamRequest",
    skip_validation = ["Arn"]
)]
```
and `src/ops/types/get_policy_version_types.rs:18-21`:
```
#[smithy_macros::smithy(
    shape = "com.amazonaws.mpa#GetPolicyVersionRequest",
    skip_validation = ["PolicyVersionArn"]
)]
```

and both handlers raise the class themselves — `src/ops/get_approval_team.rs:197-205`:
```
        crate::state::addressed_arn::screen_approval_team_arn(Self::NAME, "Arn", &input.arn)
            .map_err(|refusal| match refusal {
                crate::state::ResourceArnRefusal::Invalid(exception) => {
                    GetApprovalTeamErrorModeled::ValidationException(exception)
```
`src/ops/get_policy_version.rs:191-195`:
```
        if let Some(refusal) =
            crate::state::addressed_arn::malformed_policy_version_arn(&input.policy_version_arn)
        {
            return Err(GetPolicyVersionErrorModeled::ValidationException(refusal).into());
        }
```

And `crate::service` words none of them — `src/service.rs:213-216` and `:236-237`:
```
        // This service rewords NOTHING here, and the malformed Amazon Resource
        // Name — the one class it does state its own text for
        // ([`crate::state::INVALID_ARN_MESSAGE`] for most members, the
        // per-member constraint report
```
```
        let _ = refusal;
        None
```

Test coverage the fix must leave untouched: `tests/all/approval_team_arn_refusal_wording.rs` and `tests/all/rejection_wording.rs` pin that `GetApprovalTeam$Arn` and `GetPolicyVersion$PolicyVersionArn` are refused on the modelled error channel with the `Message` member present, and `tests/all/identity_source_arn_addressing.rs` pins the `IdentitySourceArn` sentence; a documentation-only correction changes no response and no assertion.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/get_identity_source.rs:23-28`: it says the malformed-ARN class for `GetApprovalTeam$Arn` and `GetPolicyVersion$PolicyVersionArn` is refused by "the framework's boundary" and worded by `crate::service`.
2. Read `src/state/addressed_arn.rs:6-8`: the crate's stated RULE is that the class is refused by the OPERATION "and never by the framework's constraint boundary".
3. Grep `skip_validation` under `src/ops/types/`: `get_approval_team_types.rs:21` carries `skip_validation = ["Arn"]` and `get_policy_version_types.rs:20` carries `skip_validation = ["PolicyVersionArn"]`, so the boundary never applies either pattern.
4. Read `src/ops/get_approval_team.rs:197-205` and `src/ops/get_policy_version.rs:191-195`: each handler raises the refusal itself on its own modelled `ValidationException`.
5. Read `src/service.rs:201-238`: `override_refusal` returns `None` and states that this service rewords nothing there, and that the malformed-ARN class is "deliberately not reworded here" — so `crate::service` words no such refusal for any member.
