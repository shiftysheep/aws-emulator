Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.mpa#AWSFluffyCoreService
Issue-Commit: 1eeb3cc0acd9fe34c56bca4907ce1dbab0204a6d

# CreateApprovalTeam's header announces "Three rules this handler enforces beyond the modelled constraints" and then lists eleven

_Filed: 2026-12-26T07:03:50Z_
_Operation: CreateApprovalTeam | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `1eeb3cc0acd9fe34c56bca4907ce1dbab0204a6d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ops/create_approval_team.rs` opens its rule census with "Three rules this handler enforces beyond the modelled constraints:" and the bullet list immediately under it enumerates ELEVEN rules — the management-account gate, the `ClientToken` replay, the duplicate `Name` conflict, the unsatisfiable M-of-N refusal, the repeated-identity refusal, the approver identity-source ARN screen, the store's team ceiling, the reserved tag namespace, the per-resource tag ceiling, the malformed policy reference and the unattachable policy reference. Each of the eleven is really enforced by the handler below (the code raises all eleven), so the count — not the list — is what is wrong.

The count matters because it is the census a maintainer reads before adding or removing a rule on this write path, and because the two sibling handlers that use the same header convention state their counts exactly: `tag_resource.rs` says "Five rules" over five bullets and `list_tags_for_resource.rs` says "Three rules ... in this order" over three. Only this handler's count is unreachable from the list beneath it, so a reader who trusts it (or who diffs the count against the code) is told three of the eleven refusals this create decides are somebody else's. Correcting the number changes no response and no test.

## Evidence

The miscount — `services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/create_approval_team.rs:8`:
```
//! Three rules this handler enforces beyond the modelled constraints:
```
The eleven bullets under it, at `create_approval_team.rs:10, 22, 26, 27, 30, 32, 41, 44, 48, 55, 60`:
```
//! * Setting an organization's approval teams up is restricted to its MANAGEMENT
//! * `ClientToken` (`@idempotencyToken`) replay returns the ANSWER the first call gave:
//! * A `Name` a live team already holds earns `ConflictException` (409).
//! * An `MofN` strategy asking for more approvals (M) than the team has approvers (N)
//! * `Approvers` naming one identity twice earns `ValidationException` (400): a repeat
//! * An approver whose `PrimaryIdentitySourceArn` addresses no identity source of this
//! * The store holds at most [`crate::state::MAX_APPROVAL_TEAMS`] teams; past that the
//! * `Tags` naming a key in the namespace AWS reserves for its own tags
//! * `Tags` naming more than [`crate::state::MAX_TAGS_PER_RESOURCE`] tags earns
//! * `Policies` naming a value that is not a qualified policy reference at all
//! * `Policies` naming a policy version the catalog does not hold, or one whose
```
All eleven are enforced in the handler: `create_approval_team.rs:261` (management account), `:286` (malformed policy reference), `:300` (approver identity source), `:310` (repeated identity), `:330` (unsatisfiable M-of-N), `:351` (both tag rules via `create_tags_refusal`), `:385` (`ClientToken` replay), `:394` (`name_index` conflict), `:407` (`MAX_APPROVAL_TEAMS`), `:432` (`unattachable_policy_reference`).

The convention the two siblings keep exactly — `src/ops/tag_resource.rs:9` "//! Five rules this handler enforces beyond the modelled constraints:" over five bullets (`:11, :15, :18, :24, :29`), and `src/ops/list_tags_for_resource.rs:7` "//! Three rules this handler enforces beyond the modelled constraints, in this order:" over three bullets (`:9, :13, :18`).

Test coverage a count-only fix must leave untouched: `tests/all/write_path_input_validation.rs`, `tests/all/create_tag_ceiling.rs`, `tests/all/reserved_tag_namespace.rs`, `tests/all/idempotent_create_replay.rs`, `tests/all/approval_team_lifecycle.rs` and `tests/all/policy_attachment_status.rs` pin the eleven refusals themselves.

## Steps to Reproduce

1. Read services/service-com-amazonaws-mpa-awsfluffycoreservice/src/ops/create_approval_team.rs:8 — "Three rules this handler enforces beyond the modelled constraints:".
2. Count the bullets directly under it (lines 10, 22, 26, 27, 30, 32, 41, 44, 48, 55, 60): eleven, not three.
3. Check each against the handler body: lines 261, 286, 300, 310, 330, 351, 385, 394, 407 and 432 raise all eleven, so the list is right and the count is wrong.
4. Compare with the siblings that use the same header convention: src/ops/tag_resource.rs:9 says "Five rules" over five bullets and src/ops/list_tags_for_resource.rs:7 says "Three rules" over three.
