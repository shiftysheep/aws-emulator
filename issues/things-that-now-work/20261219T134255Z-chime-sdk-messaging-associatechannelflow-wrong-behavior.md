Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 89db20ef951a384cf0ac7d9f65c3c75bb54d3f36

# AssociateChannelFlow writes the channel's ChannelFlowArn without advancing its LastUpdatedTimestamp

_Filed: 2026-12-19T13:42:55Z_
_Operation: AssociateChannelFlow | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `89db20ef951a384cf0ac7d9f65c3c75bb54d3f36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`AssociateChannelFlow` replaces `ChannelRecord::channel_flow_arn` — a member of the modelled `Channel` structure that `DescribeChannel` reports — but, unlike every sibling handler in this same crate that writes a member of that projection, it leaves `channel.last_updated_millis` untouched. The result is that a `DescribeChannel` issued right after a successful association reports the NEW `ChannelFlowArn` beside a `LastUpdatedTimestamp` from before the association, i.e. a stamp that predates the channel's most recent write.

The two sibling writers in this crate both advance the stamp, including the one that is just as much a sub-resource PUT on the channel (`PUT /channels/{ChannelArn}/expiration-settings` vs this operation's `PUT /channels/{ChannelArn}/channel-flow`), so the crate's own convention is that a write to a channel sub-resource that changes a `Channel` member advances the channel's `LastUpdatedTimestamp`. This handler is the exception, and nothing in the crate states a reason for it.

## Evidence

The model makes `ChannelFlowArn` a member of `Channel` and defines the stamp as the channel's last update:
- `smithy_query(query="shape", shape="Channel")`: `"ChannelFlowArn": {"target": "ChimeArn", ... "doc": "<p>The ARN of the channel flow.</p>"}` and `"LastUpdatedTimestamp": {"target": "Timestamp", ... "doc": "<p>The time at which a channel was last updated.</p>"}`

Both are projected from the same record, side by side:
- `src/state.rs:1610-1611`:
```
            last_updated_timestamp: Some(date_time(self.last_updated_millis)),
            channel_flow_arn: self.channel_flow_arn.clone(),
```

This handler writes the one and not the other:
- `src/ops/associate_channel_flow.rs:252-255`:
```
        // One channel, one channel flow: the stored association is REPLACED, so a second
        // `AssociateChannelFlow` leaves the channel associated with the flow it named and
        // with no trace of the one before it.
        channel.channel_flow_arn = Some(input.channel_flow_arn);
```
(no assignment to `channel.last_updated_millis` anywhere in the file)

The sibling sub-resource PUT on the same channel does advance it:
- `src/ops/put_channel_expiration_settings.rs:230-234`:
```
        // A PUT of the expiry sub-resource REPLACES it: the settings the request carries
        // become the ones in force, and a request carrying none leaves the channel with
        // no expiry at all.
        channel.expiration_settings = input.expiration_settings;
        channel.last_updated_millis = now;
```

And so does the channel update:
- `src/ops/update_channel.rs:216-218`:
```
        // The accepted update is the channel's most recent write, whichever members it
        // carried.
        channel.last_updated_millis = now;
```

Test coverage: `tests/all/channel_flows.rs:1317` onwards pins `DescribeChannel`'s `ChannelFlowArn` after an association (`tests/all/channel_flows.rs:1417-1422`) but asserts nothing about `LastUpdatedTimestamp`; a repo grep for `LastUpdatedTimestamp` in `tests/` shows the only channel-level assertion is `tests/all/channel_updates.rs:449-459`, which covers `UpdateChannel` only. No test pins the current behaviour.

## Steps to Reproduce

1. POST /channels to create a channel under a served app instance, as a bearer that moderates it; note the ChannelArn.
2. GET /channels/{ChannelArn} (DescribeChannel) and record `Channel.LastUpdatedTimestamp` (= the create instant).
3. POST /channel-flows to create a channel flow under the same app instance.
4. Wait long enough for the clock to advance, then PUT /channels/{ChannelArn}/channel-flow with that ChannelFlowArn (AssociateChannelFlow) — expect 200.
5. GET /channels/{ChannelArn} again: `Channel.ChannelFlowArn` is now the associated flow, but `Channel.LastUpdatedTimestamp` is unchanged from step 2 — the channel reports a last-update instant that predates its most recent write.
6. Contrast: PUT /channels/{ChannelArn}/expiration-settings and re-describe — there `LastUpdatedTimestamp` does advance (src/ops/put_channel_expiration_settings.rs:234).
