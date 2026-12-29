Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 0aee5a7b07009638c149520207aa613356157df3

# request_names_what_its_contact_needs re-spells the ChannelSubtypeParameters::Task → ChannelSubtypeConfig::task pairing by hand, outside the channel_subtype_blocks! table whose own doc says naming each member ONCE is what keeps the readers answering about the same channels

_Filed: 2026-12-29T04:20:05Z_
_Operation: PutOutboundRequestBatch | Class: maintainability_

> _Note: this issue was identified against the code base at commit `0aee5a7b07009638c149520207aa613356157df3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`src/state.rs` holds one table, `channel_subtype_blocks!`, whose stated purpose is to say exactly once "which member of `ChannelSubtypeConfig` carries the block of the channel which member of `ChannelSubtypeParameters` asks for", and to derive from that row set everything this service decides about a channel's block. Its row `Task => task as None` is what pairs the task union member with the `task` config member, and the generated `dials_requested_channel` reads that pairing (`config.$block.is_some()` under `ChannelSubtypeParameters::$parameters(_)`).

`request_names_what_its_contact_needs`, the second gate `PutOutboundRequestBatch` weighs each request of its batch by, asks the same structure the same question — which config member holds the block of the channel these parameters name — and answers it with a hand-written copy of that one row: it matches `ChannelSubtypeParameters::Task(task)` and reaches for `config.task` directly rather than through the table. So the pairing the table exists to state once is stated twice, 50 lines apart, and the table's own doc ("naming each member here ONCE is what keeps them answering about the same set of channels: a block the structure gains, or a catalog value that comes to name one, is a row added here and all five follow it") is false of this reader: a row added to the table does not reach it.

The handler-visible consequence of the copies drifting is that the two gates one request passes through could resolve to different blocks of the same stored config — `dials_requested_channel` saying the campaign dials the channel while the contact-prerequisite gate reads a different member's defaults, or the reverse. The fix is to give the macro a row-derived accessor for the block behind a `ChannelSubtypeParameters` variant (the task-specific requirement itself — `contactFlowId` or `taskTemplateId`, which `TaskOutboundConfig`'s documentation states and which the function's own doc explains is the one channel carrying such a sentence — stays where it is), so the pairing has one home again. No response and no existing assertion changes.

## Evidence

The table and its stated "one home" rule, `src/state.rs:1611-1626`:
```
/// State, once, which member of `ChannelSubtypeConfig` carries the block of the channel
/// which member of `ChannelSubtypeParameters` asks for, and under which `ChannelSubtype`
/// catalog value — if any — a reader reports that channel; derive from that one table
/// everything this service decides about a channel's block.
...
/// and naming each member here ONCE is what keeps them answering about the same set of
/// channels: a block the structure gains, or a catalog value that comes to name one, is a row added
/// here and all five follow it.
```
The row, `src/state.rs:1720-1726`:
```
channel_subtype_blocks! {
    Email => email as Some("EMAIL"),
    Sms => sms as Some("SMS"),
    Telephony => telephony as Some("TELEPHONY"),
    whatsApp => whats_app as Some("WHATSAPP"),
    Task => task as None,
}
```
The generated reader that takes the pairing off that row, `src/state.rs:1680-1690`:
```
        pub fn dials_requested_channel(
            config: Option<&ChannelSubtypeConfig>,
            parameters: &ChannelSubtypeParameters,
        ) -> bool {
            let Some(config) = config else {
                return false;
            };
            match parameters {
                $(ChannelSubtypeParameters::$parameters(_) => config.$block.is_some(),)+
            }
        }
```
The SECOND copy of the same pairing, written by hand, `src/state.rs:1765-1780`:
```
pub fn request_names_what_its_contact_needs(
    config: Option<&ChannelSubtypeConfig>,
    parameters: &ChannelSubtypeParameters,
) -> bool {
    match parameters {
        ChannelSubtypeParameters::Task(task) => {
            let default = config
                .and_then(|config| config.task.as_ref())
                .map(|block| &block.default_outbound_config);
```
Both are called, one after the other, on the same stored config in `src/ops/put_outbound_request_batch.rs:319-344`:
```
            if !crate::state::dials_requested_channel(
                configured.as_ref(),
                &request.channel_subtype_parameters,
            ) {
...
            if !crate::state::request_names_what_its_contact_needs(
                configured.as_ref(),
                &request.channel_subtype_parameters,
            ) {
```
The crate also states the table's one-home rule on the test side, and its enumeration of the readers does not include the hand-written one — `tests/all/channel_subtype_blocks_are_one_table.rs:3-17`:
```
//! The ONE table that says which `ChannelSubtypeConfig` block a `ChannelSubtype`
//! catalog value names, driven end to end over the wire through an operation that
//! READS the table and the operation that TAKES a block out of it.
...
//! * `PutOutboundRequestBatch` weighs the channel each request asks for against it, so
//!   a request for a channel the campaign holds no block for is the per-request
//!   `InvalidInput` failure and nothing is buffered for it;
```
Test coverage that must stay green and unchanged: `tests/all/channel_subtype_blocks_are_one_table.rs` (the table's readers end to end), `tests/all/task_creation_needs_a_flow_or_template.rs` (the contact-prerequisite gate), `tests/all/task_channel_subtype.rs` and `tests/all/outbound_batch_is_one_rule.rs`.

## Steps to Reproduce

1. Read `src/state.rs:1611-1626`: the `channel_subtype_blocks!` doc declares the table the single statement of which `ChannelSubtypeConfig` member carries the block of the channel a `ChannelSubtypeParameters` member asks for, and says naming each member once is what keeps its readers answering about the same channels.
2. Read `src/state.rs:1725`: the row `Task => task as None` is that pairing for the task channel, and `src/state.rs:1688` is the generated reader that consumes it.
3. Read `src/state.rs:1770-1773`: `request_names_what_its_contact_needs` matches `ChannelSubtypeParameters::Task(task)` and reaches `config.task` directly, re-stating the same row outside the table.
4. Note that both functions are called back to back on one stored config in `src/ops/put_outbound_request_batch.rs:319` and `:341`, so the two copies decide one request.
5. Read `tests/all/channel_subtype_blocks_are_one_table.rs:3-17`: the suite that pins the table as the ONE home enumerates its readers and does not reach the hand-written copy, so a drift between the two is unasserted.
