Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: bf6c70e52a3c2f893305583a6c5bb8cbbbc5f650

# TaskChannelSubtypeParameters$scheduledTime is stored at the submitted nanosecond precision, although the crate's one home for that rule claims every date-time member this service stores is kept to the millisecond

_Filed: 2026-12-29T19:12:58Z_
_Operation: PutOutboundRequestBatch | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `bf6c70e52a3c2f893305583a6c5bb8cbbbc5f650`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::millisecond_precision` is this crate's single home for the precision a `date-time` instant is held at, and its doc states the rule universally: it is "The one place that precision lives, so every writer of a `date-time` member ... keeps records to the same one". `PutOutboundRequestBatch`'s handler restates that universally at the call site — "A `date-time` instant is kept to the millisecond, as every member of that format this service stores is" — on the very line it truncates `expirationTime`.

The same statement does not hold for the other date-time member that same call stores. Two arguments later the handler passes `&request.channel_subtype_parameters` through untouched, and `take_outbound_request` writes that union into the buffer verbatim (`channel_subtype_parameters: channel_subtype_parameters.clone()`). `TaskChannelSubtypeParameters$scheduledTime` is a member of that union and is modelled `@timestampFormat("date-time")` targeting `TimeStamp`, so a task request submitted with `"scheduledTime": "2099-01-01T00:00:00.123456789Z"` leaves the record holding 123456789 nanoseconds while the `expires_at` written beside it in the same `StoredOutboundRequest` is truncated to whole milliseconds. One record then holds two date-time members at two different precisions, which is exactly the divergence the one-home rule says it exists to prevent ("truncating on the way IN is what makes that so for every later read of the record, rather than leaving two readers to round the same stored value differently").

The crate itself names `scheduledTime` as a stored date-time member of this operation (`tests/all/date_time_members_take_the_declared_form.rs:23-25`: "the record the batch writes keeps it"), so this is not a member the rule was never meant to reach. No test discriminates: the instants that suite sends are deliberately whole milliseconds, and its comment says so while asserting that whole-millisecond choice IS "the precision this service keeps"; the only suite that drives a sub-millisecond remainder (`schedule_timestamp_precision.rs`) scopes its rows to "the two window members" of `Schedule` and its two writers. So the behaviour is pinned by nothing, and the fix — truncating `scheduledTime` through the same shared helper when the union is taken, or narrowing the two universal claims to the members that actually go through it — leaves every response and every existing assertion unchanged.

This is not the already-fixed `20261225T234617Z-connectcampaignsv2-putoutboundrequestbatch-wrong-behavior--r4` (the date-time CENSUS omitting `scheduledTime` from its bullet list, since corrected: the bullet now exists), nor the fixed `20261208T103049Z-connectcampaignsv2-updatecampaignschedule-maintainability` (the date-time WIRE FORM implemented twice). Neither cites `millisecond_precision` or the precision a stored `scheduledTime` is held at.

## Evidence

The rule, stated universally at its one home — `src/state.rs:2837-2854`:
```
/// `timestamp` at the precision this service keeps a `date-time` instant to:
/// MILLISECONDS, with the sub-millisecond remainder of a submitted value dropped.
///
/// The service stores and echoes a caller-supplied instant to the millisecond, so a
/// value submitted with a finer remainder comes back without it: truncating on the way
/// IN is what makes that so for every later read of the record, rather than leaving two
/// readers to round the same stored value differently. Truncation and not rounding — the
/// instant a value names never moves forward.
///
/// The one place that precision lives, so every writer of a `date-time` member
/// (a campaign's schedule window, an outbound request's expiration) keeps records to
/// the same one.
pub fn millisecond_precision(
```

The handler that restates it and then breaks it in the same call — `src/ops/put_outbound_request_batch.rs:356-369`:
```
            // The whole `channelSubtypeParameters` union goes to the store: who this
            // request is to reach and with what is what the request IS, so the buffer
            // keeps it even though no modelled member of this operation's output
            // carries it back.
            let outcome = store.take_outbound_request(
                campaign,
                &request.client_token,
                &request.channel_subtype_parameters,
                // A `date-time` instant is kept to the millisecond, as every member of
                // that format this service stores is (`crate::state::millisecond_precision`).
                crate::state::millisecond_precision(request.expiration_time),
                now,
            );
```
`request.channel_subtype_parameters` is handed over raw; only `expiration_time` is truncated.

The store writing the union verbatim beside the truncated expiry — `src/state.rs:4384-4391`:
```
        stored.outbound_requests.insert(
            client_token.to_string(),
            StoredOutboundRequest {
                id: id.clone(),
                channel_subtype_parameters: channel_subtype_parameters.clone(),
                expires_at,
            },
        );
```

That `scheduledTime` is a `date-time` member — `smithy_query(query="shape", shape="TaskChannelSubtypeParameters")`:
```
"scheduledTime": {"target": "TimeStamp", "timestampFormat": "date-time", "type": "timestamp"}
```
and it is declared on the Rust record this crate stores — `src/ops/types/put_outbound_request_batch_types.rs:87`:
```
    pub scheduled_time: Option<::aws_smithy_types::DateTime>,
```

The crate's own census naming it as a date-time member THIS operation's record keeps — `tests/all/date_time_members_take_the_declared_form.rs:23-25`:
```
//! * `TaskChannelSubtypeParameters$scheduledTime`, read by `PutOutboundRequestBatch` as
//!   well — it travels inside the `OutboundRequest$channelSubtypeParameters` union that
//!   operation takes, and the record the batch writes keeps it.
```

Why no existing test catches it — `tests/all/date_time_members_take_the_declared_form.rs:152-157` (the instants every row of that suite, including the `scheduledTime` row, sends):
```
/// Each one is well in the future, so no row is about a campaign the clock has completed
/// or a request the buffer has expired; the fractional parts are whole milliseconds,
/// which is the precision this service keeps (`schedule_timestamp_precision.rs` is the
/// rule about the remainder).
fn instants() -> Vec<(&'static str, i64, u32)> {
```
and the suite that DOES drive a remainder, scoped to the schedule alone — `tests/all/schedule_timestamp_precision.rs:14-18`:
```
//! The rows span what the rule generalises over: the size of the remainder (none, one
//! nanosecond, one microsecond, a whole number of milliseconds, the largest remainder
//! a nanosecond clock can carry), which of the two window members carries it, and
//! which call wrote the schedule — `CreateCampaign` or `UpdateCampaignSchedule`, the
//! two writers of the member.
```

The complete call-site set of the shared helper, showing `scheduledTime` reaches none of them (`grep -n 'millisecond_precision' src/`): `src/state.rs:2089` (`lastModifiedTime`), `src/state.rs:2866-2867` (`Schedule$startTime`/`$endTime`), `src/ops/put_outbound_request_batch.rs:367` (`OutboundRequest$expirationTime`), `src/ops/put_profile_outbound_request_batch.rs:252` (`ProfileOutboundRequest$expirationTime`) — the same comment sentence appears at that fourth site too:
```
                // A `date-time` instant is kept to the millisecond, as every member of
                // that format this service stores is (`crate::state::millisecond_precision`).
                request.expiration_time.map(crate::state::millisecond_precision),
```

## Steps to Reproduce

1. Read `src/state.rs:2846-2848`: `millisecond_precision` is documented as "The one place that precision lives, so every writer of a `date-time` member ... keeps records to the same one".
2. Read `src/ops/put_outbound_request_batch.rs:365-367`: the handler restates that as "every member of that format this service stores is" while truncating `expirationTime` only.
3. Read `src/ops/put_outbound_request_batch.rs:361-364`: `&request.channel_subtype_parameters` is passed to `take_outbound_request` with no normalisation, and `src/state.rs:4388` writes it into the record with `channel_subtype_parameters.clone()`.
4. Confirm `scheduledTime` is one of those members: `smithy_query(query="shape", shape="TaskChannelSubtypeParameters")` gives `"scheduledTime": {"target": "TimeStamp", "timestampFormat": "date-time"}`, and `src/ops/types/put_outbound_request_batch_types.rs:87` declares it on the stored structure.
5. Over the wire: onboard an instance, `CreateCampaign` with a `task` channel block, `StartCampaign`, then `PUT /v2/campaigns/{id}/outbound-requests` with one request carrying `"expirationTime": "2099-01-01T00:00:00.123456789Z"` and `"channelSubtypeParameters": {"task": {"taskName": "t", "scheduledTime": "2099-01-01T00:00:00.123456789Z"}}`.
6. Read the buffered record out of the engine (as `tests/all/date_time_members_take_the_declared_form.rs:190-249` does): `stored.expires_at` is `…123000000` while the task block's `scheduled_time` is still `…123456789` — two date-time members of one record at two precisions, the state `src/state.rs:2840-2844` says truncating on the way in exists to prevent.
7. Run `cargo test -p service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2 date_time_members_take_the_declared_form schedule_timestamp_precision`: both pass, because the first suite sends only whole-millisecond fractions (`:152-157`) and the second scopes its remainder rows to `Schedule`'s two window members (`:14-18`) — so nothing pins the untruncated `scheduledTime`, and the claim in the two handler comments is the drifted side.
