Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.cloudtraildata#CloudTrailDataService
Issue-Commit: dfd4cc48e704e7ef52c7343b77acf92103b3e0fd

# register_channel writes the "is this a channel ARN" guard twice, leaving an unreachable `return false` branch

_Filed: 2026-12-24T22:56:03Z_
_Operation: PutAuditEvents | Class: maintainability_

> _Note: this issue was identified against the code base at commit `dfd4cc48e704e7ef52c7343b77acf92103b3e0fd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::register_channel` — the seam `cloudtrail:CreateChannel` makes a channel ingestible through, and therefore the entry point every `PutAuditEvents` ingest depends on — decides the SAME rule twice in one body: "is `arn` a channel ARN, and if not answer `false`".

It first calls `parse_channel_arn(arn)` directly and returns `false` when that yields `None`. Eight lines later, after the registry lock is taken, it calls `Channel::from_arn(arn, source)` and returns `false` again when THAT yields `None` — but `Channel::from_arn`'s whole fallibility is the very same `parse_channel_arn(arn)?` call on the very same `arn` string, so by the time the second guard is reached it can never fire. The result is one rule written in two places inside one function, a second parse of the same ARN on every successful registration (and `parse_channel_arn` is not cheap: it calls `emulator_partition()`, which itself mints an ARN through `::engine::emulator_arn` and re-parses it), and a `return false` arm that no input can reach and no test can cover.

The duplication also leaves the function's own documented contract over-specified: the doc names exactly two causes of `false` ("`arn` is not a channel ARN", "this store cannot be reached at all"), both of which are already answered by the two guards above the lock, so the third `return false` corresponds to no documented cause at all.

The fix is local and response-preserving: the already-parsed `ChannelArn` is in hand at line 537, so the `Channel` can be built from it (or the reference cloned) instead of re-parsing the string, and the dead arm removed. No response changes — a non-channel ARN is still refused by the first guard, an already-registered ARN still short-circuits to `true`, and a fresh ARN is still registered.

## Evidence

Copy 1 — the guard, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs:537-539:
```
    let Some(parsed) = parse_channel_arn(arn) else {
        return false;
    };
```

Copy 2 — the same rule again, same function, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs:543-552:
```
    let reference = ChannelRef::Arn(parsed);
    let mut store = state.lock();
    if store.channel(&reference).is_some() {
        return true;
    }
    let Some(channel) = Channel::from_arn(arn, source) else {
        return false;
    };
    store.register_channel(channel);
    true
```

Proof the second copy is the first rule restated — `Channel::from_arn`'s only failure is that same parse, services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs:281-282:
```
    pub fn from_arn(arn: &str, source: impl Into<String>) -> Option<Self> {
        let parsed = parse_channel_arn(arn)?;
```
and its doc, state.rs:277-280: "`None` when `arn` is not a channel ARN; the owner account and the channel id are read off the ARN rather than passed separately".

The contract the third `return false` does not belong to, state.rs:523-526:
```
/// `false` when `arn` is not a channel ARN, or when this store cannot be reached at all
/// (the engine is not the shared in-memory one) — never a silent success: a caller that
/// could not register the channel answers with its own modelled error rather than
/// reporting a channel the data plane cannot ingest onto.
```

Cost of the duplicate parse — `parse_channel_arn` mints and re-parses an ARN just to learn the partition, state.rs:108-113:
```
pub fn emulator_partition() -> String {
    let minted = ::engine::emulator_arn(CHANNEL_ARN_VENDOR, "", CHANNEL_RESOURCE_PREFIX);
    ::service_common::arn::parse(&minted)
        .map(|arn| arn.partition.to_string())
        .unwrap_or_default()
}
```
reached from state.rs:143 (`if arn.partition != emulator_partition()`).

Existing tests that cover this seam and must stay unchanged:
- core/router/tests/all/cloudtrail_channel_ingestion_status.rs:303 `a_channels_ingestion_table_reports_what_its_data_plane_recorded` and :481 `one_channels_ingests_say_nothing_about_another_channel` — both drive `cloudtrail:CreateChannel`, which calls this function (services/service-com-amazonaws-cloudtrail-cloudtrail-20131101/src/state/channels.rs:411 `::service_com_amazonaws_cloudtraildata_cloudtraildataservice::state::register_channel(`), then `PutAuditEvents` and `GetChannel`.
- services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state/control_plane_seam.rs:148 `the_policy_seam_decides_the_external_id_an_ingest_is_held_to` and :277 `the_channel_reports_the_newest_event_id_it_assigned` — exercise `Channel::from_arn` plus the registry accessors the second copy feeds.

## Steps to Reproduce

1. Open services/service-com-amazonaws-cloudtraildata-cloudtraildataservice/src/state.rs and read `register_channel` at lines 532-553.
2. Note the first guard at lines 537-539: `let Some(parsed) = parse_channel_arn(arn) else { return false; };` — the request is already rejected here if `arn` is not a channel ARN.
3. Note the second guard at lines 548-550: `let Some(channel) = Channel::from_arn(arn, source) else { return false; };`.
4. Read `Channel::from_arn` at lines 281-282 and observe its only fallible step is `parse_channel_arn(arn)?` on the same `arn` — so the arm at 549 cannot be reached for any input that got past line 537, and the ARN is parsed a second time on every successful registration.
5. Read `parse_channel_arn` at lines 141-161 and `emulator_partition` at lines 108-113 to see the second parse re-mints and re-parses an ARN just to recompute the partition.
6. Compare with the function's documented `false` causes at lines 523-526, which name only the two conditions already handled above the lock: the third `return false` corresponds to no documented cause.
