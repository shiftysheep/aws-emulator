Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: b44d8c2f7206e914a5155a48437458007b7442e3

# A ListChannelMemberships filtered on HIDDEN drops the DEFAULT members the model says are always returned

_Filed: 2026-12-28T05:20:58Z_
_Operation: ListChannelMemberships | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b44d8c2f7206e914a5155a48437458007b7442e3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ListChannelMemberships` builds its view with a single equality filter on the requested type: `wanted` is the request's `Type` or `"DEFAULT"` when it carries none, and the view keeps only the memberships whose stored type equals `wanted`. So a request carrying `Type=HIDDEN` is answered with the channel's HIDDEN memberships and NOTHING ELSE — every DEFAULT member of the channel, the channel's own creator included, is absent from that page.

The model states the opposite rule twice, on the `Type` member of both membership-creating operations: DEFAULT members are returned *always*, and the HIDDEN filter is what ADDS the hidden ones to that answer ("Otherwise hidden members are not returned"). This crate quotes that very sentence as the reason for its own batch default, and the membership test suite states the rule in the same words — and then asserts the opposite in the same block, expecting the HIDDEN listing to carry only the hidden member and the DEFAULT listing to carry the creator.

The effect is that a moderator which asks for the HIDDEN roster can no longer see the ordinary roster at all, so the two listings never agree on who is in the channel.

## Evidence

MODEL (the behaviour stated by the doc sentence itself):
`smithy_query(query="doc", shape="CreateChannelMembershipRequest", member="Type")` — and the identical sentence on `smithy_query(query="doc", shape="BatchCreateChannelMembershipRequest", member="Type")`:
  "The membership type of a user, DEFAULT or HIDDEN. **Default members are always returned as part of ListChannelMemberships.** Hidden members are only returned if the type filter in ListChannelMemberships equals HIDDEN. Otherwise hidden members are not returned. This is only supported by moderators."

HANDLER (does the opposite) — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/list_channel_memberships.rs:254-263:
```
        // HIDDEN memberships are listed ONLY when the filter names them; every other
        // request lists the DEFAULT ones.
        let wanted = input.r#type.as_deref().unwrap_or("DEFAULT");
        ...
        let mut view: Vec<&crate::state::ChannelMembershipRecord> = channel
            .memberships
            .iter()
            .filter(|m| m.r#type == wanted)
            .collect();
```
`m.r#type == wanted` with `wanted == "HIDDEN"` excludes every DEFAULT membership.

THE CRATE ITSELF QUOTES THE RULE — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/batch_create_channel_membership.rs:414-418:
```
/// the batch has a default and that add does not. DEFAULT is the type the model documents
/// as the one `ListChannelMemberships` returns without a filter ("Default members are
/// always returned as part of ListChannelMemberships"), which is also the type
/// `ListChannelMemberships` reads when its own `Type` filter is absent.
const DEFAULT_MEMBERSHIP_TYPE: &str = "DEFAULT";
```

THE TEST STATES THE RULE AND ASSERTS ITS OPPOSITE — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/channel_membership.rs:691-712:
```
        // A DEFAULT member is always listed; a HIDDEN one only when the filter asks for
        // that type.
        ...
        let (expected_default, expected_hidden): (Vec<String>, Vec<String>) = if kind == "HIDDEN" {
            (
                vec![CREATOR.to_string()],
                vec![MEMBER.to_string()],
            )
```
The stated reason above the assertion is "A DEFAULT member is always listed", while `expected_hidden` holds only `MEMBER` — `CREATOR`, a DEFAULT member of the same channel, is expected to be missing from the HIDDEN listing. (The same suite's RULE header at lines 602-603 repeats "a DEFAULT member always, a HIDDEN member only to a listing that asks for that type".)

For completeness, the model's own `smithy_query(query="doc", shape="ListChannelMembershipsRequest", member="Type")` reads "Default members are returned as part of ListChannelMemberships if no type is specified" — the crate followed that wording, but no comment, test or doc in the crate records that it chose between the two sentences, and both the handler's comment and the test's comment assert the "always" reading they then break.

## Steps to Reproduce

1. CreateChannel as CREATOR (the creator becomes a DEFAULT member of its own channel).
2. CreateChannelMembership for MEMBER with Type=HIDDEN, as the channel's moderator.
3. Call ListChannelMemberships with no Type filter: the page reports CREATOR (DEFAULT) only.
4. Call ListChannelMemberships with Type=HIDDEN: the page reports MEMBER only.
5. Expected per the modelled sentence on CreateChannelMembershipRequest$Type — "Default members are always returned as part of ListChannelMemberships" — the HIDDEN-filtered page reports CREATOR *and* MEMBER.
6. Actual: CREATOR is absent from the HIDDEN-filtered page, because src/ops/list_channel_memberships.rs:262 keeps only `m.r#type == "HIDDEN"`.
