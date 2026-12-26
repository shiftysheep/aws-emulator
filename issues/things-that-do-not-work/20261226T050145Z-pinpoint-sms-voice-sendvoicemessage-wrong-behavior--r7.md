Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.pinpointsmsvoice#PinpointSMSVoice
Issue-Commit: 05e0291c5db4f3f23c32e71c0afe5829b974bf3f

# voice_events::named's doc justifies its blank filter with a NonEmptyString target the five destination ARN members do not have, and with an inbound check no handler performs

_Filed: 2026-12-26T05:01:45Z_
_Operation: SendVoiceMessage | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `05e0291c5db4f3f23c32e71c0afe5829b974bf3f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::voice_events::named` is the one predicate the publication path applies to every ARN-bearing member of a stored event destination (reached from `SendVoiceMessage` through `publish` -> `topic_named` / `delivery_stream_named` / `log_group_named`). Its doc states two things as the reason it filters blank values, and both are false in this crate:

1. "a destination member targets `NonEmptyString`" — in the model every one of the five ARN-bearing members of `CloudWatchLogsDestination`, `KinesisFirehoseDestination` and `SnsDestination` targets `com.amazonaws.pinpointsmsvoice#String`, a different shape from `NonEmptyString`. `member_form`'s own module doc is explicit that a form "belongs to THE SHAPE, so it is the same for every member targeting it" — so `is_non_empty_string` is being applied to members of a shape that does not declare that form, on the strength of a mis-citation of the model.

2. "the same predicate a request bound to such a member is held to on the way IN. Asking it here is what keeps the two sides from disagreeing, so a value this service refuses as carrying no content can never be read as naming a topic, stream or log group on the way OUT." — nothing holds these members to any predicate on the way in. `CreateConfigurationSetEventDestination` stores the three nested destinations with a bare `.map(Into::into)` and `UpdateConfigurationSetEventDestination` merges them the same way; neither reads a member value at all. A `SnsDestination{TopicArn: "   "}` is therefore accepted (200), stored, and reported back verbatim by `GetConfigurationSetEventDestinations` — the "way IN" the doc says refuses it does not exist, so there are not two agreeing sides, there is one.

No response changes and no test changes: the filter itself is harmless (a blank ARN names no resource either way). The defect is that the sentence a maintainer reads when touching the publication's target resolution tells them the inbound path already rejects these values as redundant with this check — which invites deleting the filter, after which `topic_named`/`log_group_named`/`delivery_stream_named` would hand a blank value on as a named target. The crate's own suite is careful not to make this claim: `blank_value_is_decided_once.rs` names only `SendVoiceMessage$DestinationPhoneNumber` and `CreateConfigurationSetEventDestination$EventDestinationName` as the members refused on the way in, and describes the reading side merely as "a stored event destination whose ARN-bearing member carries one names no resource" — never as a second application of an inbound rule.

## Evidence

Model (smithy_query query="shape", shape="SnsDestination,CloudWatchLogsDestination,KinesisFirehoseDestination"): `SnsDestination` -> `"TopicArn": {"target": "String"}`; `CloudWatchLogsDestination` -> `"IamRoleArn": {"target": "String"}`, `"LogGroupArn": {"target": "String"}`; `KinesisFirehoseDestination` -> `"DeliveryStreamArn": {"target": "String"}`, `"IamRoleArn": {"target": "String"}`. And smithy_query query="shape", shape="String" -> `{"shape_id": "com.amazonaws.pinpointsmsvoice#String", "type": "string"}`, i.e. a shape distinct from `com.amazonaws.pinpointsmsvoice#NonEmptyString`.

