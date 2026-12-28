Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 8d29e9a3ecbfde59e12cc99cd28a5108e08eb253

# The crate README's census of the ARN members with no modelled grammar names two of the three, omitting the approver's PrimaryIdentitySourceArn that both write paths screen themselves

_Filed: 2026-12-28T00:33:32Z_
_Operation: UpdateApprovalTeam | Class: error-response_

> _Note: this issue was identified against the code base at commit `8d29e9a3ecbfde59e12cc99cd28a5108e08eb253`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states ONE rule for where the malformed-ARN class is decided: a member whose ARN grammar the MODEL declares is taken off the framework's constraint boundary with `skip_validation` and judged by the handler, and a member the model gives NO ARN grammar "has nothing to take off the boundary" and is judged by a predicate `src/state.rs` holds for its resource kind. The README closes that sentence with a parenthetical naming the members in the second class — `(ResourceArn, IdentitySourceArn)` — and that list is short by one.

`ApprovalTeamRequestApprover$PrimaryIdentitySourceArn` is also modelled as a bare `String` with `@length(max: 1000)` and no `@pattern`, is also absent from every `skip_validation` list in `src/ops/types/`, and is also judged by a predicate `src/state.rs` holds for its resource kind (`malformed_approver_identity_source` -> `addresses_identity_source`), raised by this handler at `update_approval_team.rs:281` and by `create_approval_team.rs:300`. `src/state/addressed_arn.rs`'s own header — the module the README points the reader at for this very rule — names all THREE homes of the class, and `src/state.rs`'s refusal census lists `malformed_approver_identity_source` as one of its entries. So the crate carries two disagreeing statements of the same closed membership list.

Nothing behavioural follows: the member IS screened, and with the sentence its class takes (`invalid_arn`, not the member-naming identity-source sentence). But this parenthetical is the list a maintainer reads before adding an ARN-valued member or moving a refusal, and it is the list that decides whether a new member needs `skip_validation` or a state-side predicate. A list that names two of three tells that reader an approver's identity-source reference belongs to the boundary walk, which the next sentence ("Nothing else is taken off the boundary: every other member of every shape is still refused by the boundary walk") then reads as a claim that the boundary refuses it — the opposite of what `update_approval_team.rs:275-289` does. The fix is to state the membership once (or name the third member beside the other two), leaving every response and every test unchanged.

## Evidence

The short list — `services/service-com-amazonaws-mpa-awsfluffycoreservice/README.md:104-110`:
```
So each ARN-valued member whose grammar the MODEL declares carries `skip_validation`
for itself on its input shape in `src/ops/types/`, and that grammar — the member's own
`@pattern` and `@length`, named on the predicate — lives in `src/state/addressed_arn.rs`;
a member the model gives no ARN grammar (`ResourceArn`, `IdentitySourceArn`) has nothing
to take off the boundary and is judged by the predicate `src/state.rs` holds for its
resource kind. Nothing else is taken off the boundary: every other member of every shape
is still refused by the boundary walk.
```

The full list, in the module the README cites — `src/state/addressed_arn.rs:32-37`:
```
//! is decided ONE rule for the whole service: those members are now
//! refused exactly where the members the model gives no ARN grammar always were
//! ([`super::screen_resource_arn`] for `ResourceArn`,
//! [`super::screen_identity_source_arn`] for the member that addresses an identity source,
//! [`super::malformed_approver_identity_source`] for an approver's identity source).
```

The same third member in `state.rs`'s refusal census — `src/state.rs:277-280`:
```
//! * [`malformed_approver_identity_source`] — the malformed-ARN refusal either write path
//!   that takes an approver list answers a `PrimaryIdentitySourceArn` that addresses no
//!   identity source of this service with ([`addresses_identity_source`], the same
//!   predicate the two operations addressed by such an ARN apply).
```

The model confirms the member is in the "no ARN grammar" class — `smithy_query(query="shape",shape="ApprovalTeamRequestApprover")`:
```
"PrimaryIdentitySourceArn": {"target": "String", "required": true, "length": {"max": 1000},
 "doc": "<p>Amazon Resource Name (ARN) for the identity source. ..."}
```
(no `pattern`), and `grep -rn skip_validation src/ops/types/` lists only `Arn`, `ApprovalTeamArn`, `SessionArn`, `PolicyArn`, `PolicyVersionArn` and `InstanceArn` — never `PrimaryIdentitySourceArn`.

This handler is one of the two that therefore raises the class itself — `src/ops/update_approval_team.rs:275-289`:
```
            // `PrimaryIdentitySourceArn` is documented to carry the identity source's ARN
            // and the model gives it no pattern, so the boundary validator passes a value
            // that addresses no identity source: this service's own rule for every member
            // that carries an identity source's ARN refuses it here, ...
            if let Some(malformed) = crate::state::malformed_approver_identity_source(
```
and its own header says the same at `src/ops/update_approval_team.rs:48-56` ("the member carries no ARN `@pattern`, so this is where that class is refused"), as does `src/ops/create_approval_team.rs:33-40`.

Test coverage a documentation-only consolidation must leave untouched: `tests/all/write_path_input_validation.rs`, `tests/all/approver_identity_source_arn.rs` and `tests/all/malformed_arn_wording_census.rs` pin the 400 and its sentence for this member; no response and no assertion changes.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-mpa-awsfluffycoreservice/README.md:104-110`: the members the model gives no ARN grammar are listed as exactly `(ResourceArn, IdentitySourceArn)`, and the next sentence states that nothing else is taken off the boundary.
2. Read `src/state/addressed_arn.rs:32-37`, the module that sentence points at: the same class has THREE homes — `screen_resource_arn` for `ResourceArn`, `screen_identity_source_arn` for the member that addresses an identity source, and `malformed_approver_identity_source` for an approver's identity source.
3. Run `smithy_query(query="shape",shape="ApprovalTeamRequestApprover")`: `PrimaryIdentitySourceArn` targets plain `String` with `@length(max: 1000)` and no `@pattern`, so it is in the second class, not the first.
4. Run `grep -rn 'skip_validation' services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/types/`: the member is in no `skip_validation` list, because there is no modelled ARN constraint to take off the boundary.
5. Read `src/ops/update_approval_team.rs:275-289` and `src/ops/create_approval_team.rs:300-307`: both write paths screen the member themselves with `crate::state::malformed_approver_identity_source`, so the README's closed list is short by one and its 'nothing else is taken off the boundary' sentence reads as a claim the boundary refuses a member no boundary constraint exists for.
