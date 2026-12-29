Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.chimesdkmessaging#ChimeMessagingService
Issue-Commit: 73699b728d67ff5d0df4c76763e74f875337db6a

# Modelled enum catalogs and the MaxResults @range are re-checked by hand in a dozen handlers although this crate states the boundary validator already refuses them

_Filed: 2026-12-25T09:57:49Z_
_Operation: CreateChannel | Class: maintainability_

> _Note: this issue was identified against the code base at commit `73699b728d67ff5d0df4c76763e74f875337db6a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate contradicts itself about who enforces the modelled `@enum` catalogs and the modelled `@range` on `MaxResults`.

Five places in the crate state that the request boundary already refuses both, so the handler needs no check of its own. Yet a dozen handlers hand-roll exactly those two checks against the generated `*_VALUES` catalogs and against a locally redeclared `MAX_RESULTS_MAX`, so the same rule is written twice and the two copies can drift. The clearest pair is the single `ChannelMode` enum: `UpdateChannel` states the boundary refuses a `Mode` outside the catalog and performs no check, while its sibling `CreateChannel` hand-checks the very same catalog.

The framework side of the duplication is real: `vendor/smithy-schema-server/src/constraints.rs` renders the refusal for an out-of-catalog member, and other services in this workspace pin that exact sentence in their own tests, so the hand-rolled branches in this crate are unreachable.

The duplication also already shows a stale copy: `src/ops/types/shared_types.rs:260` declares `PUSH_NOTIFICATION_TYPE_VALUES` and no handler reads it — `SendChannelMessage` and `ChannelFlowCallback` both carry a `PushNotificationConfiguration` whose `Type` is never hand-checked — which is only consistent if the boundary is in fact the enforcer.

The fix is to drop the duplicated branches and keep the single boundary rule the crate's own comments already name. No response and no existing test changes: no test in this crate asserts either hand-rolled sentence (`tests/all` contains no occurrence of "MaxResults must be" or "must be one of"); the paged-listing refusals the tests do pin (`tests/all/paged_listings.rs:632,722,901`) are `NextToken` refusals from `crate::state::page_refusal_error`, not these checks.

## Evidence

The crate states the boundary enforces both rules:

- `src/ops/update_channel.rs:195-197`: "// `Mode` outside the `ChannelMode` catalog, and a `Name` or `Metadata` outside / // its modelled length, are refused by the boundary validator before this handler / // runs, so reaching here means every member is one the channel can hold." — and the handler performs no `Mode` check (`src/ops/update_channel.rs:234-236`: `if let Some(mode) = input.mode { channel.mode = mode; }`).
- `src/ops/put_channel_expiration_settings.rs:220-222`: "// `ExpirationDays` outside the modelled range and an `ExpirationCriterion` / // outside its catalog are refused by the boundary validator before this handler / // runs, so reaching here means the settings are ones a channel can hold."
- `src/state/channel_expiry.rs:83-85`: "// No other value reaches the store: the modelled enum's catalog is enforced by / // the boundary validator ahead of every handler that writes the settings."
- `src/state/push_notification_filters.rs:51-53`: "/// `AllowNotifications` outside its catalog is refused by the boundary validator before any / /// handler runs, so the `FilterRule` ... is the one member left to read".
- `src/ops/put_messaging_streaming_configurations.rs:259-261`: "/// length, each member's presence, and `DataType`'s enum catalog — are already refused by / /// the request boundary before this runs."

The same rules written a second time, by hand:

- `src/ops/create_channel.rs:284-294`:
```
if !CHANNEL_MODE_VALUES.contains(&mode.as_str()) {
    return Err(bad_request(format!(
        "Mode must be one of {CHANNEL_MODE_VALUES:?}; got {mode:?}"
    )));
}
...
if !CHANNEL_PRIVACY_VALUES.contains(&privacy.as_str()) {
```
- `src/ops/create_channel_flow.rs:209-212` asserting the opposite reading outright: "// `FallbackAction` and `InvocationType` are modelled as enums but arrive as / // strings, so the values the model declares are checked here — as `CreateChannel` / // checks `Mode` and `Privacy`. `UpdateChannelFlow` reads the same rule from the / // same place".
- Further copies of the enum check: `src/ops/create_channel_membership.rs:229-234` (`CHANNEL_MEMBERSHIP_TYPE_VALUES`), `src/ops/batch_create_channel_membership.rs:230-234`, `src/ops/list_channel_memberships.rs:189-195`, `src/ops/list_channels.rs:210-215` (`CHANNEL_PRIVACY_VALUES`), `src/ops/list_channel_messages.rs:197-201` (`SORT_ORDER_VALUES`), `src/ops/search_channels.rs:186-199` (`SEARCH_FIELD_KEY_VALUES`, `SEARCH_FIELD_OPERATOR_VALUES`), `src/ops/send_channel_message.rs:239-250` (`CHANNEL_MESSAGE_TYPE_VALUES`, `CHANNEL_MESSAGE_PERSISTENCE_TYPE_VALUES`).
- The `MaxResults` `@range(min:1,max:50)` restated as a local constant plus a branch in eleven listings, e.g. `src/ops/list_sub_channels.rs:193-198` and `:272` (`const MAX_RESULTS_MAX: i32 = 50;`), and identically in `list_channels.rs:246-251`, `list_channel_flows.rs:183-188`, `list_channel_bans.rs`, `list_channel_moderators.rs`, `list_channel_memberships.rs:198-203`, `list_channel_messages.rs:204-209`, `list_channel_memberships_for_app_instance_user.rs:222-227`, `list_channels_moderated_by_app_instance_user.rs:222-227`, `list_channels_associated_with_channel_flow.rs:174-179`, `search_channels.rs:219-224`. Every one of them feeds the branch `input.max_results.unwrap_or(MAX_RESULTS_MAX)`, so the only value that can reach it is the in-range default.

The replacement already in the dependency graph:
- `vendor/smithy-schema-server/src/constraints.rs:156`: `"Member must satisfy enum value set: [{}]",` — and sibling services pin that sentence on the wire, e.g. `services/service-com-amazonaws-kinesisvideo-kinesisvideo-20170930/tests/all/stream_configuration.rs:353`: `"Member must satisfy enum value set: [BEGINS_WITH]",`.

Stale copy proving nothing depends on the hand-rolled layer:
- `src/ops/types/shared_types.rs:260`: `pub const PUSH_NOTIFICATION_TYPE_VALUES: &[&str] = &["DEFAULT", "VOIP"];` — no reader anywhere in the crate.

Test coverage that must stay unchanged: `tests/all/channel_messaging.rs:1819-1825` (both published `max-results` bounds served), `tests/all/paged_listings.rs` (the `NextToken` refusals), `tests/all/messaging_streaming_configurations.rs:399` and `:488-522` (streaming-configuration admission), `src/state/channel_expiry.rs:251-465` (expiry unit tests).

## Steps to Reproduce

1. Open `src/ops/update_channel.rs:195-197` and read the comment stating that a `Mode` outside the `ChannelMode` catalog is refused by the boundary validator before the handler runs; note the handler contains no catalog check.
2. Open `src/ops/create_channel.rs:284-288` and see the same `ChannelMode` catalog checked by hand with `CHANNEL_MODE_VALUES`, plus `CHANNEL_PRIVACY_VALUES` at `:290-294`.
3. Open `src/ops/create_channel_flow.rs:209-212` and read the comment asserting the opposite rule ("modelled as enums but arrive as strings, so the values the model declares are checked here").
4. Open `src/ops/put_channel_expiration_settings.rs:220-222`, `src/state/channel_expiry.rs:83-85`, `src/state/push_notification_filters.rs:51-53` and `src/ops/put_messaging_streaming_configurations.rs:259-261` — four more statements that the boundary already refuses the enum catalogs and the modelled ranges.
5. Grep the crate for `MAX_RESULTS_MAX` and see the same `@range(min:1,max:50)` restated as a private constant and a branch in eleven listing handlers, each reachable only with the in-range default.
6. Grep `tests/` for `MaxResults must be` and `must be one of`: no test asserts either hand-rolled sentence, so removing the duplicated branches leaves every response and every test unchanged.
