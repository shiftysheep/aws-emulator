Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 88e532f1ad7a5618726215431e273384ae46da76

# The date-time census claims one operation per shape carrying a timestamp and names three, omitting TaskChannelSubtypeParameters$scheduledTime — the fourth, which PutOutboundRequestBatch reads and stores

_Filed: 2026-12-25T23:46:17Z_
_Operation: PutOutboundRequestBatch | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `88e532f1ad7a5618726215431e273384ae46da76`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/date_time_members_take_the_declared_form.rs` is this crate's one home for the rule "every timestamp member of this model travels as an RFC 3339 `date-time` string", and it states that rule as an EXHAUSTIVE one twice over: its first sentence says the form is "driven end to end through one operation of each shape that carries one", and its body generalises over "every timestamp member of this model, since they all target `TimeStamp`" before naming the shapes it drives — "the three shapes that hold a timestamp".

The model holds FOUR request-borne shapes with a `TimeStamp` member, not three. `TaskChannelSubtypeParameters$scheduledTime` targets `TimeStamp` and carries `@timestampFormat("date-time")` exactly as `Schedule$startTime`/`$endTime`, `OutboundRequest$expirationTime` and `ProfileOutboundRequest$expirationTime` do; it is rendered into this crate as `scheduled_time: Option<::aws_smithy_types::DateTime>`, it is read by `PutOutboundRequestBatch` (it sits inside `OutboundRequest$channelSubtypeParameters`, the very member the suite's own second bullet names for the sibling shape), and the record the batch writes keeps it. The member really does travel this service's wire in the declared form: `tests/all/buffered_requests_keep_what_was_submitted.rs` sends it as an RFC 3339 string and reads the stored value back re-rendered as one — so the shape the census omits is the one shape a DIFFERENT suite has to exercise for the rule to be covered at all.

So the crate again holds two statements of one rule that disagree: the file that exists to say which shapes the `date-time` form is driven through tables three of the four, while the crate's own buffer suite drives the fourth. There is no wire divergence — the form is supplied once, at the protocol seam `crate::service::EmulatedService::override_protocol` installs for every member whose schema reports no format, so `scheduledTime` is read and written in the declared form like the other three — which is why this is LOW. The hazard is the one every other census fix in this crate was written to prevent: a reader who takes the header as the index of this model's timestamp members concludes there are three, and an author adding a timestamp-bearing member or a new reader of the task block has no row to extend. The fix is doc-only: add the fourth shape to the header (and, if the suite is to drive it as the others are, a row for `TaskChannelSubtypeParameters$scheduledTime` through `PutOutboundRequestBatch`). No handler, no response and no existing assertion changes.

NOT the already-fixed `20261208T103049Z-connectcampaignsv2-updatecampaignschedule-maintainability`: that issue was about the date-time rule being IMPLEMENTED twice (service-wide at the protocol seam and again by hand in three types modules) and its fix removed the hand-rolled copies; this is about the census of which timestamp MEMBERS that one seam is shown to cover. It is also not any of the fixed `PutOutboundRequestBatch` wrong-behavior issues (`--r2` the clientToken/channel ordering, `--r3` the attribute-key map enumeration), neither of which cites this file or this member.

## Evidence

THE CENSUS, stated as exhaustive twice — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/date_time_members_take_the_declared_form.rs:3-4:

```
//! The FORM a timestamp member of this model travels in on the JSON wire, driven end to
//! end through one operation of each shape that carries one.
```

and date_time_members_take_the_declared_form.rs:10-22, which names three:

```
//! The rule under test: a timestamp member whose model declares
//! `@timestampFormat("date-time")` — every timestamp member of this model, since they
//! all target `TimeStamp` (`smithy_query(query="shape", shape="TimeStamp")`) — is READ
//! from and WRITTEN to the wire as an RFC 3339 date-time string, never as the
//! epoch-seconds number the restJson1 protocol defaults to for a member whose schema
//! reports no format. That form is supplied once, for every such member of this service,
//! at the protocol seam `crate::service` installs; this suite drives it through the three
//! shapes that hold a timestamp:
//!
//! * `Schedule$startTime` / `$endTime`, in both directions — `UpdateCampaignSchedule`
//!   reads the window and `DescribeCampaign` reports it back;
//! * `OutboundRequest$expirationTime`, read by `PutOutboundRequestBatch`;
//! * `ProfileOutboundRequest$expirationTime`, read by `PutProfileOutboundRequestBatch`.
```

THE OMITTED FOURTH SHAPE, from the model — `smithy_query(query="shape", shape="TaskChannelSubtypeParameters")` over this crate's smithy-model:

```
"scheduledTime": {"target": "TimeStamp", "timestampFormat": "date-time", "type": "timestamp"}
```

beside the three the census names, which target the same shape — `smithy_query(query="shape", shape="Schedule")`: `"startTime": {"target": "TimeStamp", ..., "timestampFormat": "date-time"}`.

IT IS RENDERED AND READ BY THIS OPERATION — src/ops/types/put_outbound_request_batch_types.rs:77-87 (the shape behind `OutboundRequest$channelSubtypeParameters`, the member the census's own second bullet attributes to `PutOutboundRequestBatch`):

```
#[smithy_macros::smithy(shape = "com.amazonaws.connectcampaignsv2#TaskChannelSubtypeParameters")]
#[derive(Debug, Clone, Default)]
pub struct TaskChannelSubtypeParameters {
...
    pub scheduled_time: Option<::aws_smithy_types::DateTime>,
```

and the handler stores the whole union that carries it — src/ops/put_outbound_request_batch.rs:335-343:

```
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

THE CRATE'S OTHER SUITE REALLY DRIVES THAT MEMBER OVER THE WIRE, so the rule is exercised somewhere the census does not point — tests/all/buffered_requests_keep_what_was_submitted.rs:582-594 (the request body sent):

```
        ("task, every optional member filled", None, || {
            json!({"task": {
...
                "scheduledTime": "2099-01-01T00:00:00Z",
```

and :266-275, which reads the stored value back as an RFC 3339 string to compare it with what was submitted:

```
            set_if_present(
                &mut block,
                "scheduledTime",
                task.scheduled_time.map(|at| {
                    Value::from(
                        at.fmt(::aws_smithy_types::date_time::Format::DateTime)
                            .expect("a formattable instant"),
                    )
                }),
            );
```

THE SEAM THE RULE IS SUPPLIED AT, which is why the behaviour is right and the census is the drifted side — src/service.rs:90-101 and :309-316:

```
//! Every timestamp member of this model targets one shape, `TimeStamp`, which carries
//! `@timestampFormat("date-time")` ... so an
//! instant travels as an RFC 3339 STRING in both directions rather than as the
//! epoch-seconds number `restJson1` defaults to. The generated member schemas drop that
//! format, so the codec is taken from the workspace's shared
//! [`service_common::date_time_json::DateTimeRestJson`] ... this is the ONE place the declared form is
//! supplied
```

CONTEXT (the second home of a date-time rule that likewise does not account for this member, quoted so a fixer sees the whole picture — NOT a change this issue asks for, because the crate deliberately stores the union whole) — src/state.rs:2783-2785:

```
/// The one place that precision lives, so every writer of a `date-time` member
/// (a campaign's schedule window, an outbound request's expiration) keeps records to
/// the same one.
```

against src/state.rs:4242-4245, which states the opposite for this member's container:

```
    /// A request that IS taken is stored as it was submitted:
    /// `channel_subtype_parameters` goes into the record whole (see
    /// [`StoredOutboundRequest`]), so the buffer says what each pending request is for
    /// and not merely that one is pending.
```

TEST COVERAGE SURVEYED (why this is doc-only and LOW): the three shapes the census names are each asserted end to end by `date_time_members_take_the_declared_form.rs` (:126-161, :166-207, :213-269) and the fourth by `buffered_requests_keep_what_was_submitted.rs` (:582-594 with :266-275), so correcting the header changes no response and no assertion.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/date_time_members_take_the_declared_form.rs:3-4 and :10-22: the suite claims the form is driven "through one operation of each shape that carries one" and over "every timestamp member of this model", then names "the three shapes that hold a timestamp" — `Schedule`, `OutboundRequest`, `ProfileOutboundRequest`.
2. Run `smithy_query(query="shape", shape="TaskChannelSubtypeParameters")` over the crate's smithy-model: `scheduledTime` targets `TimeStamp` and reports `"timestampFormat": "date-time"`, exactly as `Schedule$startTime` and `OutboundRequest$expirationTime` do — a FOURTH shape holding a timestamp.
3. Read src/ops/types/put_outbound_request_batch_types.rs:77-87: that member is rendered into this crate as `scheduled_time: Option<::aws_smithy_types::DateTime>` on the shape behind `OutboundRequest$channelSubtypeParameters`, which `PutOutboundRequestBatch` reads.
4. Read src/ops/put_outbound_request_batch.rs:335-343: the handler passes `&request.channel_subtype_parameters` into the buffer, so the record the batch writes holds that timestamp.
5. Run `grep -rn 'scheduledTime\|scheduled_time' tests/ src/`: the only suite that drives it is tests/all/buffered_requests_keep_what_was_submitted.rs (:594 sends `"2099-01-01T00:00:00Z"`, :266-275 reads the stored value back as an RFC 3339 string) — never date_time_members_take_the_declared_form.rs, the file that claims to cover every timestamp member.
6. Read src/service.rs:90-101 and :309-316: the declared form is supplied once at the protocol seam for every member whose generated schema reports no format, so `scheduledTime` behaves correctly and the census sentence is the drifted side.
7. Run `cargo test -p service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2 date_time_members_take_the_declared_form buffered_requests_keep_what_was_submitted`: both pass today, confirming the correction is doc-only.
