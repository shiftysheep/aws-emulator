Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 2a86549c32b0c9ae9efe162f722dd448bd38efc2

# A task outbound request is buffered although neither it nor the campaign's task defaultOutboundConfig names a contactFlowId or taskTemplateId, which TaskOutboundConfig's own documentation requires at task creation time

_Filed: 2026-12-25T05:09:25Z_
_Operation: PutOutboundRequestBatch | Class: validation_

> _Note: this issue was identified against the code base at commit `2a86549c32b0c9ae9efe162f722dd448bd38efc2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`TaskOutboundConfig` is the structure a campaign's `channelSubtypeConfig.task.defaultOutboundConfig` carries, and the model's documentation on that shape states a rule the shape itself cannot express: "At least one of contactFlowId or taskTemplateId must be provided at task creation time". Both of its members are optional in the shape, and both of the same-named members of `TaskChannelSubtypeParameters` (what a task outbound request carries) are optional too, so the centralized constraint walk cannot enforce the rule either side.

Nothing in this crate weighs it. `PutOutboundRequestBatch` — the call that creates a task for a campaign — resolves the request's channel against the stored config (`dials_requested_channel`), refuses a channel the campaign is not configured for with the model's `InvalidInput` failure code, refuses a request whose `expirationTime` has passed, and takes everything else under a minted `DialRequestId`. A task request carrying only the `@required` `taskName`, submitted to a campaign whose stored `task.defaultOutboundConfig` is the empty structure, passes every one of those checks: it is reported in `successfulRequests` with an id, and the buffer holds a request out of which no task could ever be created.

This is the same CLASS of rule the crate already enforces for the one other shape whose documentation states a cross-member requirement its members cannot: `StartInstanceOnboardingJob`'s `check_encryption_config` exists only to enforce "Only what `EncryptionConfig`'s own documentation states, which the shape cannot express". `TaskOutboundConfig`'s sentence is the second member of that class and reaches no check at all — not in the shared `channel_subtype_parameters_violation`, which weighs the task structure against its generated schema and the key shapes of its three maps and nothing else, and not in either writer of the task block (`CreateCampaign`, `UpdateCampaignChannelSubtypeConfig`), which store the empty `TaskOutboundConfig` verbatim for `DescribeCampaign` to project back.

## Evidence

The model states the rule, and states it as a requirement the shape cannot express — `smithy_query(query="doc", shape="TaskOutboundConfig")`:

```
"Default Task Outbound config. At least one of contactFlowId or taskTemplateId must be provided at task creation time; a contact flow is not required when a task template is supplied."
```

and both members are optional, so no modelled trait can carry that rule — `smithy_query(query="shape", shape="TaskOutboundConfig")`:

```
"TaskOutboundConfig": {"type": "structure", "members": {
    "contactFlowId": {"target": "ContactFlowId", "length": {"max": 500}},
    "taskTemplateId": {"target": "TaskTemplateId", "length": {"min": 1, "max": 500}}}}
```

The request side is optional too — `smithy_query(query="shape", shape="TaskChannelSubtypeParameters")`: `"taskName": {... "required": true ...}`, while `"contactFlowId"`, `"quickConnectId"` and `"taskTemplateId"` carry no `required`.

The handler that creates the task weighs only the channel and the expiry — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/put_outbound_request_batch.rs:315-325:

```
            if !crate::state::dials_requested_channel(
                configured.as_ref(),
                &request.channel_subtype_parameters,
            ) {
                failed_requests.push(FailedRequest {
                    client_token: Some(request.client_token.clone()),
                    id: None,
                    failure_code: Some("InvalidInput".to_string()),
                });
                continue;
            }
