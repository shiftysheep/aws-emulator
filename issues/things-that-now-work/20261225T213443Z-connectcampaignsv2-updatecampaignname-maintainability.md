Issue-Severity: LOW
Issue-Gap-Class: maintainability
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: 6ac7f2e008491ecff0b588a40ebc76e661974839

# UpdateCampaignName's handler comment claims it is the only campaign update that models no InvalidCampaignStateException, which the gate's own enumeration and UpdateCampaignChannelSubtypeConfig's header contradict

_Filed: 2026-12-25T21:34:43Z_
_Operation: UpdateCampaignName | Class: maintainability_

> _Note: this issue was identified against the code base at commit `6ac7f2e008491ecff0b588a40ebc76e661974839`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`UpdateCampaignName`'s handler states the membership of this crate's configuration state gate in exclusive terms: "The model declares no `InvalidCampaignStateException` for this operation, unlike the other campaign updates, so the lifecycle state a campaign is at does not decide whether it can be renamed." Read at face value, "unlike the other campaign updates" says every OTHER campaign update declares that error and is therefore state-gated.

That is false for `UpdateCampaignChannelSubtypeConfig`, which is a campaign update (`POST /v2/campaigns/{id}/channel-subtype-config`), declares no `InvalidCampaignStateException` either, and says so in its own header in the file next door. The gate's only entry point states the membership correctly and names THREE such writers — `UpdateCampaignName`, `UpdateCampaignChannelSubtypeConfig` and `DeleteCampaignChannelSubtypeConfig` — and the test file that owns the membership rule groups the rename with both channel-subtype operations as "the ungated three". So the crate again holds two statements of one membership fact and they disagree, with the handler's copy the drifted one.

This is the SURVIVING copy of a claim already corrected once: the fixed issue `20261206T005052Z-connectcampaignsv2-updatecampaignchannelsubtypeconfig-maintainability` struck exactly this "`UpdateCampaignName`, the one update" wording out of `accepts_configuration_change`'s doc in `src/state.rs` ("there are three"), but the same exclusivity was left standing in `update_campaign_name.rs`'s own body comment, which that issue quoted no part of.

The hazard is the one that fix was written to prevent: a reader who takes this comment at face value concludes that `UpdateCampaignChannelSubtypeConfig` and `DeleteCampaignChannelSubtypeConfig` ARE state-gated and routes them through `configurable_campaign`, which would make them answer an `InvalidCampaignStateException` their own model does not declare. There is no wire divergence today — all three handlers resolve through `campaign_mut` and write in every state the store holds a campaign in, which `tests/all/configuration_state_gate_membership.rs` and `tests/all/campaign_configuration_is_one_rule.rs` pin — which is why this is LOW. The fix is doc-only: state the membership as the gate's entry point already does (the rename and both channel-subtype operations). No handler, no response and no existing assertion changes.

## Evidence

THE DRIFTED COPY — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/update_campaign_name.rs:189-191:

```
        // The model declares no `InvalidCampaignStateException` for this operation,
        // unlike the other campaign updates, so the lifecycle state a campaign is at
        // does not decide whether it can be renamed.
```

THE SIBLING CAMPAIGN UPDATE THAT FALSIFIES IT — src/ops/update_campaign_channel_subtype_config.rs:28-30 (its own header), followed by its resolve at :239, outside the gate:

```
//! The campaign's lifecycle state is not consulted: unlike the sibling configuration
//! updates (`UpdateCampaignCommunicationTime`, `UpdateCampaignCommunicationLimits`),
//! this operation models no `InvalidCampaignStateException`, so the update turns on the
```
```
        let Some(campaign) = store.campaign_mut(&region, &input.id) else {
```

THE GATE'S OWN ENUMERATION, WHICH STATES IT CORRECTLY — src/state.rs:4035-4042 (doc of `configurable_campaign`):

