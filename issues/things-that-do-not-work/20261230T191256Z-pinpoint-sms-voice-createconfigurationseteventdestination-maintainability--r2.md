Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 74a3906367ff4d74ee9b18dc60502d872791b091

# The ARN-bearing members of the three nested destination shapes are enumerated twice (authorization scan and publication target reading), against the crate's own "written ONCE" rule

_Filed: 2026-12-30T19:12:56Z_
_Operation: CreateConfigurationSetEventDestination | Class: maintainability_

> _Note: this issue was identified against the code base at commit `74a3906367ff4d74ee9b18dc60502d872791b091`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states, for the nested destination shapes of an event destination, that the per-member projection of each shape is written exactly ONCE so that "a member added to one of those shapes ... is carried by every handler that converts it or by none" (`event_destination_records.rs`). The ARN-bearing members of those same three shapes, however, are enumerated in TWO independent places:

1. `ops::types::authorization::passed_arns` lists all five ARN-bearing members (both CloudWatch Logs members, both Firehose members, the SNS topic) to decide whether the request hands this service a role of another account. This runs for `CreateConfigurationSetEventDestination` (the handler cited) and for `UpdateConfigurationSetEventDestination`.
2. `state::voice_events::topic_named` / `delivery_stream_named` / `log_group_named` each re-list the members of their own shape to decide WHICH value is the publication target.

Both sites document themselves as the same value-first rule and cross-reference each other, so they are two copies of one projection: "which values does this destination carry?". Nothing ties them together, so a member added to `CloudWatchLogsDestination`, `KinesisFirehoseDestination` or `SnsDestination` (or a member list corrected in one place) is picked up by one copy and silently missed by the other — which is precisely the outcome the crate says must not be possible: "So the same value cannot be a stored destination under one member and nothing at all under the other" (`voice_events.rs:54-55`).

The fix is a single per-shape accessor for "the ARNs this destination carries, in model declaration order", used by both the pass-role scan and the three target readers. Every response and every existing test stays byte-for-byte identical: the order the pass-role scan reads (CloudWatch IamRoleArn, LogGroupArn; Firehose DeliveryStreamArn, IamRoleArn; SNS TopicArn) is already the order the target readers use, so a shared accessor changes no decision.

## Evidence

The stated rule, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/event_destination_records.rs:6-15:
```
//! RULE: a stored destination record is the member-for-member image of the wire shape it
//! was built from ... The mapping of each shape
//! (`CloudWatchLogsDestination`, `KinesisFirehoseDestination`, `SnsDestination` ...)
//! is therefore written ONCE, here, in each direction: a member added to one of those
//! shapes, or a renamed state field, is carried by every handler that converts it or by
//! none — it cannot be carried by one and dropped by another.
```

Copy 1 — src/ops/types/authorization.rs:109-124 (called from src/ops/create_configuration_set_event_destination.rs:218 and src/ops/update_configuration_set_event_destination.rs:179):
```
fn passed_arns(
    definition: &super::EventDestinationDefinition,
) -> impl Iterator<Item = &str> {
    ...
    [
        cloud_watch_logs.and_then(|destination| destination.iam_role_arn.as_deref()),
        cloud_watch_logs.and_then(|destination| destination.log_group_arn.as_deref()),
        kinesis_firehose.and_then(|destination| destination.delivery_stream_arn.as_deref()),
        kinesis_firehose.and_then(|destination| destination.iam_role_arn.as_deref()),
        sns.and_then(|destination| destination.topic_arn.as_deref()),
    ]
```
with its own doc at authorization.rs:101-105: "Every ARN the event destination definition hands this service: both members of a CloudWatch Logs destination, both of a Kinesis Data Firehose one and the SNS topic — the complete set of string members the three destination shapes declare ... so a member added to one of them is the only thing that can change this list."

Copy 2 — src/state/voice_events.rs:409-411, 433-437, 455-457:
```
pub fn topic_named(sns: &SnsDest) -> Option<&str> {
    [sns.topic_arn.as_deref()].into_iter().find_map(named)
}
...
pub fn delivery_stream_named(firehose: &KinesisFirehoseDest) -> Option<(&str, &str)> {
    [
        firehose.delivery_stream_arn.as_deref(),
        firehose.iam_role_arn.as_deref(),
    ]
...
pub fn log_group_named(logs: &CloudWatchLogsDest) -> Option<(&str, &str)> {
    [logs.iam_role_arn.as_deref(), logs.log_group_arn.as_deref()]
```
and voice_events.rs:417-419 names the duplication explicitly: "WHICH VALUE decides, not which member carries it, exactly as this crate reads the same pair of members when it decides a passed role (`ops::types::authorization::pass_role_denial`)".

Test coverage that must stay unchanged by the fix: tests/all/passed_role_arn_scan.rs (its own third enumeration, `ARN_MEMBERS`, at lines 56-61, asserting the refusal in EVERY ARN-bearing member), tests/all/event_destination_target_resolution.rs and tests/all/destination_arn_members_take_any_string.rs (the value-first target reading per kind).

## Steps to Reproduce

1. Open services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/authorization.rs and read `passed_arns` (lines 109-124): all five ARN-bearing members of the three nested destination shapes are listed there.
2. Open services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs and read `topic_named` (409-411), `delivery_stream_named` (433-437) and `log_group_named` (455-457): the same five members are listed again, per shape.
3. Read the rule the crate states for exactly this kind of per-shape member projection in src/ops/types/event_destination_records.rs:6-15 ("written ONCE ... it cannot be carried by one and dropped by another").
4. Simulate the drift: add a member to `CloudWatchLogsDest`/`CloudWatchLogsDestination` and update only `passed_arns` — the publication reader never sees it (and vice versa), so one copy treats the value as handed to the service and the other does not, the outcome voice_events.rs:54-55 says must not happen.
5. Confirm the fix is behaviour-preserving: both copies already read the members in model declaration order, so one shared per-shape accessor leaves every response and tests/all/passed_role_arn_scan.rs, tests/all/event_destination_target_resolution.rs and tests/all/destination_arn_members_take_any_string.rs unchanged.
