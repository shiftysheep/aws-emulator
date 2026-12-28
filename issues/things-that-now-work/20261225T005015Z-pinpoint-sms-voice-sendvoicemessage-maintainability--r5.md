Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 244fdb08f9ebc7931bb1ae10b9308c2e2b180c07

# voice_events hand-rolls the epoch-millisecond conversion that service_common::cloudwatch_logs (already used by this very file) states once

_Filed: 2026-12-25T00:50:15Z_
_Operation: SendVoiceMessage | Class: maintainability_

> _Note: this issue was identified against the code base at commit `244fdb08f9ebc7931bb1ae10b9308c2e2b180c07`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::voice_events` computes the `eventTimestamp` every published voice-event record carries with its own private `epoch_millis`, which re-implements, line for line and edge case for edge case, the PUBLIC `service_common::cloudwatch_logs::epoch_millis` — the same module this file already reaches into twice (for `MAX_LOG_GROUP_NAME_CHARS` and for `delivered_into_held_group`, the ingest path the records travel). Both copies make the same two decisions: an instant before the Unix epoch clamps to 0 rather than wrapping, and a duration too wide for `i64` saturates at `i64::MAX`. Because the rule lives in two places, the copies can drift: a change to how this workspace stamps an instant (the clamp, the saturation, the unit) would be made in the shared one and silently not in this crate's, and the record this service publishes would then stamp its events differently from the log event CloudWatch Logs ingests them as — the two halves of ONE publication. The crate states every other shared reading exactly once and says so (e.g. `voice_events.rs:668-672`: "this crate states that form once ... Asking it here is what keeps the two sides from disagreeing"), so this is the one computation left in two copies. Replacing the local function with the shared one changes no byte of any response: the two are behaviourally identical.

## Evidence

Copy 1 — this crate's own, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:182-188:
```
/// An instant in epoch MILLISECONDS, which is the unit an event record stamps its instants in.
fn epoch_millis(at: SystemTime) -> i64 {
    let since_epoch = at
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    i64::try_from(since_epoch.as_millis()).unwrap_or(i64::MAX)
}
```
used at voice_events.rs:152: `document.insert("eventTimestamp".to_string(), epoch_millis(self.at).into());`

Copy 2 — the crate API that already ships it, services/common/src/cloudwatch_logs.rs:1093-1102:
```
/// `at` in milliseconds since the Unix epoch, which is the stamp a log event carries.
///
/// An instant before the epoch, which no log event can carry, clamps to the epoch rather
/// than wrapping.
#[must_use]
pub fn epoch_millis(at: ::std::time::SystemTime) -> i64 {
    at.duration_since(::std::time::SystemTime::UNIX_EPOCH)
        .map(|since| i64::try_from(since.as_millis()).unwrap_or(i64::MAX))
        .unwrap_or_default()
}
```

Proof this file already depends on that exact module (so nothing new is added to Cargo.toml):
- voice_events.rs:324: `const MAX_STREAM_NAME_CHARS: usize = ::service_common::cloudwatch_logs::MAX_LOG_GROUP_NAME_CHARS;`
- voice_events.rs:647: `let written = ::service_common::cloudwatch_logs::delivered_into_held_group(`

Test coverage that must stay unchanged (and does — the two functions compute the same value for every input): tests/all/voice_event_publication.rs (RULE at :351 "every record is the send's own values — the `MessageId`, EVERY number it named and ...", which asserts the published record document) and tests/all/voice_event_country_reading.rs, both of which drive a real `SendVoiceMessage` through the router and read the records back.

## Steps to Reproduce

1. Open services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs and read the private `fn epoch_millis` at lines 182-188.
2. Open services/common/src/cloudwatch_logs.rs and read the public `fn epoch_millis` at lines 1093-1102: same clamp for a pre-epoch instant, same `i64::MAX` saturation, same unit.
3. Confirm the crate already imports from that module: voice_events.rs:324 and voice_events.rs:647 both name `::service_common::cloudwatch_logs`.
4. Delete the local copy, call `::service_common::cloudwatch_logs::epoch_millis` at voice_events.rs:152, and run `cargo test -p service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice`: every suite still passes and every response byte is unchanged.
