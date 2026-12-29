Issue-Severity: MEDIUM
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: def61fb5080a8d85df7bed64fb27e3b8d11882a0

# localTimeZoneConfig's two enum members are scalar enum members no handler weighs, although the enum-catalog rule's own membership test places them in its table

_Filed: 2026-12-28T10:22:03Z_
_Operation: UpdateCampaignCommunicationTime | Class: validation_

> _Note: this issue was identified against the code base at commit `def61fb5080a8d85df7bed64fb27e3b8d11882a0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

The crate keeps a hand-rolled catalog backstop for every scalar enum member of its requests, centralised in `crate::state::enum_value_violation`, and states the membership of that class in two places: `state.rs`'s doc on the helper and `tests/all/enum_catalog_is_one_rule.rs`'s `ENUM_MEMBERS` table. The test's membership rule admits a member "inside a structure that operation's own handler reaches into", and excludes only members that sit BEHIND a union member (the `unit` of a communication limit, one level past the `CommunicationLimits` union).

`CommunicationTimeConfig$localTimeZoneConfig` is a plain `@required` STRUCTURE member of this operation's request — no union anywhere in the path — and it carries two enumerated members: `localTimeZoneDetectionScope` (`LocalTimeZoneDetectionScope`, one of `PRIMARY_ONLY | ALL_AVAILABLE`) and `localTimeZoneDetection` (a list whose member targets `LocalTimeZoneDetectionType`, one of `ZIP_CODE | AREA_CODE`). By the stated rule each is a row of `ENUM_MEMBERS`; neither is, and no handler weighs either value.

The handler of this operation (and of `CreateCampaign`, the other writer of the member) reaches into `communicationTimeConfig` for exactly one leaf — the `dailyHours` map KEYS — and weighs nothing else: `crate::state::communication_time_violation` walks only `communication_time_windows(config)` and calls `enum_map_keys_violation` on each window's `openHours.dailyHours`. `localTimeZoneConfig` is never visited. So the one declared-complete census of this service's scalar enum members omits two members that the census's own membership sentence puts inside it, and the handlers' own contract for them rests on the boundary walk alone — the exact condition that was filed and fixed three times already for `CreateCampaign$type`, `ListCampaigns`' `filters.instanceIdFilter.operator` and `communicationLimitsOverride.instanceLimitsHandling`.

## Evidence

Census home 1 — `tests/all/enum_catalog_is_one_rule.rs:3`:
```
//! The ONE rule every SCALAR enum member of this service is weighed by, driven end to
//! end over the wire through each operation that carries one.
```
`tests/all/enum_catalog_is_one_rule.rs:98-105` states the membership rule:
```
/// Every scalar enum member of this service's requests a HANDLER keeps its own contract
/// for: each member targeting an enumerated string that an operation names itself, whether
/// at the top level of its request (the kind of campaign a create mints, which
/// configuration a deletion removes, which policy an instance-config deletion enacts) or
/// inside a structure that operation's own handler reaches into (an onboarding job's
/// encryption config, a listing's instance filter, a campaign's communication-limits
/// override)
```
and `tests/all/enum_catalog_is_one_rule.rs:107-114` states the ONLY exclusion:
```
/// An enum member deeper inside a configuration document this service judges WHOLE
/// against that document's generated schema — the `unit` of a communication limit, say —
/// is held to its catalog by that walk rather than by a check naming it, ...
/// That line falls behind the `CommunicationLimits`
/// UNION member: `instanceLimitsHandling` is that member's direct SIBLING, a scalar the
/// handlers reach for themselves, so it is a row here
```
`ENUM_MEMBERS` (`tests/all/enum_catalog_is_one_rule.rs:115-188`) holds nine rows — `CreateCampaign$type`, `DeleteCampaignChannelSubtypeConfig$channelSubtype`, both deletions' `config`, `DeleteConnectInstanceConfig$campaignDeletionPolicy`, `encryptionConfig.encryptionType`, `filters.instanceIdFilter.operator` and `communicationLimitsOverride.instanceLimitsHandling` for both writers — and no row for `communicationTimeConfig.localTimeZoneConfig.*`.

Census home 2 — `src/state.rs:593-604`:
```
/// The scalar counterpart of [`enum_map_keys_violation`], and with it the one place
/// this service weighs a value against an enum catalog itself: every operation that
/// keeps its own contract for an enum member — the `type` of the campaign create, the
/// `channelSubtype` of the channel-subtype-config deletion, the `config` of the
/// communication-limits and communication-time deletions, the `campaignDeletionPolicy`
/// of the instance-config deletion, the encryption type of an onboarding job's
/// encryption config, the operator of the campaign listing's instance filter and the
/// `instanceLimitsHandling` of the communication-limits override both writers of that
/// override carry ... —
/// refuses an off-catalog value through here
```
again naming no member of `localTimeZoneConfig`.

The code side — `src/state.rs:656-671`, the WHOLE of what a handler weighs inside a `communicationTimeConfig`:
```
pub fn communication_time_violation(
    member: &str,
    config: &CommunicationTimeConfig,
) -> Option<String> {
    for (channel, window) in communication_time_windows(config) {
        let OpenHours::dailyHours(daily_hours) = &window.open_hours;
        if let Some(message) = enum_map_keys_violation(
            &format!("{member}.{channel}.openHours.dailyHours"),
```
and `src/ops/update_campaign_communication_time.rs:185-188`, this handler's only check:
```
        if let Some(message) = crate::state::communication_time_violation(
            "communicationTimeConfig",
            &input.communication_time_config,
        ) {
```
`src/ops/create_campaign.rs:282-288` is the same single call for the other writer.

The model side (`smithy_query(query="shape", shape="LocalTimeZoneConfig,LocalTimeZoneDetection,LocalTimeZoneDetectionType,LocalTimeZoneDetectionScope")`): `LocalTimeZoneConfig` members are `defaultTimeZone`, `localTimeZoneDetection` (list, member `LocalTimeZoneDetectionType`, values `["ZIP_CODE","AREA_CODE"]`) and `localTimeZoneDetectionScope` (values `["PRIMARY_ONLY","ALL_AVAILABLE"]`); `CommunicationTimeConfig$localTimeZoneConfig` is `required: true` with no union in the path.

Test coverage: `tests/all/enum_catalog_is_one_rule.rs` drives the nine rows it holds; `tests/all/communication_time_window_constraints.rs` and `tests/all/communication_time_windows_are_one_table.rs` cover the windows, not `localTimeZoneConfig`. Nothing anywhere drives an off-catalog `localTimeZoneDetectionScope` or `localTimeZoneDetection` element.

## Steps to Reproduce

1. Read `tests/all/enum_catalog_is_one_rule.rs:3` and `:98-114` for the class's membership rule, and `:115-188` for the nine-row `ENUM_MEMBERS` table it claims is that class.
2. Read `src/state.rs:593-604` for the second statement of the same membership, which names the same members.
3. Run `smithy_query(query="shape", shape="CommunicationTimeConfig,LocalTimeZoneConfig,LocalTimeZoneDetection,LocalTimeZoneDetectionType,LocalTimeZoneDetectionScope")`: `localTimeZoneConfig` is a required plain structure member of the request, carrying two enumerated members.
4. Read `src/state.rs:656-671`: the only leaf weighed inside a `communicationTimeConfig` is each window's `openHours.dailyHours` KEY set.
5. Read `src/ops/update_campaign_communication_time.rs:185-188` and `src/ops/create_campaign.rs:282-288`: `communication_time_violation` is the whole of each handler's contract for the member, so neither `localTimeZoneDetectionScope` nor the `localTimeZoneDetection` elements is held to its catalog by any handler, and neither is a row of the census that claims to span the class.
