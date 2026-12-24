Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 479ac13d18410581b063d6c35739e57eddcfccee

# The region-scoping census claims to cover every campaign-{id} operation but omits six, leaving DeleteCampaignChannelSubtypeConfig's region guard unasserted anywhere in the crate

_Filed: 2026-12-17T11:33:52Z_
_Operation: DeleteCampaignChannelSubtypeConfig | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `479ac13d18410581b063d6c35739e57eddcfccee`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/region_scoping.rs` is this crate's one home for the rule that a campaign is reachable only through the endpoint of the region it was created in. Its module header and its two table doc comments each state a COMPLETENESS claim: the tables "cover every implemented operation that addresses a campaign by its `{id}` label" and "every one that addresses a Connect instance by its `{connectInstanceId}` label". Neither table is that.

The model binds 21 operations to a `/v2/campaigns/{id}` route (OPERATIONS.md). `campaign_operations()` carries 15 rows. The six it omits are `UpdateCampaignName`, `UpdateCampaignSchedule`, `UpdateCampaignSource`, `UpdateCampaignChannelSubtypeConfig`, `DeleteCampaignChannelSubtypeConfig` and `DeleteCampaignEntryLimits` — none of those names appears anywhere in the file (`grep -n 'UpdateCampaignName|UpdateCampaignSchedule|UpdateCampaignSource|ChannelSubtypeConfig|/name|/schedule|/source|channel-subtype' tests/all/region_scoping.rs` matches only the unrelated `"/entry-limits"` of the UPDATE row at line 239). The instance table omits `StartInstanceOnboardingJob`, which addresses `PUT /v2/connect-instance/{connectInstanceId}/onboarding`.

Five of the six omitted campaign operations happen to be covered by OTHER suites — `campaign_rename.rs:421-470` for the rename, `campaign_channel_subtype_config_update.rs:455-530` for the channel-subtype UPDATE, and `campaign_configuration_is_one_rule.rs:609-666` (which drives the nine `configuration_operations()` against "a campaign of another region") for the schedule, source and entry-limits rows. `DeleteCampaignChannelSubtypeConfig` is covered by none of them: it is deliberately excluded from `configuration_operations()` (its model declares no `InvalidCampaignStateException`, per state.rs:3777-3784), and every other suite that drives it uses one region. So this one operation's region guard — which the handler really does implement — is asserted by no test in the crate, while the census that exists to make that impossible asserts the opposite.

There is no wire-visible divergence today: `delete_campaign_channel_subtype_config.rs` resolves the id through `request_region(ctx)` + `campaign_mut(&region, ..)` exactly as its covered siblings do, so a cross-region delete is refused 404 right now. That is why this is LOW: the defect is the false completeness claim and the resulting hole in the one census, not a mis-served request. The fix is to add the six rows (and the instance row, or a stated exception for it) to `region_scoping.rs`; no handler, response or existing assertion changes.

## Evidence

The completeness claim — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/region_scoping.rs:14-18:

```
//! Each case spans a TABLE of region pairs rather than one recorded pair, and the
//! operation tables below cover every implemented operation that addresses a campaign
//! by its `{id}` label, every one that addresses a Connect instance by its
//! `{connectInstanceId}` label, and both tag operations, which address a campaign by
//! ARN.
```

restated over the campaign table — region_scoping.rs:198-199:

```
/// Every implemented operation that addresses a campaign by its `{id}` path label, as
/// `(operation, method, path suffix, body)`.
```

and the table under it holds 15 rows only — region_scoping.rs:220-293, whose operation names are, in order: `DescribeCampaign`, `GetCampaignState`, `StartCampaign`, `PauseCampaign`, `ResumeCampaign`, `StopCampaign`, `UpdateCampaignFlowAssociation`, `UpdateCampaignEntryLimits`, `UpdateCampaignCommunicationLimits`, `UpdateCampaignCommunicationTime`, `DeleteCampaignCommunicationLimits`, `DeleteCampaignCommunicationTime`, `PutOutboundRequestBatch`, `PutProfileOutboundRequestBatch`, `DeleteCampaign`.

The operations the model binds to that same `{id}` label and the table omits — OPERATIONS.md:43, :67, :251, :291, :299, :307:

```
## DeleteCampaignChannelSubtypeConfig
- **Route:** `DELETE /v2/campaigns/{id}/channel-subtype-config`
## DeleteCampaignEntryLimits
- **Route:** `DELETE /v2/campaigns/{id}/entry-limits`
## UpdateCampaignChannelSubtypeConfig
- **Route:** `POST /v2/campaigns/{id}/channel-subtype-config`
## UpdateCampaignName
- **Route:** `POST /v2/campaigns/{id}/name`
## UpdateCampaignSchedule
- **Route:** `POST /v2/campaigns/{id}/schedule`
## UpdateCampaignSource
- **Route:** `POST /v2/campaigns/{id}/source`
```

The same claim over the instance table, which omits `StartInstanceOnboardingJob` (`PUT /v2/connect-instance/{connectInstanceId}/onboarding`, OPERATIONS.md:220) — region_scoping.rs:296-297 and the nine rows at :299-359:

```
/// Every implemented operation that addresses a Connect instance by its
/// `{connectInstanceId}` path label, as `(operation, method, path suffix, body)`.
```

The guard that is therefore unasserted — src/ops/delete_campaign_channel_subtype_config.rs:216-233:

```
        // One guard spans the lookup and the write, so a concurrent delete of the
        // campaign itself cannot leave this edit on a record no longer in the store.
        // A campaign is reachable only through the endpoint of the region it was
        // created in, so the id is resolved in the region this request was signed for
        // and the write never reaches another region's campaign.
        let region = crate::state::request_region(ctx);
        let mut store = state.lock();
        let Some(campaign) = store.campaign_mut(&region, &input.id) else {
```

Why no other suite covers it: `campaign_configuration_is_one_rule.rs:609-612` is the only other suite with a cross-region row for a configuration operation, and it drives `configuration_operations()` alone —

```
/// An id no campaign of the request's region answers to is the same refusal from every
/// configuration operation, over several well-formed ids — so the refusal is "no such
/// campaign" rather than anything about one id's shape, and a campaign of another
/// region is exactly that: absent here, and untouched.
```

— whose membership deliberately excludes the channel-subtype operations, src/state.rs:3777-3784:

```
/// A writer of the campaign whose own model declares NO
/// `InvalidCampaignStateException` is not one of those operations and does not come
/// through here: `UpdateCampaignName`, `UpdateCampaignChannelSubtypeConfig` and
/// `DeleteCampaignChannelSubtypeConfig` each declare only `ConflictException` and
/// `ResourceNotFoundException` beside the service-common errors, so each resolves its
/// campaign with [`Self::campaign_mut`] and writes in every state the store holds one
/// in.
```

Test coverage surveyed: `grep -rn "another region|cross-region" tests/` names `campaign_listing_instance_filter.rs`, `campaign_lifecycle_is_one_rule.rs`, `tag_removal.rs`, `campaign_channel_subtype_config_update.rs`, `shared_connect_instance_gate.rs`, `campaign_configuration_is_one_rule.rs`, `region_scoping.rs`, `campaign_state_batch.rs`, `outbound_batch_is_one_rule.rs`, `onboarding_job_failure.rs`, `campaign_rename.rs`, `instance_refusal_messages.rs`, `instance_onboarding_tags_and_outbound_requests.rs` — and `grep -rn "channelSubtype=" tests/` shows every suite that drives the channel-subtype DELETE (`campaign_channel_subtype_config_deletion.rs`, `campaign_config_configuring_nothing.rs`, `configuration_deletion_writes_only_a_removal.rs`, `channel_subtype_blocks_are_one_table.rs`, `configuration_state_gate_membership.rs`, `campaign_not_found_message.rs`, `campaign_configuration_is_one_rule.rs`) does so in a single region.

## Steps to Reproduce

1. Read `tests/all/region_scoping.rs:14-18` and `:198-199`: both state that the operation tables cover EVERY implemented operation that addresses a campaign by its `{id}` label.
2. Read the table at `tests/all/region_scoping.rs:220-293` and count the rows: 15 operations.
3. Compare against the model: `OPERATIONS.md` (or `smithy_query(query="digest")`) binds 21 operations to a `/v2/campaigns/{id}` route — the 15 above plus `UpdateCampaignName`, `UpdateCampaignSchedule`, `UpdateCampaignSource`, `UpdateCampaignChannelSubtypeConfig`, `DeleteCampaignChannelSubtypeConfig` and `DeleteCampaignEntryLimits`.
4. Run `grep -n 'UpdateCampaignName\|UpdateCampaignSchedule\|UpdateCampaignSource\|ChannelSubtypeConfig\|/name\|/schedule\|/source\|channel-subtype' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/region_scoping.rs` — the only match is the unrelated `"/entry-limits"` of the UPDATE row at line 239, confirming none of the six is driven anywhere in the file.
5. Read `tests/all/region_scoping.rs:296-297` and the nine rows at `:299-359`: `StartInstanceOnboardingJob` (`PUT /v2/connect-instance/{connectInstanceId}/onboarding`, OPERATIONS.md:220) is absent although it addresses the instance by that label.
6. Run `grep -rn 'channelSubtype=' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests` and open each matching suite: every one drives `DeleteCampaignChannelSubtypeConfig` in a single region, so its cross-region refusal is asserted by no test in the crate.
7. Read `src/state.rs:3777-3784` and `tests/all/campaign_configuration_is_one_rule.rs:609-666`: the only other cross-region table for configuration writers drives `configuration_operations()`, which excludes the channel-subtype operations by model membership — so the census in `region_scoping.rs` is the only place that claimed to cover this one, and it does not.