```

and then takes the request — put_outbound_request_batch.rs:335-350:

```
            let outcome = store.take_outbound_request(
                campaign,
                &request.client_token,
                &request.channel_subtype_parameters,
...
                Some(crate::state::OutboundRequestOutcome::Taken(id)) => {
                    successful_requests.push(SuccessfulRequest {
                        client_token: Some(request.client_token.clone()),
                        id: Some(id),
                    });
                }
```

The shared check this handler calls for the task parameters covers the generated schema and the three map key shapes alone — src/state.rs:1229-1256:

```
        ChannelSubtypeParameters::Task(task) => structure_refusal(
            &format!("{member}.task"),
            task,
            &TaskChannelSubtypeParameters::SCHEMA,
        )
        .or_else(|| { attribute_keys_violation(... "{member}.task.attributes" ...) })
        .or_else(|| { reference_keys_violation(... "{member}.task.references" ...) })
        .or_else(|| { task.segment_attributes.as_ref().and_then(|attributes| {
                segment_attribute_keys_violation(... "{member}.task.segmentAttributes" ...) }) }),
```

The sibling handler that DOES enforce this class of rule — src/ops/start_instance_onboarding_job.rs:154-167 (doc) and :195-199 (the check):

```
/// Refuse an `encryptionConfig` whose members cannot hold together, with the
/// modelled `ValidationException` (HTTP 400) naming the parameter at fault.
///
/// Only what `EncryptionConfig`'s own documentation states, which the shape cannot
/// express: a KMS key id is needed when encryption is enabled, and KMS is the only
/// supported encryption type.
```
```
    if config.enabled && key.is_empty() {
        return refuse(crate::state::missing_required_parameter_message(
            KEY_ARN_PARAMETER,
        ));
    }
```

The two members are never read anywhere in `src/` outside the generated types and the equality module — `grep -rn 'task_template_id|contact_flow_id' src/` matches only src/ops/types/shared_types.rs:193-194, src/ops/types/put_outbound_request_batch_types.rs:82-84 and src/state/campaign_value_equality.rs:146-149:

```
structural_eq!(TaskOutboundConfig {
    contact_flow_id,
    task_template_id,
});
```

Test coverage surveyed: tests/all/task_channel_subtype.rs is the suite for this channel, and its header lists the rules under test (lines 9-25: the block being stored, the dial gate, the catalog readers, the three map key shapes) — none of them this one. Its task block always supplies one of the two members, and its comment records that the shape does not require either — tests/all/task_channel_subtype.rs:61-69:

```
/// The `task` block of a `channelSubtypeConfig`, in the form its own shape requires:
/// `TaskChannelSubtypeConfig` marks `outboundMode` and `defaultOutboundConfig`
/// `@required`, and `TaskOutboundConfig` marks both of its own members optional.
fn task_block() -> Value {
    json!({
        "outboundMode": {"agentless": {}},
        "defaultOutboundConfig": {"contactFlowId": "flow-0002"}
    })
}
```

So no test in the crate drives a task request for which neither side names a flow or a template, and no comment anywhere admits the rule is left unenforced.

## Steps to Reproduce

1. Run `smithy_query(query="doc", shape="TaskOutboundConfig")` and read the sentence: "At least one of contactFlowId or taskTemplateId must be provided at task creation time".
2. Run `smithy_query(query="shape", shape="TaskOutboundConfig,TaskChannelSubtypeParameters")`: neither `contactFlowId` nor `taskTemplateId` is `@required` on either shape, so no modelled trait carries the rule and the boundary walk cannot enforce it.
3. `StartInstanceOnboardingJob` an instance the Connect registry holds, then `CreateCampaign` for it with `channelSubtypeConfig = {"task": {"outboundMode": {"agentless": {}}, "defaultOutboundConfig": {}}}` — accepted (the only emptiness rule a writer applies is `channel_subtype_config_violation`, which asks whether the config holds any channel BLOCK, src/state.rs:558-564), and `DescribeCampaign` projects the empty `defaultOutboundConfig` back.
4. `StartCampaign` it, then `PutOutboundRequestBatch` with one `outboundRequests` entry whose `channelSubtypeParameters` is `{"task": {"taskName": "x"}}` and a future `expirationTime`.
5. Observe HTTP 200 with that `clientToken` in `successfulRequests` carrying a minted `DialRequestId`: neither the request nor the campaign's default task config names a `contactFlowId` or a `taskTemplateId`, so no task could be created from it.
6. Read src/ops/put_outbound_request_batch.rs:315-350 and src/state.rs:1229-1256: the only per-request refusals are the channel gate and the expiry, and the shared parameter check weighs the generated schema plus three map key shapes — nothing compares `contactFlowId` and `taskTemplateId`.
7. Contrast src/ops/start_instance_onboarding_job.rs:154-199, where the crate enforces the one other documented cross-member rule its shape cannot express.
