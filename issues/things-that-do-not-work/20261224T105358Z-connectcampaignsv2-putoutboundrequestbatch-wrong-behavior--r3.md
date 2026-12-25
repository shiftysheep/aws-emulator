Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: d66c44993686ff00970d7f16e0d6ff7692c4d39e

# attribute_keys_violation's enumeration of "every such map this service accepts" names four of the five Attributes-keyed maps, omitting the task block's own attributes map it is called for 130 lines below

_Filed: 2026-12-24T10:53:58Z_
_Operation: PutOutboundRequestBatch | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `d66c44993686ff00970d7f16e0d6ff7692c4d39e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::attribute_keys_violation` is this crate's single home for the `AttributeName`-keyed map-key rule (a map KEY is the one leaf the boundary walk never reaches, so the handler weighs it). Its doc states the membership of that class as an exhaustive list — "shared by every such map this service accepts" — and then names four maps: a telephony request's `attributes` and the `templateParameters` of its SMS, email and WhatsApp siblings, closing with "all four keyed by `AttributeName`".

The class has FIVE members, not four. `ChannelSubtypeParameters` is a five-member union (`telephony`, `sms`, `email`, `whatsApp`, `task`), and `TaskChannelSubtypeParameters$attributes` targets the very same `Attributes` map — whose key is `AttributeName` with `@length` 0..32767 and `@pattern ^[a-zA-Z0-9\-_]+$`. The same file calls the very same helper for it, 130 lines below the doc that says there are four (`channel_subtype_parameters_violation`'s `Task` arm, src/state.rs:1235-1241), so the enumeration is contradicted by its own call sites inside one module.

The second home of the same rule repeats the miscount: `tests/all/attribute_map_keys.rs` is the suite written to hold the whole class to one rule, and its `CHANNELS` table is a 4-row constant introduced as "Source: the four members of `ChannelSubtypeParameters`" (the union has five), with the model-pinning case iterating the same four structures under the comment "one set of rules judges all four". So the one suite that exists to catch drift in this class cannot notice that a fifth map is in it, and the model-pinning case does not assert that the task block's map targets `Attributes` the way it asserts it for the other four.

There is no wire divergence: the task channel's `attributes` keys ARE weighed by the handler and `tests/all/task_channel_subtype.rs` drives one bad key end to end — which is why this is LOW. The defect is the two false completeness claims around a class whose code is complete: a reader who takes src/state.rs:1097-1100 as the index of the `AttributeName`-keyed maps concludes the task block's map is outside the rule, and the census suite built on that same count leaves it to a per-channel suite rather than to the class's own table.

The distinction the doc does draw is real and must stay: `TaskReferences`' and `SegmentAttributes`' keys declare `@length` ALONE (no `@pattern`), so they are correctly weighed by the separate `reference_keys_violation` / `segment_attribute_keys_violation` helpers and are not in this class. `task.attributes` is not one of those — it is an `Attributes` map like the other four.

Fix is doc/census-only: name the fifth map in the enumeration and add the task row to the suite's `CHANNELS` table and to its model-pinning loop. No handler, response or existing assertion changes.

## Evidence

The enumeration that claims to be exhaustive and names four — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:1094-1107 (doc of `attribute_keys_violation`):

```
/// Why the keys of the attribute MAP at `member` are a bad request, or `None` when
/// every one of them is a key `AttributeName` admits.
///
/// The one place a map key whose shape declares a `@length` and a `@pattern` is
/// enforced, shared by every such map this service accepts — a telephony request's
/// `attributes` and the `templateParameters` of its SMS, email and WhatsApp siblings,
/// all four keyed by `AttributeName`. A map key never reaches the boundary walk, so
/// without this a request could name an attribute the key shape forbids and still be
/// taken; [`map_keys_violation`] turns what this finds into the refusal, ...
pub fn attribute_keys_violation<'k>(
```

The FIFTH call site, in the same file — src/state.rs:1229-1242 (`channel_subtype_parameters_violation`'s `Task` arm):

```
        ChannelSubtypeParameters::Task(task) => structure_refusal(
            &format!("{member}.task"),
            task,
            &TaskChannelSubtypeParameters::SCHEMA,
        )
        .or_else(|| {
            attribute_keys_violation(
                &format!("{member}.task.attributes"),
                task.attributes
                    .iter()
                    .flatten()
                    .map(|(key, _)| key.as_str()),
            )
        })
```

The model, which makes that a fifth map of exactly the same class — `smithy_query(query="shape", shape="ChannelSubtypeParameters,TaskChannelSubtypeParameters,Attributes,AttributeName")`:

```
"ChannelSubtypeParameters": {"type": "union", "members": {"telephony": ..., "sms": ..., "email": ..., "whatsApp": ..., "task": "TaskChannelSubtypeParameters"}}
"TaskChannelSubtypeParameters": {... "attributes": {"target": "Attributes", "sensitive": true, "type": "map"} ...}
"Attributes": {"type": "map", "sensitive": true, "key": {"target": "AttributeName", "length": {"min": 0, "max": 32767}, "pattern": "^[a-zA-Z0-9\\-_]+$"}, ...}
```

The crate's census of the same class, which repeats the miscount — tests/all/attribute_map_keys.rs:24-28 (module header):

```
//! The maps under test are the four the batch accepts, each targeting the model's
//! `Attributes` and so keyed by `AttributeName` (source:
//! `smithy_query(query="shape", shape="Attributes,AttributeName")` — `@length` 0..32767
//! with `@pattern ^[a-zA-Z0-9\-_]+$`): a telephony request's `attributes`, and the
//! `templateParameters` of its SMS, email and WhatsApp siblings.
```

and tests/all/attribute_map_keys.rs:54-65, whose stated source is false for a five-member union:

```
/// One channel of the `channelSubtypeParameters` union: the union member it arrives
/// under and the member its `Attributes` map arrives under inside it.
///
/// Source: the four members of `ChannelSubtypeParameters` and the `Attributes`-targeted
/// member each of their structures carries (`attributes` on telephony,
/// `templateParameters` on the other three).
const CHANNELS: [(&str, &str); 4] = [
    ("telephony", "attributes"),
    ("sms", "templateParameters"),
    ("email", "templateParameters"),
    ("whatsApp", "templateParameters"),
];
```

and the model-pinning case of that suite, which iterates the same four structures — tests/all/attribute_map_keys.rs:819-826:

```
    // Every channel's attribute map is the same shape, so one set of rules judges all
    // four: the rule under test is the key shape's, not one channel's.
    for structure in [
        "TelephonyChannelSubtypeParameters",
        "SmsChannelSubtypeParameters",
        "EmailChannelSubtypeParameters",
        "WhatsAppChannelSubtypeParameters",
    ] {
```

Why the two task-only helpers are correctly NOT in this class (so the fix is an addition, not a merge) — `smithy_query(query="shape", shape="ReferenceName,SegmentAttributeName")` shows `@length` with no `@pattern`:

```
"ReferenceName": {"type": "string", "length": {"min": 1, "max": 4096}}
"SegmentAttributeName": {"type": "string", "length": {"min": 1, "max": 128}}
```

Test coverage surveyed (why this is doc/census-only and LOW): the behaviour is pinned, just not by this class's own suite — tests/all/task_channel_subtype.rs:22-25 declares the rule for the task block and :549-551 drives a bad `attributes` key through `PutOutboundRequestBatch`:

```
            task_parameters(vec![("attributes", json!({"Customer Id": "c-1"}))]),
                &format!("{FIRST_TASK_REQUEST}.attributes"),
```

so correcting the enumeration and adding the fifth row changes no response and no existing assertion.

## Steps to Reproduce

1. Run `smithy_query(query="shape", shape="ChannelSubtypeParameters")` and confirm the union declares FIVE members: `telephony`, `sms`, `email`, `whatsApp`, `task`.
2. Run `smithy_query(query="shape", shape="TaskChannelSubtypeParameters,Attributes,AttributeName")` and confirm `TaskChannelSubtypeParameters$attributes` targets `Attributes`, whose key is `AttributeName` with `@length` 0..32767 and `@pattern ^[a-zA-Z0-9\-_]+$` — the same key shape the other four maps carry.
3. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:1094-1107: `attribute_keys_violation` documents itself as "the one place ... shared by every such map this service accepts" and names four — telephony's `attributes` plus the `templateParameters` of SMS, email and WhatsApp — closing with "all four keyed by `AttributeName`".
4. Read src/state.rs:1229-1242: the `Task` arm of `channel_subtype_parameters_violation`, in the same file, calls that very helper for `task.attributes` — a fifth map of the class the doc above says has four.
5. Run `grep -n "attribute_keys_violation(" services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs` — five call sites (telephony.attributes, sms.templateParameters, email.templateParameters, whatsApp.templateParameters, task.attributes), one more than the doc's enumeration.
6. Read tests/all/attribute_map_keys.rs:24-28 and :54-65: the suite written to hold the whole class to one rule says "The maps under test are the four the batch accepts" and its `CHANNELS` table is `[(&str, &str); 4]` sourced from "the four members of `ChannelSubtypeParameters`", so the fifth map is outside the census.
7. Read tests/all/attribute_map_keys.rs:819-826: the model-pinning case iterates `Telephony/Sms/Email/WhatsAppChannelSubtypeParameters` under "one set of rules judges all four" and never asserts that `TaskChannelSubtypeParameters$attributes` targets `Attributes`, so a model refresh that changed that member's target would not fail this suite.
8. Read tests/all/task_channel_subtype.rs:22-25 and :549-551 to confirm the handler really does weigh the task block's attribute keys, so the code is right and the two enumerations are the drifted side.
9. Run `smithy_query(query="shape", shape="ReferenceName,SegmentAttributeName")`: both declare `@length` alone with no `@pattern`, confirming the task block's `references` and `segmentAttributes` belong to the separate helpers and that `task.attributes` is the only member missing from this class's two enumerations.
