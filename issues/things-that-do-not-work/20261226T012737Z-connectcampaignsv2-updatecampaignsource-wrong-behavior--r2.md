Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 3b3f2e2269bfefe7eba769233da74e08912dbfb3

# campaign_writers()'s census says the configuration rule covers "eight" operations, while the table it points at holds nine and its own row set holds twelve

_Filed: 2026-12-26T01:27:37Z_
_Operation: UpdateCampaignSource | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `3b3f2e2269bfefe7eba769233da74e08912dbfb3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/campaign_configuration_is_one_rule.rs` is this crate's end-to-end suite for the one configuration-change rule, and it holds two tables: `configuration_operations()` (every operation whose own model declares `InvalidCampaignStateException`, the operations that go through `configurable_campaign`) and `campaign_writers()` (every operation that writes a campaign's definition or configuration). The doc of `campaign_writers()` states the relationship between them as arithmetic — "the eight the configuration rule above covers, the rename, and the two channel-subtype-config operations".

Both halves of that sentence are false against the file it is in. `configuration_operations()` returns NINE rows, not eight: `UpdateCampaignSource`, `UpdateCampaignSchedule`, `UpdateCampaignFlowAssociation`, `UpdateCampaignEntryLimits`, `DeleteCampaignEntryLimits`, `UpdateCampaignCommunicationLimits`, `DeleteCampaignCommunicationLimits`, `UpdateCampaignCommunicationTime`, `DeleteCampaignCommunicationTime`. And `campaign_writers()` returns TWELVE rows, where the sentence's own arithmetic (8 + 1 rename + 2 channel-subtype-config) yields eleven. The crate's authoritative statement of the same membership — the doc of `configurable_campaign`, the gate's only entry point — enumerates exactly those nine (`UpdateCampaignSource`, `UpdateCampaignSchedule`, `UpdateCampaignFlowAssociation`, "the communication-limits, communication-time and entry-limits updates and their deletions"), so the handler side and `configuration_operations()` agree with each other and the `campaign_writers()` census is the drifted copy.

There is no wire-visible divergence — every row is present and every assertion passes — which is why this is LOW. The defect is that the suite written to be the readable statement of "which operations this rule covers" miscounts the very table it cross-references, inside the same file. A reader or author extending the configuration plane from that sentence concludes one of the nine configuration writers is outside the gate (or that a writer is missing from `campaign_writers()`) and either adds a duplicate row or routes a writer past `configurable_campaign`. The fix is doc-only: say nine, and make the arithmetic add up to the twelve rows the function returns. No handler, no response and no existing assertion changes.

NOT a duplicate of the open issue `20261220T092441Z-connectcampaignsv2-startcampaign-wrong-behavior`: that one cites `src/state.rs`'s `accepts_configuration_change` doc and `tests/all/configuration_state_gate_membership.rs`, and its subject is the membership RULE ("state-gated exactly where its own model declares that error"). It cites neither `campaign_configuration_is_one_rule.rs:879-882` nor any count, and in fact confirms the correct figure is nine.

## Evidence

THE FALSE COUNT — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/campaign_configuration_is_one_rule.rs:879-882 (doc of `campaign_writers`, defined at :887):

```
/// Every operation that writes a campaign's definition or its configuration: the eight
/// the configuration rule above covers, the rename, and the two channel-subtype-config
/// operations, whose model declares no `InvalidCampaignStateException` and which are
/// therefore not in [`configuration_operations`].
```

THE TABLE IT POINTS AT, IN THE SAME FILE, WITH NINE ROWS — campaign_configuration_is_one_rule.rs:64-71 (its doc) and :83-164 (the rows):

```
/// Every operation that changes a campaign's configuration — the ones whose model
/// declares `InvalidCampaignStateException` beside `ResourceNotFoundException`.
...
fn configuration_operations() -> Vec<Configure> {
```

