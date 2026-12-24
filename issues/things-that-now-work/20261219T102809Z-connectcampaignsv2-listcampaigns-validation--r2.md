Issue-Severity: LOW
Issue-Gap-Class: validation
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 50a82928452a0f1913f253205c9974008f7dabb4

# ListCampaigns' instanceIdFilter.operator is a scalar enum member with no catalog backstop, and both homes of that rule claim the class is complete without it

_Filed: 2026-12-19T10:28:09Z_
_Operation: ListCampaigns | Class: validation_

> _Note: this issue was identified against the code base at commit `50a82928452a0f1913f253205c9974008f7dabb4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

This crate holds every scalar enum member of its inputs to the model's catalog TWICE: once at the request boundary (the centralized constraint walk) and once in the handler, through the shared `crate::state::enum_value_violation`. The handler half is deliberate and documented as the backstop that keeps each operation's own contract if the boundary walk ever stops covering a member, and five handlers call it (`DeleteCampaignChannelSubtypeConfig`, `DeleteCampaignCommunicationLimits`, `DeleteCampaignCommunicationTime`, `DeleteConnectInstanceConfig`, `StartInstanceOnboardingJob`).

`ListCampaigns` carries a scalar enum member of its own: `filters.instanceIdFilter.operator`, which the model marks `@required` and targets at `InstanceIdFilterOperator` (one value, `Eq`). Its `handle` body never reaches `enum_value_violation` for it — it never reads `operator` at all. It takes `filter.value` alone and then filters the region's campaigns by instance id, on a comment that asserts the operator rather than weighing it: "`Eq` its one operator, so a filtered list is the campaigns of that Connect instance."

That leaves the member outside both homes of the rule, and each of them states the class is complete:

* `enum_value_violation`'s own doc (src/state.rs:580-588) enumerates "every operation that keeps its own contract for an enum member" and names five members — the filter operator is not one of them;
* `tests/all/enum_catalog_is_one_rule.rs:81` introduces its five-row table as "Every operation of this service that carries a scalar enum member of its own", and `ListCampaigns` is not a row, so the one suite written to hold the whole class to one rule cannot notice that this operation is outside it.

The generated catalog for the member exists in the crate and has no reader at all (`INSTANCE_ID_FILTER_OPERATOR_VALUES`, src/ops/types/shared_types.rs:421 — `grep -rn INSTANCE_ID_FILTER_OPERATOR_VALUES` matches only the definition), which is the same dead-catalog signature the backstop gap leaves wherever it is missing.

There is no wire-visible divergence today, which is why this is LOW: `operator` targets a modelled enum, so the boundary walk refuses an off-catalog value before `handle` runs, exactly as it does for the five members that DO have a backstop — state.rs:590-592 says so in as many words ("A backstop rather than the first line of defence: each of those members targets a modelled enum, so the boundary walk refuses an off-catalog value before a handler runs"). The defect is the missing call site and the two false completeness claims around it: if that walk ever stops covering the member, `ListCampaigns` would silently treat any operator as `Eq`, because nothing in the handler or in the store ever compares it to the catalog.

The fix is to weigh the member beside the handler's other pre-lookup work — `crate::state::enum_value_violation("filters.instanceIdFilter.operator", INSTANCE_ID_FILTER_OPERATOR_VALUES, filter.operator.as_deref())`, answered as this operation's modelled `ValidationException` (HTTP 400) before the instance filter is resolved — and to add the row to `ENUM_MEMBERS`. Every response and every existing test stays as it is.

NOTE ON DEDUPLICATION: the only other `(ListCampaigns, validation)` issue in the backlog (20261129T191124Z-connectcampaignsv2-listcampaigns-validation, FIXED) is about the instance filter resolving only the onboarding half of instance usability — a different gap on the same member, already fixed; the handler now asks both halves (list_campaigns.rs:184-228). This issue is about the operator sub-member's catalog, which that fix did not touch.

## Evidence

The handler asserts the operator instead of weighing it, and never reads it — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/list_campaigns.rs:163-169:

```
        // `InstanceIdFilter` is the one filter the model declares, and `Eq` its one
        // operator, so a filtered list is the campaigns of that Connect instance.
        let instance_id = input
            .filters
            .as_ref()
            .and_then(|filters| filters.instance_id_filter.as_ref())
            .map(|filter| filter.value.clone());
