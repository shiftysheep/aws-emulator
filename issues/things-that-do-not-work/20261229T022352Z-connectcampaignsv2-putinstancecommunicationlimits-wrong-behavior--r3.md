Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 73269aeb957a23ada58a31e2031c6a04e7ccb3d3

# `configured`'s rule claims to be the ONE representation of "configured for nothing" on this service's records, while the instance record stores an empty `InstanceCommunicationLimitsConfig` as a second one

_Filed: 2026-12-29T02:23:52Z_
_Operation: PutInstanceCommunicationLimits | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `73269aeb957a23ada58a31e2031c6a04e7ccb3d3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`crate::state::configured` is this crate's single normalisation for an all-optional-members configuration structure, and its doc states the rule with NO scope: "The one representation of \"configured for nothing\" on this service's records, so the write paths and the removal paths of one member cannot disagree about it." The trait it is defined over states the SAME rule 265 lines above it, but scoped to one record: "The campaign record represents \"configured for nothing\" by the ABSENCE of the member it would hold, so one such structure is never stored: every writer asks [`configured`] what to store, and no reader has to tell a structure holding no member from a missing one."

The two statements disagree, and the instance-onboarding record is what exercises the difference. `InstanceCommunicationLimitsConfig` is exactly the class the trait describes — the model gives it one member, `allChannelSubtypes`, and does not mark it `@required`, so a request can carry one that configures nothing at all — yet the crate gives it no `impl OptionalMembersOnly`, and `put_instance_communication_limits` assigns the config straight onto the record (`record.communication_limits = Some(config);`) without asking `configured`. So after `PUT /v2/connect-instance/{id}/communication-limits` with `{"communicationLimitsConfig": {}}`, the instance record holds `Some(InstanceCommunicationLimitsConfig { all_channel_subtypes: None })` and `GetInstanceCommunicationLimits` answers `{"communicationLimitsConfig": {}}` — a structure holding no member, which a reader now DOES have to tell from the missing member an unconfigured instance answers with. That is a second representation of "configured for nothing" on one of this service's records, which the sentence at `state.rs:1864` says does not exist.

The BEHAVIOUR is deliberate and pinned: `tests/all/instance_communication_limits.rs` drives the empty config as its own row with a stated reason ("an empty config: the shape has no required member") and asserts the stored config is projected verbatim, and the suite header states the put is "verbatim, for any config the model admits". So the drifted side is the unscoped sentence on `configured`, not the instance writer — exactly as the already-fixed census issues in this crate were resolved on the doc side. The fix is doc-only: scope `configured`'s "on this service's records" to the campaign record, the way the trait's own doc already does (and, if the instance record is meant to be covered, say why it is not). No handler, no response and no existing assertion changes, which is why this is LOW.

The hazard is the one every other census correction here was written to prevent: a reader who takes `configured`'s sentence at face value concludes no record of this service can hold an empty configuration structure, and an author adding a writer of `InstanceCommunicationLimitsConfig` (or another all-optional structure outside the campaign record) has no statement telling them which side of the rule they are on — while a client reading `GetInstanceCommunicationLimits` must distinguish `{}` from an absent member that the rule says cannot occur.

This is NOT the fixed `20261224T101842Z-connectcampaignsv2-putinstancecommunicationlimits-maintainability` (the onboarded-instance predicate written twice) nor the fixed `20261223T172841Z-...-wrong-behavior--r2` (the instance-mutation audit census); neither cites `configured`, `OptionalMembersOnly` or this member.

## Evidence

THE UNSCOPED RULE — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:1861-1872:

```
/// `config` as a record holds it: a structure holding no member at all holds nothing,
/// so the record carries no member rather than an empty structure.
///
/// The one representation of "configured for nothing" on this service's records, so the
/// write paths and the removal paths of one member cannot disagree about it.
pub fn configured<C: OptionalMembersOnly>(config: C) -> Option<C> {
    if config.holds_no_member() {
        None
    } else {
        Some(config)
    }
}
```

THE SAME RULE, SCOPED TO ONE RECORD, in the same file — src/state.rs:1594-1600:

```
/// A configuration structure every one of whose modelled members is optional, so a
/// request can carry one that configures nothing at all.
///
/// The campaign record represents "configured for nothing" by the ABSENCE of the
/// member it would hold, so one such structure is never stored: every writer asks
/// [`configured`] what to store, and no reader has to tell a structure holding no
/// member from a missing one.
```

THE WRITER THAT SKIPS IT — src/state.rs:4526-4540 (no `configured` call; compare the campaign-side sibling below):

```
    pub fn put_instance_communication_limits(
        &mut self,
        region: &str,
        connect_instance_id: &str,
        config: InstanceCommunicationLimitsConfig,
        now: SystemTime,
    ) -> bool {
        match self.onboarded_instance_mut(region, connect_instance_id, now) {
            Some(record) => {
                record.communication_limits = Some(config);
                true
```

THE CAMPAIGN-SIDE SIBLING THAT DOES — src/state.rs:2288-2296 (`UpdateCampaignCommunicationLimits`' write of a communication-limits structure of the very same class):

```
    pub fn set_communication_limits_override(
        &mut self,
        config: CommunicationLimitsConfig,
        now: SystemTime,
    ) {
        if write_member(&mut self.communication_limits_override, configured(config)) {
            self.mark_modified(now);
        }
    }
```

THE SHAPE IS OF THE CLASS THE TRAIT DESCRIBES — `smithy_query(query="shape", shape="InstanceCommunicationLimitsConfig")` over this crate's smithy-model:

```
"InstanceCommunicationLimitsConfig": {"type": "structure", "members": {"allChannelSubtypes": {"target": "CommunicationLimits"}}, "doc": "Instance Communication limits config"}
```

— one member, no `@required`, i.e. "a structure every one of whose modelled members is optional" — yet `grep -n 'OptionalMembersOnly|configured\(' src/` shows the trait has exactly two impls and `configured` exactly two call sites, all on the campaign record: src/state.rs:1635 (`ChannelSubtypeConfig`), :1852 (`CommunicationLimitsConfig`), :2273 and :2293. `InstanceCommunicationLimitsConfig` appears at none of them.

THE READER THAT NOW SEES BOTH FORMS — src/ops/get_instance_communication_limits.rs:224-230:

```
        // The whole of the operation: the stored config, verbatim. An onboarded
        // instance nobody has configured limits for carries none, and the modelled
        // member is optional precisely so that reads as "no limits set" rather than as
        // a config of zero limits.
        Ok(GetInstanceCommunicationLimitsOutput {
            communication_limits_config: record.communication_limits.clone(),
        })
```

TEST COVERAGE (why the fix is doc-only and this is LOW) — tests/all/instance_communication_limits.rs:208-211 drives the empty config as its own row with a stated reason:

```
        (
            "an empty config: the shape has no required member",
            vec![json!({})],
        ),
```

and the suite header, tests/all/instance_communication_limits.rs:10-13, states the behaviour the row pins:

```
//! * the put REPLACES the instance's `communicationLimitsConfig` with the config it
//!   was given, whatever that instance held before, and the stored config is what
//!   every later read of the instance projects — verbatim, for any config the model
//!   admits and any `InstanceId`;
```

The campaign side is pinned the other way by tests/all/campaign_config_configuring_nothing.rs:11-15 ("an override holding no member overrides nothing, so it is TAKEN and the record carries NO `communicationLimitsOverride` rather than an empty structure"), so the two records really do represent "configured for nothing" differently and only `configured`'s sentence claims otherwise.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs:1864-1865: `configured`'s doc states "The one representation of \"configured for nothing\" on this service's records, so the write paths and the removal paths of one member cannot disagree about it" — with no record named.
2. Read src/state.rs:1597-1600: the trait the helper is defined over states the same rule as "The campaign record represents \"configured for nothing\" by the ABSENCE of the member it would hold, so one such structure is never stored ... and no reader has to tell a structure holding no member from a missing one".
3. Run `smithy_query(query="shape", shape="InstanceCommunicationLimitsConfig")` over the crate's smithy-model: one member, `allChannelSubtypes`, not `@required` — a structure of exactly the class the trait describes.
4. Run `grep -n 'OptionalMembersOnly\|configured(' services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/state.rs`: the trait is implemented only for `ChannelSubtypeConfig` (:1635) and `CommunicationLimitsConfig` (:1852), and `configured` is called only at :2273 and :2293 — both campaign-record writers. `InstanceCommunicationLimitsConfig` has no impl and no call site.
5. Read src/state.rs:4533-4536: `put_instance_communication_limits` assigns `record.communication_limits = Some(config);` directly, so an `InstanceCommunicationLimitsConfig` holding no member is stored as an empty structure.
6. Start an instance onboarding so the instance is SUCCEEDED, then `PUT /v2/connect-instance/{id}/communication-limits` with body `{"communicationLimitsConfig": {}}` and `GET` the same path: the read answers `{"communicationLimitsConfig": {}}`, where an instance nobody configured answers with the member absent — two representations of "configured for nothing" on one of this service's records.
7. Compare with the campaign side: `POST /v2/campaigns/{id}/communication-limits` with `{"communicationLimitsOverride": {}}` followed by `GET /v2/campaigns/{id}`, which omits `communicationLimitsOverride` entirely (src/state.rs:2293 -> `configured`).
8. Read tests/all/instance_communication_limits.rs:208-211 and :10-13: the empty config is driven as its own row with the stated reason "the shape has no required member" and asserted to be projected verbatim, so the behaviour is deliberate and the sentence at src/state.rs:1864 is the drifted side.
9. Run `cargo test -p service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2 instance_communication_limits campaign_config_configuring_nothing`: both pass today, confirming that scoping the sentence changes no response and no assertion.
