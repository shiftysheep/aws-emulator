Issue-Severity: LOW
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: d5065fd78acba90ce4eddb933c37a7ec01d096a6

# The crate's one statement of where NotFoundException is raised says "only" the ban and moderator reads, while AssociateChannelFlow raises it for a third, separately documented case

_Filed: 2026-12-28T16:52:18Z_
_Operation: AssociateChannelFlow | Class: error-response_

> _Note: this issue was identified against the code base at commit `d5065fd78acba90ce4eddb933c37a7ec01d096a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate states the rule for its modelled `NotFoundException` in one place — the doc on `ComAmazonawsChimesdkmessagingChimemessagingserviceState::resolve_channel`, the gate every channel-addressed operation passes — and that statement is exclusive: an operation that declares a `NotFoundException` "raises it ONLY for a sub-resource of a channel it HAS resolved for this caller whose absence this service DOES disclose", naming exactly two such sub-resources (`NOT_BANNED_MESSAGE`, `NOT_A_MODERATOR_MESSAGE`). Two further places in the crate repeat that same two-case census as the whole of it: `ABSENT_MESSAGE_REFUSAL`'s doc, and the refusal comment in `get_channel_message.rs`, which says the 404 "is kept for the sub-resources whose absence this service does report (`DescribeChannelBan`, `DescribeChannelModerator`)".

But `AssociateChannelFlow` raises the modelled 404 for a THIRD condition that is neither a sub-resource of the resolved channel nor one of those two: a `ChannelFlowArn` that resolves to no channel flow held under the channel's own app instance. That is deliberate — the handler says so in its own comment, and the crate words a dedicated sentence for it in `CHANNEL_FLOW_NOT_FOUND_MESSAGE`, whose doc describes it as "an absent dependency ... reported as absent rather than as a permission denial", and two test suites pin it on the wire.

So the crate's one home for the 404 rule contradicts the crate's own code and its own second statement of the same rule. The copies can drift in the dangerous direction: a maintainer reading the "only" clause in `resolve_channel` — the doc a reviewer of any channel-addressed refusal lands on first — would conclude that `AssociateChannelFlow`'s 404 is the outlier to be corrected to this service's 403 channel-resolution refusal, reversing behaviour the crate deliberately implements and two suites assert. The defect is the exclusive census, not the handler: the statement in `resolve_channel` (and the two copies of it) enumerates two of the three conditions this crate answers the modelled `NotFoundException` with.

## Evidence

Side 1 — the exclusive rule, stated as the crate's one home for it:
* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:992-998` (doc on `resolve_channel`): "/// request is admitted into, and a scope the service will not admit the caller to is a /// refusal, never an absence — so an operation that does declare a /// `NotFoundException` raises it only for a sub-resource of a channel it HAS resolved /// for this caller whose absence this service DOES disclose ([`NOT_BANNED_MESSAGE`], /// [`NOT_A_MODERATOR_MESSAGE`]; a membership's and a message's absence are /// refused as access instead, [`ABSENT_MEMBERSHIP_REFUSAL`], [`ABSENT_MESSAGE_REFUSAL`])."
* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:2795-2799` (doc on `ABSENT_MESSAGE_REFUSAL`): "/// A message is one of the two sub-resources of a readable channel whose ABSENCE this service /// does not disclose ([`ABSENT_MEMBERSHIP_REFUSAL`] is the other): where an app instance user /// the channel does not hold as a moderator or a banned user is reported absent on the /// modelled 404 /// ([`NOT_A_MODERATOR_MESSAGE`], [`NOT_BANNED_MESSAGE`]) ..."
* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/get_channel_message.rs:240-243`: "// ([`crate::state::ABSENT_MESSAGE_REFUSAL`]). So a caller learns nothing // about a message it was not shown, and the modelled `NotFoundException` is // kept for the sub-resources whose absence this service does report // (`DescribeChannelBan`, `DescribeChannelModerator`)."

Side 2 — the third condition the same crate answers with that 404:
* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/associate_channel_flow.rs:244-255`: "// The channel flow has to be one this service holds UNDER THE CHANNEL'S APP // INSTANCE: a channel flow processes the messages of channels in its own app // instance, so an ARN naming a flow held elsewhere — or none at all — names no // channel flow this request can associate. That is an ABSENT dependency, and this // operation models `NotFoundException` for exactly it." followed by `if flow_app_instance.as_deref() != Some(channel.app_instance_arn.as_str()) { return Err(AssociateChannelFlowErrorModeled::NotFoundException(NotFoundException { code: Some("NotFound".to_string()), message: Some(crate::state::CHANNEL_FLOW_NOT_FOUND_MESSAGE.to_string()), }) .into()); }`
* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/state.rs:1281-1286`: "/// What the service states when a `ChannelFlowArn` that DOES name a channel flow resolves to /// none this service holds, on an operation whose model declares `NotFoundException` (HTTP /// 404, `Code` `NotFound`, documented \"One or more of the resources in the request does not /// exist in the system\"): an absent dependency is reported as absent rather than as a /// permission denial." / `pub const CHANNEL_FLOW_NOT_FOUND_MESSAGE: &str = "The specified channel flow was not found.";`

Test coverage pinning the handler side (so the handler is NOT the thing to change):
* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/input_arn_admission.rs:998` — "// for: an absent dependency, which `AssociateChannelFlow` models `NotFoundException`", asserting `x-amzn-errortype` "NotFoundException" at `input_arn_admission.rs:1050-1051`.
* `services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/tests/all/channel_flows.rs:101-102` — "/// refused with, on an operation that models `NotFoundException`." / `const CHANNEL_FLOW_NOT_FOUND: &str = "The specified channel flow was not found.";`
* The two-case census is likewise pinned by `tests/all/absent_channel_sub_resource.rs:9-11` (the ban and moderator reads) — so the suites assert three conditions where the doc admits two.

## Steps to Reproduce

1. Read `services/.../src/state.rs:992-998` and note the word "only" and the two sentences it names as the whole of what the modelled `NotFoundException` is raised for.
2. Read `services/.../src/ops/associate_channel_flow.rs:244-255` and note a third condition answered with `NotFoundException`, carrying `CHANNEL_FLOW_NOT_FOUND_MESSAGE`.
3. Read `services/.../src/state.rs:1281-1286` and note the crate documents that third condition deliberately ("an absent dependency is reported as absent rather than as a permission denial").
4. Read `services/.../src/ops/get_channel_message.rs:240-243` and `src/state.rs:2795-2799` and note both repeat the two-case census as exhaustive.
5. Run the existing suites: `tests/all/input_arn_admission.rs` asserts the AssociateChannelFlow 404 on the wire, so the handler is the pinned side and the "only" clause is the side that does not describe this crate.
