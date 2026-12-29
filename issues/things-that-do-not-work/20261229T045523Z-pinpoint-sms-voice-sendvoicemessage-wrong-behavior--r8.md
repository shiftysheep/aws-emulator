Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 0dca765c2ee597391cb350b411d14a9b19c6d27b

# Voice-event log events are stamped at delivery, not at the instant the record says the event happened

_Filed: 2026-12-29T04:55:23Z_
_Operation: SendVoiceMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `0dca765c2ee597391cb350b411d14a9b19c6d27b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`SendVoiceMessage`'s publication writes each voice-call event into the configuration set's CloudWatch Logs destination through `service_common::cloudwatch_logs::delivered_into_held_group`, which is documented and implemented as stamping every log event with the instant it is DELIVERED (`SystemTime::now()` inside the write), while the JSON record inside that log event carries `eventTimestamp` = the event's own instant (`VoiceEvent::at`, which `call_events` sets to the send's `sent_at`).

So the two halves of one publication do stamp two different instants: the log event CloudWatch Logs holds is stamped at hand-over, the record inside it at the send. `VoiceEvent::record`'s own doc states the opposite rule — that the log event the very same record is ingested as carries the same stamp, "so the two halves of one publication cannot stamp it differently". The shared conversion (`epoch_millis`) is indeed used on both sides; the INSTANT is not, so the rule the comment states for the stamp does not hold.

`service_common::cloudwatch_logs` already exposes the variant for exactly this case — `delivered_stamped_into_held_group_over`, "for records that each carry the instant it OBSERVED … each record is ingested at the instant it reports rather than at the instant it is handed over" — and the voice-event records are precisely such records (every one carries its own `eventTimestamp`). The consequence is observable: a consumer that filters the group on log-event timestamps (CloudWatch Logs selects on the event timestamp, not on the document) sees the publication's hand-over time rather than the time the records themselves claim.

## Evidence

Rule stated in this crate — `services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:148-153`:
```
/// WHEN the event happened is written in epoch MILLISECONDS, and that reading of an instant
/// is the one this workspace states once
/// ([`::service_common::cloudwatch_logs::epoch_millis`]) rather than a second one here — the
/// same reading the log event this very record is ingested as carries
/// ([`::service_common::cloudwatch_logs::delivered_into_held_group`]), so the two halves of
/// one publication cannot stamp it differently.
```
and the record's own stamp, `voice_events.rs:159-162`:
```
document.insert(
    "eventTimestamp".to_string(),
    ::service_common::cloudwatch_logs::epoch_millis(self.at).into(),
);
```
with `self.at` = `message.sent_at` (`voice_events.rs:238`: `at: message.sent_at,`).

The call site, `voice_events.rs:649-656`:
```
let written = ::service_common::cloudwatch_logs::delivered_into_held_group(
    ctx, log_region, log_group, &stream, records,
)
```

The other side — `services/common/src/cloudwatch_logs.rs:386-406`:
```
/// The one vended-logs write both forms above are: the records as log events in
/// `log_stream` of `log_group`, each stamped with the instant it is delivered.
...
async fn write(... ) -> bool {
    let at = epoch_millis(::std::time::SystemTime::now());
    let events: Vec<(i64, &str)> = records.iter().map(|record| (at, record.as_str())).collect();
```
(`delivered_into_held_group` -> `delivered_into_held_group_over` -> `write(..., false)`, `cloudwatch_logs.rs:364-384`.)

The variant for records that carry their own instant exists in the same module the file already uses — `services/common/src/cloudwatch_logs.rs:328-347`:
```
/// [`delivered_into_held_group_over`] for records that each carry the instant it OBSERVED,
/// ... each record is ingested at the instant it reports rather than at the instant it is
/// handed over.
pub async fn delivered_stamped_into_held_group_over(
```

Test coverage: `tests/all/voice_event_timestamp_reading.rs:6-12` repeats the same claim ("the same reading the log event the very same record is ingested as carries, so the two halves of ONE publication can never stamp it differently") but only asserts the JSON `eventTimestamp` (`eventTimestamp` read at line 124); it defers the group half to `core/router/tests/all/pinpoint_sms_voice_event_destination_delivery.rs`, which asserts only `record["eventTimestamp"].as_i64().is_some_and(|at| at > 0)` (line 341). Neither suite compares the log event's own timestamp with the record's, so nothing pins the rule the comment states.

## Steps to Reproduce

1. Entitle the account (`legacy_surface_entitled = true`) and create a configuration set with an event destination whose `CloudWatchLogsDestination.LogGroupArn` names a log group CloudWatch Logs holds, `Enabled: true` and `MatchingEventTypes` covering the four completed-call types.
2. Call `SendVoiceMessage` naming that configuration set with a valid `DestinationPhoneNumber` and one message body.
3. Read the destination log group back (e.g. `FilterLogEvents`/`GetLogEvents` on the stream `<region>/<set>/<destination>`).
4. Compare each log event's own `timestamp` with the `eventTimestamp` inside its message document: the log event carries the instant the publication was handed over (`SystemTime::now()` in `cloudwatch_logs::write`), while the document carries the send's `sent_at` — two different instants, where `VoiceEvent::record`'s doc says the two halves of one publication cannot stamp it differently.
