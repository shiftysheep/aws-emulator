Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.signerdata#SignerDataPlane
Issue-Commit: 69e137ad8296741ecd0a9c9447070408db167b73

# The every-broken-rule gate runs the bounded re-reading walk on every request that breaks no rule, which its own doc says it hands straight on

_Filed: 2026-12-27T11:06:34Z_
_Operation: GetRevocationStatus | Class: maintainability_

> _Note: this issue was identified against the code base at commit `69e137ad8296741ecd0a9c9447070408db167b73`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`StatingEveryBrokenRule::every_broken_rule` guards the expensive re-reading walk with `worth_walking(&violations)` alone. `worth_walking` is true for TWO sets: the single absence a stopped read produces, AND the EMPTY set — i.e. every request that satisfies every modelled constraint, which is every request this endpoint actually serves with a 200. So on the success path the gate still drives `unstated_members::<S>` (a multi-pass re-deserialization of the request, with a yield point between passes) and then throws the result away: with `violations == []`, `stating_every_violation` returns `violations` unchanged, because its first line bails unless `states_one_absence(&violations)` holds, and `states_one_absence(&[])` is false. The result is always `[]`, `stated.len() > 1` is always false, and the request is delegated anyway.

Two statements in this crate say that must not happen. The module header says the gate "hands a request hiding nothing behind the first absence straight to the layers behind it", and the function's own doc says "the re-reading walk is asked only where a read that stopped at the first absent member may be hiding the rest". A request with no violations hides nothing behind any absence, yet it is not handed straight on — it is read a second time first.

The shared wrapper this gate is modelled on, in the very module it cites, carries exactly the guard that is missing here: `StatingEveryAbsence::unserved` short-circuits on `violations.is_empty()` when it has nothing else to ask about, and its field doc spells out why ("a request that breaks no rule is never read a second time at all"). The only reason the EMPTY-set branch of `worth_walking` exists is a union-typed member whose arity no violation can carry; `GetRevocationStatusRequest` has no union member (its five members are a timestamp, three strings and a list of strings), so that branch can never find anything for this operation.

Adding the same `violations.is_empty()` short-circuit changes no response and no clause: the gate's answer on that path is already provably `None`.

## Evidence

This crate's claims:
- `services/service-com-amazonaws-signerdata-signerdataplane/src/service/every_broken_rule.rs:21-25`: "This is the gate that closes it, in front of this service's one operation: it asks the tree's own re-reading walk ([`service_common::unstated_members`]) ... and hands a request hiding nothing behind the first absence **straight to the layers behind it**."
- `every_broken_rule.rs:78-80`: "the re-reading walk is asked **only where a read that stopped at the first absent member may be hiding the rest** ([`service_common::unstated_members::worth_walking`])."

The code under those claims (`every_broken_rule.rs:85-98`):
```
85  let violations = ::service_common::validation::refusing_violations::<S>(protocol, req);
86  if !::service_common::unstated_members::worth_walking(&violations) {
87      return None;
88  }
89  let unstated = ::service_common::unstated_members::unstated_members::<S>(protocol, req).await;
90  let stated = ::service_common::unstated_members::stating_every_violation::<S>(
...
98  (stated.len() > 1).then_some(stated)
```

Why the guard admits a request that breaks no rule, and why the walk is then dead work:
- `services/common/src/unstated_members.rs:406-408`: `pub fn worth_walking(violations: &[Violation]) -> bool { violations.is_empty() || states_one_absence(violations) }`
- `services/common/src/unstated_members.rs:412-416`: `fn states_one_absence(violations: &[Violation]) -> bool { match violations { [only] => only.kind == ViolationKind::MissingRequiredMember, _ => false } }` — false for `[]`.
- `services/common/src/unstated_members.rs:337-339`: `if omitted.is_empty() || !states_one_absence(&violations) { return violations; }` — so with no violations, `stating_every_violation` hands back `[]`.

The sibling wrapper in the same cited module, which has the guard:
- `services/common/src/unstated_members.rs:948`: `if !worth_walking(&violations) || (violations.is_empty() && further.is_none()) { return None; }`
- `services/common/src/unstated_members.rs:854-857`: "`None` for an operation whose refusals are the absences alone — in which case **a request that breaks no rule is not read a second time at all**."

The EMPTY branch cannot find anything for this operation: `services/common/src/unstated_members.rs:398-404` says it exists for "NO violation at all, where a union whose arity is broken is what the walk can still find", and `GetRevocationStatusRequest` declares no union member (`smithy_query(query="operation", operation="GetRevocationStatus")`: `signatureTimestamp` timestamp, `platformId`/`profileVersionArn`/`jobArn` strings, `certificateHashes` list).

Test coverage that must stay unchanged (all currently pass and would still pass):
- `tests/all/refusal_clause_wording.rs:346` `a_request_that_breaks_no_constraint_is_still_served` — pins the 200 path the extra walk runs on.
- `tests/all/refusal_clause_wording.rs:792` `every_rule_the_request_broke_is_stated_in_one_refusal` — pins the multi-clause refusal the gate exists for.
- `tests/all/revocation_status.rs:638` `revoked_entities_are_the_revoked_entities_and_only_those`.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-signerdata-signerdataplane/src/service/every_broken_rule.rs:81-99`: the only guard before the `await` on `unstated_members::<S>` is `worth_walking(&violations)`.
2. Read `services/common/src/unstated_members.rs:406-408`: `worth_walking` returns true when `violations.is_empty()`, i.e. for every request that satisfies the model — the requests this endpoint answers 200 for.
3. Read `services/common/src/unstated_members.rs:337-339` and `412-416`: with an empty violation list `stating_every_violation` returns it unchanged, so `stated.len() > 1` is false and the gate returns `None` regardless of what the walk found.
4. Compare `services/common/src/unstated_members.rs:948`, the shared wrapper in the module this gate cites, which adds `|| (violations.is_empty() && further.is_none())` for exactly this case, documented at lines 854-857 as "a request that breaks no rule is not read a second time at all".
5. Conclude: every well-formed `GET /revocations` is deserialized an extra time by a walk whose result is discarded, although `every_broken_rule.rs:21-25` and `:78-80` state such a request is handed straight to the layers behind the gate.
