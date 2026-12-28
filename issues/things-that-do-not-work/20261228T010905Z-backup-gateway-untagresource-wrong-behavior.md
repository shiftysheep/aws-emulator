Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.backupgateway#BackupOnPremises_v20210101
Issue-Commit: 0e89f43af3e107b7a0d15b6c8faf46c22a2feef1

# UntagResource's own body rule is missing from both crate censuses that claim to span every such rule/condition

_Filed: 2026-12-28T01:09:05Z_
_Operation: UntagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0e89f43af3e107b7a0d15b6c8faf46c22a2feef1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UntagResource` has a rule of its own about the request BODY — the reserved `aws:` tag-key namespace, enforced by `crate::state::validate_tag_keys` BEFORE the shared resource-identifier gate — and it answers it with the service-common `ValidationException` carrying NO `ErrorCode` member. The handler does this, and the operation's own `## Errors` census states it.

Two censuses in this crate that make categorical claims about exactly this class omit `UntagResource`:

1. `tests/all/request_body_rules_precede_the_arn_gate.rs` states it spans "every one of this service's operations that has both a body rule of its own and an ARN member" and then enumerates four (TagResource, PutHypervisorPropertyMappings, PutBandwidthRateLimitSchedule, PutMaintenanceStartTime). `UntagResource` has both a body rule of its own and an ARN member (`ResourceARN`), so the claim is false as written.

2. `src/state.rs`'s module doc enumerates the body rules that are answered ahead of the identifier gate as four — a tag pair (`validate_tags`), the AWS half of a property mapping (`validate_tag_mappings`), a bandwidth schedule's intervals, and the two day members of a maintenance window — and omits `validate_tag_keys`, which `untag_resource.rs` answers in exactly the same position.

3. `tests/all/validation_census_names_every_cause.rs` claims its table spans "every condition this service answers the shape with, across every operation that answers more than the shared resource-identifier gate"; its only `UntagResource` row drives the identifier gate, so the uncoded reserved-key refusal that `untag_resource.rs`'s census promises is never held against the wire by that suite. Its derived guard cannot catch the omission either: `constructions_in` counts the literal text `"ValidationException {"` per source file, and `src/ops/untag_resource.rs` contains no such literal (it routes through `crate::state::uncoded_validation_refusal`), so the file's required construction count is 0 and the check passes vacuously.

The behaviour itself is correct and is pinned elsewhere (`tests/all/reserved_tag_keys_are_not_removable.rs`); what is wrong is that two censuses state a span they do not have, so a fifth body rule / a second UntagResource condition is invisible to the guards that exist to keep those statements true.

## Evidence

Claim 1 — `tests/all/request_body_rules_precede_the_arn_gate.rs:27-32`:
```
//! pins step 3 for the operations whose precondition the store decides. This suite spans the
//! OPERATIONS: every one of this service's operations that has both a body rule of its own
//! and an ARN member — the tag pairs of `TagResource`, the AWS half of a
//! `PutHypervisorPropertyMappings` mapping, the intervals of a
//! `PutBandwidthRateLimitSchedule` schedule against one another, and the two alternative day
//! members of a `PutMaintenanceStartTime` window — crossed with the four ways an ARN beside
```
Its table rows are only `TagResource` (:211), `PutHypervisorPropertyMappings` (:227), `PutBandwidthRateLimitSchedule` (:247), `PutMaintenanceStartTime` (:268).

Other side — `src/ops/untag_resource.rs:205-210` (body rule) then `:220-225` (the ARN gate), i.e. UntagResource qualifies:
```
        crate::state::validate_tag_keys(&input.tag_keys).map_err(|message| {
            crate::state::uncoded_validation_refusal(
                message,
                UntagResourceErrorModeled::ValidationException,
            )
        })?;
...
        let kind = crate::state::resolve_resource_arn(
            &input.resource_arn,
            crate::state::MintedResource::EVERY_KIND,
            ctx.parts(),
            UntagResourceErrorModeled::ValidationException,
        )?;
```
and `src/ops/untag_resource.rs:97-100` promises the condition in its own census:
```
//!   service names. `ErrorCode` [`crate::state::INVALID_RESOURCE_ARN`]. Answered as well,
//!   with no `ErrorCode` member at all and the constraint sentence the sibling write door
//!   states ([`crate::state::uncoded_validation_refusal`]), for a `TagKeys` element in the
//!   reserved key namespace ([`crate::state::validate_tag_keys`]).
```

Claim 2 — `src/state.rs:137-141`:
```
//! What that gate does NOT come before are the rules a request breaks on its own BODY: a
//! tag pair ([`validate_tags`]), the AWS half of a property mapping
//! ([`validate_tag_mappings`]), a bandwidth schedule's intervals against one another
//! ([`bandwidth_rate_limit_schedule_violation`]) and the two alternative day members of a
//! maintenance window ([`MAINTENANCE_START_TIME_INVALID`]).
```
(`validate_tag_keys` is absent, though `state.rs:3574` defines it precisely as the removal half of that same prose-only rule.)

Claim 3 — `tests/all/validation_census_names_every_cause.rs:20-29` claims the table spans "every condition this service answers the shape with, across every operation that answers more than the shared resource-identifier gate", enumerating the `Tags` pair rules, the mapping rule, the tag ceiling, the activation key, the page token, the schedule, the window, the configuration, the unserved hypervisor and the store ceilings — with no reserved-key-removal entry. Its only UntagResource row (:476-487) is `case: "a ResourceARN of a kind this service does not hold"` with `error_code: Some(INVALID_RESOURCE_ARN)`. The derived guard at `:702` / `:709-718`:
```
const CONSTRUCTS_THE_SHAPE: &str = "ValidationException {";
...
    code.matches(CONSTRUCTS_THE_SHAPE).count()
```
and `grep "ValidationException \{" src/ops/untag_resource.rs` → "No matches.", so `refusal_sites()` records 0 constructions for that file and `the_table_spans_every_condition_the_source_constructs_the_shape_for` (:789) can never flag the missing condition.

Test coverage: the behaviour is covered by `tests/all/reserved_tag_keys_are_not_removable.rs` (`the_reserved_key_rule_is_answered_the_same_way_whatever_the_arn_names`, :292); neither of the two censused suites covers it.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/tests/all/request_body_rules_precede_the_arn_gate.rs:27-34` and note the claim to span every operation with a body rule of its own and an ARN member, plus its four table rows at :211, :227, :247, :268.
2. Read `services/service-com-amazonaws-backupgateway-backuponpremises-v20210101/src/ops/untag_resource.rs:205-225`: `validate_tag_keys` (a rule on the request body alone) runs before `resolve_resource_arn`, on an operation whose `ResourceARN` is an ARN member — so UntagResource belongs to that class and is not in the table.
3. Read `src/state.rs:137-141` and note the four body rules enumerated; compare with `src/state.rs:3574` (`validate_tag_keys`), the fifth such rule, which is absent from the enumeration.
4. Read `tests/all/validation_census_names_every_cause.rs:20-29` and the single UntagResource row at :476-487: only the identifier-gate condition is driven, not the uncoded reserved-key refusal that `src/ops/untag_resource.rs:97-100` promises.
5. Run `grep -n 'ValidationException {' src/ops/untag_resource.rs` → no matches, so the derived completeness guard (`CONSTRUCTS_THE_SHAPE` at :702, `refusal_sites` at :726, assertion at :789) requires 0 driven refusals for that file and cannot detect the gap.
