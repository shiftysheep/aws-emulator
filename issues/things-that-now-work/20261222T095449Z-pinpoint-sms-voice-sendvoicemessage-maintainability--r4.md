Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 4ec7036e2b24404787b31ad9504e91ad6335fd2d

# endpoint_region re-implements stream_region's signing-Region reading, so one rule lives in two copies that can drift

_Filed: 2026-12-22T09:54:49Z_
_Operation: SendVoiceMessage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `4ec7036e2b24404787b31ad9504e91ad6335fd2d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::voice_events` states ONE rule for how the Region a request was SIGNED FOR is read before it is used: hold it to the `[a-z0-9-]` label grammar (`service_common::arn::region_label`) and fall back to this service's own `DEFAULT_REGION` when the value is no label at all. That rule is written out twice in the same file.

`stream_region` (voice_events.rs:378-380) is the rule itself. `endpoint_region` (voice_events.rs:476-484) does not call it: it spells the same two steps out again as the tail of its own fallback chain (`.or_else(|| region_label(signed_for)).unwrap_or(DEFAULT_REGION)`). Both functions' docs assert the two readings are the SAME reading, which is exactly the invariant two independent copies can break: a change to the fallback (another default, a different label grammar call) applied to one copy leaves the other reading the signing Region differently, so the Region a publication is ADDRESSED in and the Region a record's stream name REPORTS it was made in would disagree — the very thing `stream_region`'s doc says it exists to prevent.

The fix is a pure delegation with no observable change: `endpoint_region` becomes `region_of(arn, vendor).unwrap_or_else(|| stream_region(signed_for))`, which is value-for-value identical for every input (the ARN's own Region still wins; the signing Region is still read as a label; `DEFAULT_REGION` is still the last resort). Every response and every existing test stays unchanged.

The operation named is `SendVoiceMessage` because its handler is the only caller that reaches this module (`src/ops/send_voice_message.rs:363-370` calls `crate::state::voice_events::publish`, which reaches both functions).

## Evidence

Copy 1 — the rule, and its own claim that `endpoint_region` holds the signing Region to the SAME reading, `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:366-380`:
```
/// The Region a stream name reports a publication was made in: the Region the send was signed
/// for read as a `[a-z0-9-]` LABEL, and [`DEFAULT_REGION`] where that value is no label at all.
///
/// The same reading [`endpoint_region`] holds the signing Region to, so a stream names the
/// Region its publication was actually addressed in rather than a second, differently written
/// value: a region the label grammar does not admit names no Region any endpoint has, so the
/// publication is made in this service's own [`DEFAULT_REGION`] and the stream says so.
...
fn stream_region(signed_for: &str) -> &str {
    ::service_common::arn::region_label(signed_for).unwrap_or(super::DEFAULT_REGION)
}
```

Copy 2 — the same two steps written out again, `src/state/voice_events.rs:465-484`:
```
/// this workspace states once in [`::service_common::arn::region_label`]: the ARN's own field
/// through [`::service_common::arn::region_of`], and the signing Region through `region_label`
/// itself
...
pub fn endpoint_region<'value>(
    arn: &'value str,
    vendor: &str,
    signed_for: &'value str,
) -> &'value str {
    ::service_common::arn::region_of(arn, vendor)
        .or_else(|| ::service_common::arn::region_label(signed_for))
        .unwrap_or(super::DEFAULT_REGION)
}
```
Note the second doc's own words — "BOTH candidates are therefore held to the same `[a-z0-9-]` label grammar, the one this workspace states once" (voice_events.rs:464-466) — while the file holds that composition twice.

The single caller that reaches both, `src/ops/send_voice_message.rs:363-370`:
```
        crate::state::voice_events::publish(
            ctx,
            &region,
            &configuration_set_name,
            &destinations,
            &events,
        )
        .await;
```
(`publish` -> `published_to_topic`/`published_to_stream`/`published_to_log_group` call `endpoint_region` at voice_events.rs:547, 599, 641, and `log_stream` -> `stream_region` at voice_events.rs:307.)

Test coverage that must stay green and byte-for-byte unchanged: `tests/all/event_destination_endpoint_region.rs` exercises `endpoint_region` for all three destination kinds including an ARN naming no Region, a signing Region outside the label grammar and one past its length bound (lines 107, 138, 162, 199, 220, 229, 238, 246); `tests/all/voice_event_publication.rs:482` exercises `log_stream` (and so `stream_region`) over the region rows its module doc lists — "written as a label, as the service's own default, outside the Region grammar and past its length bound" (voice_event_publication.rs:21-23); `tests/all/event_destination_target_resolution.rs:329,347` pins `endpoint_region` per target kind; the cross-service fallback is pinned in `core/router/tests/all/pinpoint_sms_voice_event_destination_region_fallback.rs`.

## Steps to Reproduce

1. Open services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:378-380 and read `stream_region`: `region_label(signed_for).unwrap_or(super::DEFAULT_REGION)`.
2. Open the same file at lines 476-484 and read `endpoint_region`: its tail is `.or_else(|| region_label(signed_for)).unwrap_or(super::DEFAULT_REGION)` — the identical composition, written a second time instead of calling `stream_region`.
3. Read voice_events.rs:369 ("The same reading [`endpoint_region`] holds the signing Region to") and voice_events.rs:464-466 ("BOTH candidates are therefore held to the same `[a-z0-9-]` label grammar, the one this workspace states once"): the file asserts the two readings are one rule while holding two copies of it.
4. Change the fallback in one copy only (e.g. a different default) and observe that nothing in the crate fails to compile and no test names the disagreement: a publication would then be addressed in one Region while its stream name reports another — the outcome `stream_region`'s doc says it exists to prevent.
