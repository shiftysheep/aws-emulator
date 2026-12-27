Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: cb0878b2296cd32b2796340020ec88af9a354fe0

# communicationLimitsOverride.instanceLimitsHandling is a scalar enum member with no catalog backstop, and both homes of that rule claim the class is complete without it

_Filed: 2026-12-22T19:19:10Z_
_Operation: UpdateCampaignCommunicationLimits | Class: validation_

> _Note: this issue was identified against the code base at commit `cb0878b2296cd32b2796340020ec88af9a354fe0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate holds every SCALAR enum member of its inputs to the model's catalog twice: once at the request boundary (the centralized constraint walk) and once in the handler, through the shared `crate::state::enum_value_violation`, documented as the backstop that keeps each operation's own contract if the boundary walk ever stops covering a member. Seven members reach that backstop today (`CreateCampaign`'s `type`, the `channelSubtype`/`config` of the three configuration deletions, `DeleteConnectInstanceConfig`'s `campaignDeletionPolicy`, `StartInstanceOnboardingJob`'s `encryptionConfig.encryptionType` and `ListCampaigns`' `filters.instanceIdFilter.operator`).

`CommunicationLimitsConfig$instanceLimitsHandling` is an eighth member of exactly that class and reaches nothing. It targets the modelled enum `InstanceLimitsHandling` (`OPT_IN` | `OPT_OUT`), it sits one level down inside a structure the handler itself reaches into — `UpdateCampaignCommunicationLimits` reads `input.communication_limits_override.all_channel_subtypes` and weighs that sibling member alone, and `CreateCampaign` does the same for the member it carries — and no handler, and nothing in the store, ever compares it to the catalog. It is stored as a raw `Option<String>` and projected straight back by `DescribeCampaign`.

That leaves the member outside both homes of the rule, and each of them states the class is complete:

* `enum_value_violation`'s own doc (src/state.rs:580-589) enumerates "every operation that keeps its own contract for an enum member" and names seven members — the handling member is not one of them;
* `tests/all/enum_catalog_is_one_rule.rs:93-99` introduces its seven-row table as "Every scalar enum member of this service's requests a HANDLER keeps its own contract for: each member targeting an enumerated string that an operation names itself, whether at the top level of its request … or inside a structure that operation's own handler reaches into", which is precisely what this member is, so the one suite written to hold the whole class to one rule cannot notice that this member is outside it. The table's own carve-out does not cover it: it exempts "An enum member deeper inside a configuration document … — the `unit` of a communication limit, say", i.e. the leaves behind the `CommunicationLimits` UNION member one level further down, not the direct sibling of `allChannelSubtypes` the handler already reads.

The generated catalog for the member exists in the crate and has no reader in `src/` at all (`INSTANCE_LIMITS_HANDLING_VALUES`, src/ops/types/shared_types.rs:425 — only tests, which drive valid values, read it), which is the same dead-catalog signature the missing backstop leaves wherever it is absent.

There is no wire-visible divergence today, which is why this is LOW: the member targets a modelled enum, so the boundary walk refuses an off-catalog value before `handle` runs, exactly as it does for the seven members that DO have a backstop — src/state.rs:591-593 says so in as many words. The defect is the missing call site and the two false completeness claims around it: if that walk ever stopped covering the member, both writers would store whatever arrived and `DescribeCampaign` would project it, because nothing in the handler or in the store ever compares it to the catalog.

NOTE ON DEDUPLICATION: the only other `(UpdateCampaignCommunicationLimits, validation)` issue in the backlog (20261028T222911Z-connectcampaignsv2-updatecampaigncommunicationlimits-validation, FIXED) is about `CommunicationLimit$frequency` / `$maxCountPerRecipient`'s `@range` behind the union member — a different member and a different layer, already resolved. This is also NOT the open `20261219T102809Z-connectcampaignsv2-listcampaigns-validation--r2`: that one is about `filters.instanceIdFilter.operator`, which the handler and both censuses now DO cover (src/ops/list_campaigns.rs:163-174, state.rs:586, enum_catalog_is_one_rule.rs:155-162).

## Evidence

The model declares the member as an enumerated string — `smithy_query(query="shape", shape="CommunicationLimitsConfig,InstanceLimitsHandling")`:

```
"CommunicationLimitsConfig": {"type": "structure", "members": {
    "allChannelSubtypes": {"target": "CommunicationLimits"},
    "instanceLimitsHandling": {"target": "InstanceLimitsHandling"}}}
