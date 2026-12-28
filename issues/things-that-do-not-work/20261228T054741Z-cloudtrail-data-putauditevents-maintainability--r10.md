Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.cloudtraildata#CloudTrailDataService
Issue-Commit: 47c4af75c10b9cd3030c0f58eb4867dcd36d630f

# parse_channel_arn runs the shared ARN parse twice (and mints+parses a third ARN) for every channel reference

_Filed: 2026-12-28T05:47:41Z_
_Operation: PutAuditEvents | Class: maintainability_

> _Note: this issue was identified against the code base at commit `47c4af75c10b9cd3030c0f58eb4867dcd36d630f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::parse_channel_arn` is the ONE place this crate decides whether a value names a channel — the authorization gate (`attached_policy_refusal`), the pre-handler wrapper (`unresolved_channel_reference`) and the `PutAuditEvents` handler itself all resolve a reference through it, so it runs on every request of this service.

Its own doc states that the six fields, the vendor, the Region label and the account are "all read through `::service_common::arn`, the ONE ARN parse the services share". The body, however, performs that parse of the SAME `value` twice: once directly at state.rs:151, and a second time inside `::service_common::arn::region_of(value, CHANNEL_ARN_VENDOR)` at state.rs:155, whose whole body is `region_label(parse_of(value, expected_vendor)?.region)`. The vendor-match-and-split computation is therefore written out twice for one value, even though the parsed `arn` is already in hand on line 151 and `::service_common::arn::region_label` is public for exactly the part `region_of` adds.

A third copy of the same work sits one line above: `emulator_partition()` (state.rs:117-122) is called from inside the per-request parse at state.rs:152, and it mints a fresh ARN with `::engine::emulator_arn` and parses it again on every single call, rather than reading the partition once.

Fix: read the Region label off the parse already taken — `::service_common::arn::region_label(arn.region)` — instead of re-parsing `value` through `region_of`, and read the emulator partition once instead of minting and parsing an ARN per call. The verdict `region_of` gives and the verdict `region_label(arn.region)` gives are identical by construction (`region_of` IS that composition), so every response and every existing test stays exactly as it is.

## Evidence

The rule the crate states for this function, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs:139-144:
```
/// A channel ARN is `arn:aws:cloudtrail:<region>:<account-id>:channel/<channel-id>`. The
/// six fields, the vendor, the Region label and the 12-digit account a regional
/// account-owned resource is addressed by are all read through `::service_common::arn`,
/// the ONE ARN parse the services share — the account field through the predicate that
/// module publishes for exactly that form (`::service_common::arn::is_account_id`), so no
/// two readers of an account field disagree about what an account id is.
```

The body that takes that parse twice, src/state.rs:150-155:
```
pub fn parse_channel_arn(value: &str) -> Option<ChannelArn> {
    let arn = ::service_common::arn::parse_of(value, CHANNEL_ARN_VENDOR)?;
    if arn.partition != emulator_partition() {
        return None;
    }
    let region = ::service_common::arn::region_of(value, CHANNEL_ARN_VENDOR)?;
```

The second parse, services/common/src/arn.rs:401-403:
```
pub fn region_of<'value>(value: &'value str, expected_vendor: &str) -> Option<&'value str> {
    region_label(parse_of(value, expected_vendor)?.region)
}
```
and the piece it adds is already public on its own, services/common/src/arn.rs:376:
```
pub fn region_label(value: &str) -> Option<&str> {
```

The third parse, taken on every call from line 152, src/state.rs:117-122:
```
pub fn emulator_partition() -> String {
    let minted = ::engine::emulator_arn(CHANNEL_ARN_VENDOR, "", CHANNEL_RESOURCE_PREFIX);
    ::service_common::arn::parse(&minted)
        .map(|arn| arn.partition.to_string())
        .unwrap_or_default()
}
```

Test coverage that pins the verdicts this function gives, and that must stay green unchanged:
- services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/tests/all/channel_arn_syntax.rs:89 `the_channel_arn_grammar_decides_which_refusal_a_reference_takes`
- tests/all/channel_arn_syntax.rs:278 `the_resource_id_of_a_channel_arn_must_be_a_channel_id`
- tests/all/channel_arn_syntax.rs:357 `an_ids_encoding_does_not_change_which_refusal_it_takes`
- tests/all/channel_arn_syntax.rs:452 `the_account_field_of_a_channel_arn_is_the_shared_account_id_reading`
- tests/all/put_audit_events.rs:857 `channel_resolution_answers_the_modelled_error_for_each_arn_form`
- tests/all/put_audit_events.rs:1150 `a_channel_resolves_by_its_arn_or_by_its_arn_suffix`
- tests/all/put_audit_events.rs:1988 `a_reference_resolves_to_the_same_channel_on_every_accessor`

## Steps to Reproduce

1. Open services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs and read `parse_channel_arn` at lines 150-170.
2. Note line 151 takes `::service_common::arn::parse_of(value, CHANNEL_ARN_VENDOR)` and binds the result as `arn`.
3. Note line 155 then calls `::service_common::arn::region_of(value, CHANNEL_ARN_VENDOR)` on the same `value`.
4. Open services/common/src/arn.rs:401-403 and observe `region_of` is defined as `region_label(parse_of(value, expected_vendor)?.region)` — i.e. it re-runs the parse of line 151, then applies the public `region_label` (arn.rs:376) to the field `arn.region` that line 151 already produced.
5. Note line 152 calls `emulator_partition()` (state.rs:117-122), which mints an ARN with `::engine::emulator_arn` and parses it again, on every invocation of the per-request parse.
6. Conclude: one channel reference costs three ARN parses, with the Region-label verdict derivable from the parse already in hand, contradicting the function's own doc at lines 141-142 ("the ONE ARN parse the services share").
