Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: b9ff771aea950db31d33d4c997ab84681314ecca

# configurable_campaign's census of the campaign writers the state gate does NOT judge names three of the five, omitting both tagging operations — and misstates how they resolve their campaign

_Filed: 2026-12-28T03:55:05Z_
_Operation: TagResource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `b9ff771aea950db31d33d4c997ab84681314ecca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`ComAmazonawsConnectcampaignsv2Amazonconnectcampaignservicev2State::configurable_campaign` is the single entry point of this crate's campaign-configuration state gate, and its doc is the crate's one statement of that gate's MEMBERSHIP: every handler that bypasses the gate points back at it rather than restating the list (see `update_campaign_name.rs:191-196` and `delete_campaign_channel_subtype_config.rs:237-242`, each of which says "Which writers of a campaign the shared configuration-state gate does judge is enumerated once, on the gate itself").

That statement defines the complement class as "A writer of the campaign whose own model declares NO `InvalidCampaignStateException`" and then enumerates it as exactly three operations — `UpdateCampaignName`, `UpdateCampaignChannelSubtypeConfig`, `DeleteCampaignChannelSubtypeConfig` — justifying the membership with "each declare only `ConflictException` and `ResourceNotFoundException` beside the service-common errors, so each resolves its campaign with `Self::campaign_mut`".

Two things in this same crate contradict that:

1. `TagResource` and `UntagResource` are writers of the campaign record too — they call `StoredCampaign::set_tags` / `StoredCampaign::remove_tags`, which `mark_modified` the record, so a tag write changes the `lastModifiedTime` and the `tags` map `DescribeCampaign` projects. Their models declare no `InvalidCampaignStateException` either, so they fall squarely in the class the doc defines, yet neither is named. The crate's own suite for this rule counts FIVE such writers, not three.
2. The justification clause is false for both of them twice over: neither declares `ConflictException` at all (their modelled errors are `ResourceNotFoundException` and `ThrottlingException` beside the service-common set), and neither resolves its campaign with `Self::campaign_mut` — both go through `tagged_campaign_mut`, the ARN-addressed resolver.

Because this is the crate's ONE statement of who is and is not state-gated, a reader (or a later change) consulting it is told the tagging plane is not a writer of the campaign at all, which is precisely the kind of drift this doc exists to prevent.

## Evidence

The census, in `src/state.rs:4040-4047`:

```
/// A writer of the campaign whose own model declares NO
/// `InvalidCampaignStateException` is not one of those operations and does not come
/// through here: `UpdateCampaignName`, `UpdateCampaignChannelSubtypeConfig` and
/// `DeleteCampaignChannelSubtypeConfig` each declare only `ConflictException` and
/// `ResourceNotFoundException` beside the service-common errors, so each resolves its
/// campaign with [`Self::campaign_mut`] and writes in every state the store holds one
/// in. The model is what decides the membership of this list, not whether an
/// operation's name reads like a configuration change.
```

The crate's own suite for the same rule, `tests/all/campaign_configuration_is_one_rule.rs:32-34`, counts five:

```
//! leaves it exactly as it was. `UpdateCampaignName`, the two channel-subtype-config
//! operations and the two tagging operations are writers of the campaign as well, so
//! they are driven here beside the operations the state rule above covers.
```

That the tagging operations ARE writers of the campaign record — `src/ops/tag_resource.rs:236`:

```
        campaign.set_tags(merged, ::std::time::SystemTime::now());
```

`src/ops/untag_resource.rs:222-225`:

```
        campaign.remove_tags(
            input.tag_keys.iter().map(String::as_str),
            ::std::time::SystemTime::now(),
        );
```

and `src/state.rs:2061-2064`, which stamps the record on such a write:

```
    pub fn set_tags(&mut self, tags: BTreeMap<String, String>, now: SystemTime) {
        if write_member(&mut self.tags, tags) {
            self.mark_modified(now);
        }
    }
```

That they do NOT resolve with `campaign_mut`, contradicting the quoted justification — `src/ops/tag_resource.rs:215` and `src/ops/untag_resource.rs:213`:

```
        let campaign = store.tagged_campaign_mut(&region, &input.arn)?;
```

And that they declare no `ConflictException`: `smithy_query(query="operation", operation="TagResource,UntagResource")` reports each operation's errors as `AccessDeniedException`, `InternalServerException`, `ResourceNotFoundException`, `ThrottlingException`, `ValidationException` — no `ConflictException` and no `InvalidCampaignStateException`.

Test coverage: `tests/all/campaign_configuration_is_one_rule.rs` drives all five writers (including both tagging operations) and `tests/all/configuration_gate_membership_is_the_models.rs` pins the gate's membership to each operation's declared errors, so the behaviour is pinned while only the state.rs census disagrees with it.

## Steps to Reproduce

1. Read `services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:4040-4047` — the doc on `configurable_campaign`, which the bypassing handlers point at as the single statement of the gate's membership.
2. Note that it defines the non-gated class as "A writer of the campaign whose own model declares NO `InvalidCampaignStateException`" and then names exactly three operations.
3. Read `services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/campaign_configuration_is_one_rule.rs:32-34`, which names five writers of the campaign outside that rule — adding "the two tagging operations".
4. Confirm the tagging operations really write the campaign record: `src/ops/tag_resource.rs:236` calls `set_tags`, `src/ops/untag_resource.rs:222` calls `remove_tags`, and `src/state.rs:2061-2064` / `2074-2086` `mark_modified` the record on either.
5. Confirm the quoted justification is false for them: both resolve with `tagged_campaign_mut` (`tag_resource.rs:215`, `untag_resource.rs:213`), not `campaign_mut`, and `smithy_query(query="operation", operation="TagResource,UntagResource")` shows neither declares `ConflictException`.