"InstanceLimitsHandling": {"type": "string", "values": ["OPT_IN", "OPT_OUT"], "doc": "Instance limits handling"}
```

The handler reaches into that very structure and weighs only its sibling — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/update_campaign_communication_limits.rs:176-182:

```
        // The modelled `@length` of `communicationLimitsList` sits on a union member,
        // which the centralized constraint walk does not reach, so an over-long list
        // is refused here — as a bad request, before anything is looked up or stored.
        if let Some(message) = crate::state::communication_limits_violation(
            "communicationLimitsOverride.allChannelSubtypes.communicationLimitsList",
            input.communication_limits_override.all_channel_subtypes.as_ref(),
        ) {
```

and the write that follows stores the document whole — src/ops/update_campaign_communication_limits.rs:265:

```
        campaign.set_communication_limits_override(input.communication_limits_override, now);
```

The shared rule's own enumeration of the class, which omits it — src/state.rs:580-589:

```
/// The scalar counterpart of [`enum_map_keys_violation`], and with it the one place
/// this service weighs a value against an enum catalog itself: every operation that
/// keeps its own contract for an enum member — the `type` of the campaign create, the
/// `channelSubtype` of the channel-subtype-config deletion, the `config` of the
/// communication-limits and communication-time deletions, the `campaignDeletionPolicy`
/// of the instance-config deletion, the encryption type of an onboarding job's
/// encryption config and the operator of the campaign listing's instance filter —
/// refuses an off-catalog value through here, so the one rule is worded one way however
/// many operations hold to it, whether the member is required or optional: a member the
/// request never sent is nothing to weigh.
```

and the crate's census of the same class, whose stated membership rule this member satisfies — tests/all/enum_catalog_is_one_rule.rs:93-105 (above a table of exactly seven rows, :106-163):

```
/// Every scalar enum member of this service's requests a HANDLER keeps its own contract
/// for: each member targeting an enumerated string that an operation names itself,
/// whether at the top level of its request (the kind of campaign a create mints, which
/// configuration a deletion removes, which policy an instance-config deletion enacts) or
/// inside a structure that operation's own handler reaches into (an onboarding job's
/// encryption config, a listing's instance filter) — read off
/// `smithy_query(query="closure", operation="...")` for each of them.
///
/// An enum member deeper inside a configuration document this service judges WHOLE
/// against that document's generated schema — the `unit` of a communication limit, say —
/// is held to its catalog by that walk rather than by a check naming it, which
/// `crate::state::communication_limits_violation` states for every call site; those are
/// that walk's to cover, not this table's.
```

The nesting is exactly the nesting the table already covers for the two structure-nested rows it does hold — src/ops/start_instance_onboarding_job.rs:187-193 and src/ops/list_campaigns.rs:167-173:

```
    if let Some(message) = crate::state::enum_value_violation(
        "encryptionConfig.encryptionType",
        ENCRYPTION_TYPE_VALUES,
        config.encryption_type.as_deref(),
    ) {
```
```
                crate::state::enum_value_violation(
                    "filters.instanceIdFilter.operator",
                    INSTANCE_ID_FILTER_OPERATOR_VALUES,
                    Some(filter.operator.as_str()),
                )
```

The catalog is generated and has no reader in `src/` — src/ops/types/shared_types.rs:424-425:

```
/// The values `InstanceLimitsHandling` accepts on the wire.
pub const INSTANCE_LIMITS_HANDLING_VALUES: &[&str] = &["OPT_IN", "OPT_OUT"];
```

(`grep -n "instance_limits_handling|INSTANCE_LIMITS_HANDLING" src/` matches only this definition, the record field `pub instance_limits_handling: Option<String>` at src/ops/types/shared_types.rs:267, and `holds_no_member`'s emptiness test at src/state.rs:1574 — nothing weighs the value.)

The value is stored raw and projected back — src/state.rs:2220 (`StoredCampaign::to_campaign`):

```
            communication_limits_override: self.communication_limits_override.clone(),
```

Why this is LOW — src/state.rs:591-593:

```
/// A backstop rather than the first line of defence: each of those members targets a
/// modelled enum, so the boundary walk refuses an off-catalog value before a handler
/// runs.
```

Test coverage surveyed: `tests/all/enum_catalog_is_one_rule.rs` is the only suite for this class and drives exactly the seven rows of `ENUM_MEMBERS` (its helper panics on any other operation). The suites that DO send the member — `tests/all/campaign_communication_limits.rs:141-161` ("which `instanceLimitsHandling` value is set (source: the model's `InstanceLimitsHandling` enum, `INSTANCE_LIMITS_HANDLING_VALUES`)"), `tests/all/campaign_config_configuring_nothing.rs:329-332` and `tests/all/configuration_deletion_writes_only_a_removal.rs:152-154` — send only catalog values, so no test in the crate holds this member to its catalog at either layer.

## Steps to Reproduce

1. Run `smithy_query(query="shape", shape="CommunicationLimitsConfig,InstanceLimitsHandling")` and confirm `communicationLimitsOverride` carries an `instanceLimitsHandling` member targeting a modelled string enum whose values are `OPT_IN` and `OPT_OUT`.
2. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/update_campaign_communication_limits.rs:176-182 and :265: the handler reaches into `communication_limits_override` for `all_channel_subtypes` alone and then stores the whole document; `instance_limits_handling` is read nowhere in `handle`. The same holds for src/ops/create_campaign.rs:241-253.
3. Run `grep -n "enum_value_violation" services/.../src/ops/*.rs` — seven call sites across six handlers; neither `update_campaign_communication_limits.rs` nor the `communicationLimitsOverride` branch of `create_campaign.rs` is among them.
4. Read services/.../src/state.rs:580-589: `enum_value_violation` documents itself as "the one place this service weighs a value against an enum catalog itself" and enumerates seven members — `instanceLimitsHandling` is not one of them.
5. Read services/.../tests/all/enum_catalog_is_one_rule.rs:93-99: the membership rule is "each member targeting an enumerated string that an operation names itself … or inside a structure that operation's own handler reaches into", which this member is; then read :100-105, whose carve-out exempts only members "deeper inside a configuration document" such as a communication limit's `unit` (behind the `CommunicationLimits` union), not the direct sibling of `allChannelSubtypes`.
6. Read the table at tests/all/enum_catalog_is_one_rule.rs:106-163: seven rows, none for `communicationLimitsOverride.instanceLimitsHandling`, so no test holds this member to the catalog at the handler layer.
7. Run `grep -rn "INSTANCE_LIMITS_HANDLING_VALUES" services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/` — the generated catalog exists at src/ops/types/shared_types.rs:425 and has no reader in `src/`, confirming the backstop was never wired for this member.
8. Contrast services/.../src/ops/start_instance_onboarding_job.rs:187-193 and src/ops/list_campaigns.rs:167-173, where the two sibling structure-nested enum members ARE held to their catalogs through the same shared helper.