```

`grep -n "enum_value_violation" src/ops/*.rs` names five handlers (delete_campaign_channel_subtype_config.rs:187, delete_campaign_communication_limits.rs:186, delete_campaign_communication_time.rs:184, delete_connect_instance_config.rs:198, start_instance_onboarding_job.rs:187); `list_campaigns.rs` does not appear, and nothing else in the handler weighs `operator`.

The shared rule's own enumeration of the class — src/state.rs:577-588:

```
/// Why the SCALAR at `member` is a bad request, or `None` when the request leaves it
/// out or it holds a value the member's own catalog (`allowed`) holds.
///
/// The scalar counterpart of [`enum_map_keys_violation`], and with it the one place
/// this service weighs a value against an enum catalog itself: every operation that
/// keeps its own contract for an enum member — the `channelSubtype` of the
/// channel-subtype-config deletion, the `config` of the communication-limits and
/// communication-time deletions, the `campaignDeletionPolicy` of the instance-config
/// deletion and the encryption type of an onboarding job's encryption config — refuses
/// an off-catalog value through here, so the one rule is worded one way however many
/// operations hold to it, whether the member is required or optional: a member the
/// request never sent is nothing to weigh.
```

and the crate's census of the same class, which claims to span it — tests/all/enum_catalog_is_one_rule.rs:81-118:

```
/// Every operation of this service that carries a scalar enum member of its own.
const ENUM_MEMBERS: &[EnumMember] = &[
    EnumMember { operation: "DeleteCampaignChannelSubtypeConfig", ... member: "channelSubtype", ... },
    EnumMember { operation: "DeleteCampaignCommunicationLimits", ... member: "config", ... },
    EnumMember { operation: "DeleteCampaignCommunicationTime", ... member: "config", ... },
    EnumMember { operation: "DeleteConnectInstanceConfig", ... member: "campaignDeletionPolicy", ... },
    EnumMember { operation: "StartInstanceOnboardingJob", ... member: "encryptionConfig.encryptionType", ... },
];
```

The omitted member really is one of that class, from the model — `smithy_query(query="shape", shape="InstanceIdFilter,InstanceIdFilterOperator")`:

```
"InstanceIdFilter": {"type": "structure", "members": {
    "value": {"target": "InstanceId", "required": true, ...},
    "operator": {"target": "InstanceIdFilterOperator", "required": true}}}
"InstanceIdFilterOperator": {"type": "string", "values": ["Eq"],
    "members": {"EQ": {"doc": "Equals operator", "value": "Eq"}},
    "doc": "Operators for Connect instance identifier filter"}
```

and the nesting is exactly the nesting the census already covers for `StartInstanceOnboardingJob` — a body structure one level down — src/ops/start_instance_onboarding_job.rs:182-193:

```
    // `EncryptionType`'s catalog (`ENCRYPTION_TYPE_VALUES`) holds KMS alone, so any
    // other type is refused whether or not encryption is enabled. The catalog itself is
    // weighed by `crate::state::enum_value_violation`, the one place this service holds
    // a scalar enum member to its catalog ...
    if let Some(message) = crate::state::enum_value_violation(
        "encryptionConfig.encryptionType",
        ENCRYPTION_TYPE_VALUES,
        config.encryption_type.as_deref(),
    ) {
        return refuse(message);
    }
```

The catalog is already generated and has no reader — src/ops/types/shared_types.rs:420-421:

```
/// The values `InstanceIdFilterOperator` accepts on the wire.
pub const INSTANCE_ID_FILTER_OPERATOR_VALUES: &[&str] = &["Eq"];
```

(`grep -rn "INSTANCE_ID_FILTER_OPERATOR_VALUES" services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/` matches only this definition — nothing in `src/` or `tests/` reads it.)

Why this is LOW and not HIGH — src/state.rs:590-596:

```
/// A backstop rather than the first line of defence: each of those members targets a
/// modelled enum, so the boundary walk refuses an off-catalog value before a handler
/// runs. ...
```

Test coverage surveyed: `tests/all/enum_catalog_is_one_rule.rs` is the only suite for this class and drives exactly the five rows of `ENUM_MEMBERS` (its `drive` helper panics on any other operation: "{other} carries no scalar enum member this suite drives"). The `ListCampaigns` filter suites — `tests/all/campaign_listing_instance_filter.rs` and `tests/all/campaign_scoping`-style cases — send `operator: "Eq"` and never an off-catalog operator, so no test in the crate holds this member to its catalog at either layer.

## Steps to Reproduce

1. Run `smithy_query(query="shape", shape="InstanceIdFilter,InstanceIdFilterOperator")` and confirm `ListCampaigns`' filter carries an `@required` `operator` member targeting a modelled string enum whose one value is `Eq`.
2. Read `services/.../src/ops/list_campaigns.rs:163-169`: the handler takes `filter.value` alone; `operator` is read nowhere in `handle`, and the comment above asserts `Eq` rather than weighing it.
3. Run `grep -n "enum_value_violation" services/.../src/ops/*.rs` — five handlers call the shared catalog check; `list_campaigns.rs` is not among them.
4. Read `services/.../src/state.rs:577-588`: `enum_value_violation` documents itself as "the one place this service weighs a value against an enum catalog itself" and enumerates five members — the filter operator is not one of them.
5. Read `services/.../tests/all/enum_catalog_is_one_rule.rs:81-118`: the comment "Every operation of this service that carries a scalar enum member of its own" sits above a five-row table that omits `ListCampaigns`, so no test holds this member to the catalog at the handler layer.
6. Run `grep -rn "INSTANCE_ID_FILTER_OPERATOR_VALUES" services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/` — the generated catalog exists at `src/ops/types/shared_types.rs:421` and has no reader, confirming the backstop was never wired for this member.
7. Contrast `services/.../src/ops/start_instance_onboarding_job.rs:182-193`, where the sibling body-nested enum member (`encryptionConfig.encryptionType`) IS held to its catalog through the same helper.
