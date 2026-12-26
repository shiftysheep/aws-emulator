Issue-Severity: MEDIUM
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 6ec9742d9914418105f2856f7452735b3ec0930c

# BatchCreateChannelMembership reports members under the Type the request asked for even when the stored membership keeps another type

_Filed: 2026-12-21T18:15:06Z_
_Operation: BatchCreateChannelMembership | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `6ec9742d9914418105f2856f7452735b3ec0930c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`BatchCreateChannelMembership` echoes the request's `Type` into `BatchChannelMemberships.Type` and lists every member the channel accepted in `BatchChannelMemberships.Members` — including members the channel ALREADY held a membership for. The crate's one membership write only creates a record when the channel holds none for that member, and never re-states the type of an existing one, so a batch that names `Type: HIDDEN` for an identity that already holds a DEFAULT membership answers 200 claiming a HIDDEN membership was created for it while the store still holds DEFAULT.

The response therefore contradicts the very reads the crate says it commits to: `DescribeChannelMembership` reports that member's `Type` as `DEFAULT`, and `ListChannelMemberships?type=HIDDEN` — which the handler filters strictly on the stored type — does not list it at all, while `?type=DEFAULT` does. The answer is echoed from the request instead of read back from the record the call wrote, which is the opposite of what the crate does elsewhere (`PutMessagingStreamingConfigurations` deliberately reads the stored list back so "the answer reports what this app instance streams under now"). The same write is reached by `CreateChannelMembership`, whose output shape carries no `Type`, so only the batch's answer states a type the store does not hold.

## Evidence

Echoed, not read back — services/service-com-amazonaws-chimesdkmessaging-chimemessagingservice/src/ops/batch_create_channel_membership.rs:342-367:
```
            match outcome {
                Ok(sub_channel_id) => {
                    added.push(member_arn.clone());
...
            batch_channel_memberships: Some(BatchChannelMemberships {
...
                r#type: Some(membership_type),
                members: Some(
                    added
                        .iter()
                        .map(|member_arn| crate::state::identity_of(member_arn, &names))
```

The write never re-states the type of an existing membership — src/state.rs:1895-1932 (`add_membership`), whose own doc says "a member the channel already holds keeps the one membership it has rather than gaining a second" (src/state.rs:1885-1886):
```
        if self.membership(member_arn).is_none() {
...
            self.memberships.push(ChannelMembershipRecord {
                member_arn: member_arn.to_string(),
                r#type: membership_type.to_string(),
```
(the `Ok(...)` on src/state.rs:1930-1932 is returned for an existing membership too, so the handler counts it as `added`).

The same function's doc states the commitment the response breaks — src/state.rs:1877-1879: "A batch whose response reports a member as added is therefore a member the next read of the channel reports." The next read narrows strictly on the STORED type — src/ops/list_channel_memberships.rs:254-263:
```
        // HIDDEN memberships are listed ONLY when the filter names them; every other
        // request lists the DEFAULT ones.
        let wanted = input.r#type.as_deref().unwrap_or("DEFAULT");
...
            .filter(|m| m.r#type == wanted)
```
and `DescribeChannelMembership` reports the stored type verbatim — src/state.rs:2490: `r#type: Some(self.r#type.clone()),`.

The crate's own counter-example for echoing a write back — src/ops/put_messaging_streaming_configurations.rs:227-232:
```
        Ok(PutMessagingStreamingConfigurationsOutput {
            // Read back out of the store rather than echoed from the request, so the
            // answer reports what this app instance streams under now.
            streaming_configurations: store
                .streaming_configurations(&input.app_instance_arn)
```

Test coverage: tests/all/batch_channel_membership.rs and tests/all/batch_membership_set_invariant.rs exercise the batch add and the set invariant, but no case re-adds an existing member under a DIFFERENT `Type` and then reads `ListChannelMemberships?type=HIDDEN` / `DescribeChannelMembership` back.

## Steps to Reproduce

1. CreateChannel as the creator, then CreateChannelMembership for member M with Type DEFAULT (or let a batch add M as DEFAULT).
2. Call BatchCreateChannelMembership on the same channel with MemberArns [M] and Type HIDDEN, as a moderator of the channel.
3. Observe the 200: BatchChannelMemberships.Type is "HIDDEN" and Members contains M, with no entry for M in Errors.
4. Call ListChannelMemberships on the channel with type=HIDDEN: M is absent; call it with type=DEFAULT: M is present.
5. Call DescribeChannelMembership for M: Type is reported as DEFAULT, contradicting the batch's answer.