```
    /// A writer of the campaign whose own model declares NO
    /// `InvalidCampaignStateException` is not one of those operations and does not come
    /// through here: `UpdateCampaignName`, `UpdateCampaignChannelSubtypeConfig` and
    /// `DeleteCampaignChannelSubtypeConfig` each declare only `ConflictException` and
    /// `ResourceNotFoundException` beside the service-common errors, so each resolves its
    /// campaign with [`Self::campaign_mut`] and writes in every state the store holds one
    /// in. The model is what decides the membership of this list, not whether an
    /// operation's name reads like a configuration change.
```

THE MODEL — `smithy_query(query="operation", operation="UpdateCampaignName,UpdateCampaignChannelSubtypeConfig")` over the crate's smithy-model, mirrored in OPERATIONS.md:295 (`UpdateCampaignName`) and OPERATIONS.md:255 (`UpdateCampaignChannelSubtypeConfig`) — the two error lists are identical and neither carries `InvalidCampaignStateException`:

```
- **Errors:** `AccessDeniedException (HTTP 403)`, `ConflictException (HTTP 409)`, `InternalServerException (HTTP 500)`, `ResourceNotFoundException (HTTP 404)`, `ValidationException (HTTP 400)`
```

TEST COVERAGE THAT PINS THE CODE SIDE (so the fix is doc-only) — tests/all/configuration_state_gate_membership.rs:99-102, which states the membership the way the model has it:

```
/// The gated three are the configuration writers the store's enumeration names; the
/// ungated three are the writers of a campaign whose model declares no
/// `InvalidCampaignStateException` — the rename and both channel-subtype-config
/// operations.
```

with `UpdateCampaignName` driven as `declares_invalid_state: false` at :134-139, beside the two channel-subtype rows at :146 and :157; and tests/all/campaign_configuration_is_one_rule.rs:880-882, which says the same:

```
/// Every operation that writes a campaign's definition or its configuration: the eight
/// the configuration rule above covers, the rename, and the two channel-subtype-config
```

ALREADY-FIXED SIBLING, whose correction this copy escaped — `20261206T005052Z-connectcampaignsv2-updatecampaignchannelsubtypeconfig-maintainability`, "accepts_configuration_change's doc claims the state gate covers \"every campaign-configuration operation\" and names UpdateCampaignName as the sole exception": it corrected the `src/state.rs` copy ("`UpdateCampaignName` is not \"the one update\" it is not declared for; there are three") and quoted no line of `update_campaign_name.rs`.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/src/ops/update_campaign_name.rs:189-191: "The model declares no `InvalidCampaignStateException` for this operation, unlike the other campaign updates".
2. Run `smithy_query(query="operation", operation="UpdateCampaignName,UpdateCampaignChannelSubtypeConfig")` over the crate's smithy-model (or read OPERATIONS.md:255 and :295): both declare exactly `AccessDeniedException`, `ConflictException`, `InternalServerException`, `ResourceNotFoundException`, `ValidationException` — neither declares `InvalidCampaignStateException`, so the rename is not unlike the other campaign updates.
3. Read src/ops/update_campaign_channel_subtype_config.rs:28-30: that campaign update says of itself "this operation models no `InvalidCampaignStateException`", and resolves its campaign with `store.campaign_mut(..)` at :239 rather than through the gate.
4. Read src/state.rs:4035-4042: the gate's only entry point names THREE writers outside it — `UpdateCampaignName`, `UpdateCampaignChannelSubtypeConfig` and `DeleteCampaignChannelSubtypeConfig` — contradicting the exclusivity in step 1.
5. Read tests/all/configuration_state_gate_membership.rs:99-102 and :134-160: the suite that owns the membership rule calls the ungated set "the rename and both channel-subtype-config operations" and drives all three as `declares_invalid_state: false`.
6. Run `cargo test -p service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2 configuration_state_gate_membership campaign_configuration_is_one_rule`: both pass with the rename and the two channel-subtype operations writing in every state, confirming the comment is the drifted side and that correcting it changes no response and no test.
7. Read the fixed issue 20261206T005052Z-connectcampaignsv2-updatecampaignchannelsubtypeconfig-maintainability: it removed the identical "`UpdateCampaignName`, the one update" claim from `src/state.rs` and cites no line of `update_campaign_name.rs`, so this copy was never reached.