The contradicting doc, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:664-675:
```
/// The value a destination member names, or `None` when it names nothing: every member of the
/// three destination shapes is optional, and a blank value names no resource either.
///
/// WHAT COUNTS AS BLANK is not decided here: a destination member targets `NonEmptyString`, so
/// the question is the form that shape admits, and this crate states that form once
/// ([`crate::ops::types::member_form::is_non_empty_string`]) — the same predicate a request
/// bound to such a member is held to on the way IN. Asking it here is what keeps the two sides
/// from disagreeing, so a value this service refuses as carrying no content can never be read
/// as naming a topic, stream or log group on the way OUT.
fn named(value: Option<&str>) -> Option<&str> {
    value.filter(|candidate| crate::ops::types::member_form::is_non_empty_string(candidate))
}
```

The rule that sentence breaks, services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/ops/types/member_form.rs:3-12:
```
//! Two of this model's string shapes are named for the FORM their value takes rather than
//! for the thing it names — `WordCharactersWithDelimiters` and `NonEmptyString` ...
//! The form a shape admits belongs to THE SHAPE, so it is the same for every member targeting
//! it, whichever operation that member belongs to
```

The "way IN" that does not check these members, src/ops/create_configuration_set_event_destination.rs:289-299:
```
        set.event_destinations.insert(
            destination_name.clone(),
            crate::state::EventDestinationRecord {
                name: destination_name,
                enabled: definition.enabled,
                matching_event_types,
                cloud_watch_logs: definition.cloud_watch_logs_destination.map(Into::into),
                kinesis_firehose: definition.kinesis_firehose_destination.map(Into::into),
                sns: definition.sns_destination.map(Into::into),
            },
        );
```
and src/ops/update_configuration_set_event_destination.rs:227-235, which merges the same three members with `.into()` and no value predicate. The only members that handler's validation reads are the two path labels (update_configuration_set_event_destination.rs:149-158).

The suite's own, accurate statement of the same split, tests/all/blank_value_is_decided_once.rs:7-13:
```
//! one predicate decides it on both sides of the store: a request binding such a value is refused
//! as a parameter this service's validation cannot use (`SendVoiceMessage$DestinationPhoneNumber`,
//! `CreateConfigurationSetEventDestination$EventDestinationName` — both target `NonEmptyString`...),
//! and a stored event destination whose ARN-bearing member carries one names no resource for the
//! publication to hand its records to.
```
Test coverage of the behaviour that stays unchanged: tests/all/blank_value_is_decided_once.rs (the reading side for all three destination kinds), tests/all/event_destination_target_resolution.rs:252-268, tests/all/voice_event_publication.rs:805 (best-effort publication).

## Steps to Reproduce

1. Read services/service-com-amazonaws-pinpointsmsvoice-pinpointsmsvoice/src/state/voice_events.rs:664-675 and note the two claims: the member "targets `NonEmptyString`", and "the same predicate a request bound to such a member is held to on the way IN".
2. Ask the model for the five ARN-bearing members: smithy_query(query="shape", shape="SnsDestination,CloudWatchLogsDestination,KinesisFirehoseDestination") — every one targets `String`; smithy_query(query="shape", shape="String") confirms `com.amazonaws.pinpointsmsvoice#String` is a shape of its own, not `NonEmptyString`.
3. Read src/ops/types/member_form.rs:3-12, which states the form belongs to the shape and holds "for every member targeting it" — so the predicate is being applied to members of a shape that does not declare it.
4. Read src/ops/create_configuration_set_event_destination.rs:289-299 and src/ops/update_configuration_set_event_destination.rs:227-235: both store/merge the nested destinations with a bare `.map(Into::into)`, so no request value bound to those members is held to any predicate on the way in.
5. Confirm on the wire: CreateConfigurationSetEventDestination with EventDestination={Enabled:true, MatchingEventTypes:["COMPLETED_CALL"], SnsDestination:{TopicArn:"   "}} answers 200, and GetConfigurationSetEventDestinations reports that destination back with TopicArn="   " — the inbound refusal the doc cites never happens; only the outbound `named()` filter drops it (traced as "no member of the Amazon SNS destination of an event destination names a topic").