with the nine rows at :84 `"UpdateCampaignSource"`, :94 `"UpdateCampaignSchedule"`, :103 `"UpdateCampaignFlowAssociation"`, :113 `"UpdateCampaignEntryLimits"`, :120 `"DeleteCampaignEntryLimits"`, :127 `"UpdateCampaignCommunicationLimits"`, :138 `"DeleteCampaignCommunicationLimits"`, :145 `"UpdateCampaignCommunicationTime"`, :157 `"DeleteCampaignCommunicationTime"`.

THE ROW SET THE SENTENCE DESCRIBES, WITH TWELVE ROWS — campaign_configuration_is_one_rule.rs:890, :900, :912, :926, :936, :948, :955, :968, :978, :987, :996, :1005:

```
            operation: "UpdateCampaignName",
            operation: "UpdateCampaignSource",
            operation: "UpdateCampaignSchedule",
            operation: "UpdateCampaignFlowAssociation",
            operation: "UpdateCampaignEntryLimits",
            operation: "DeleteCampaignEntryLimits",
            operation: "UpdateCampaignCommunicationLimits",
            operation: "DeleteCampaignCommunicationLimits",
            operation: "UpdateCampaignCommunicationTime",
            operation: "DeleteCampaignCommunicationTime",
            operation: "UpdateCampaignChannelSubtypeConfig",
            operation: "DeleteCampaignChannelSubtypeConfig",
```

8 + 1 + 2 = 11, not 12.

THE CRATE'S AUTHORITATIVE STATEMENT OF THE SAME MEMBERSHIP, NAMING NINE — src/state.rs:4018-4022 (doc of `configurable_campaign`, the gate's only entry point, defined at :4047):

```
    /// The one place the configuration-change rule of this service lives, so the
    /// configuration writers whose own model declares `InvalidCampaignStateException` —
    /// `UpdateCampaignSource`, `UpdateCampaignSchedule`,
    /// `UpdateCampaignFlowAssociation`, the communication-limits, communication-time
    /// and entry-limits updates and their deletions — cannot disagree about it: the id is
```

THE CODE SIDE, WHICH AGREES WITH NINE — `grep -n 'ConfigurationRejected::NotFound' src/ops/*.rs` returns exactly nine handlers: update_campaign_source.rs:241, update_campaign_schedule.rs:218, update_campaign_flow_association.rs:212, update_campaign_entry_limits.rs:209, update_campaign_communication_time.rs:239, update_campaign_communication_limits.rs:233, delete_campaign_entry_limits.rs:209, delete_campaign_communication_time.rs:239, delete_campaign_communication_limits.rs:241.

TEST COVERAGE (why this is doc-only and LOW): both tables are driven in full by this same suite, and a further suite pins the three writers outside the gate (`tests/all/configuration_state_gate_membership.rs`), so correcting the sentence changes no row, no response and no assertion.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/campaign_configuration_is_one_rule.rs:879-882: the doc of `campaign_writers` states the set as "the eight the configuration rule above covers, the rename, and the two channel-subtype-config operations".
2. Count the rows of `configuration_operations()` in the same file (:83-164): there are NINE, at :84, :94, :103, :113, :120, :127, :138, :145 and :157.
3. Count the rows of `campaign_writers()` in the same file (:887-1010): there are TWELVE, at :890, :900, :912, :926, :936, :948, :955, :968, :978, :987, :996 and :1005 — while the sentence's arithmetic (8 + 1 + 2) yields eleven.
4. Read src/state.rs:4018-4022: the gate's only entry point enumerates the configuration writers as nine (`UpdateCampaignSource`, `UpdateCampaignSchedule`, `UpdateCampaignFlowAssociation`, and the communication-limits, communication-time and entry-limits updates and their deletions).
5. Run `grep -n 'ConfigurationRejected::NotFound' src/ops/*.rs`: nine handlers come through `configurable_campaign`, confirming nine is the figure and the `campaign_writers` doc is the drifted side.
6. Run `cargo test -p service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2 campaign_configuration_is_one_rule`: it passes over all twelve rows, confirming the correction is doc-only.
