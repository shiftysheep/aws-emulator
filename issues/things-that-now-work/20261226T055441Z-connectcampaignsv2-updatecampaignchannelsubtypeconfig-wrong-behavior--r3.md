Issue-Severity: LOW
Issue-Gap-Class: wrong-behavior
Issue-Finder-Service: com.amazonaws.connectcampaignsv2#AmazonConnectCampaignServiceV2
Issue-Commit: f83ec977bf1b29c9416295e2960aa783ff0c1d2c

# The "configures nothing" suite enumerates ChannelSubtypeConfig's members as four and names the shape as its source, omitting the `task` block the crate's own member table and the model both carry

_Filed: 2026-12-26T05:54:41Z_
_Operation: UpdateCampaignChannelSubtypeConfig | Class: wrong-behavior_

> _Note: this issue was identified against the code base at commit `f83ec977bf1b29c9416295e2960aa783ff0c1d2c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

`tests/all/campaign_config_configuring_nothing.rs` is the crate's suite for the one rule about an EMPTY `channelSubtypeConfig`: a config holding no channel block configures no channel at all, so every writer of the member (`CreateCampaign` and `UpdateCampaignChannelSubtypeConfig`) refuses it with HTTP 400 `ValidationException` carrying `CHANNEL_SUBTYPE_REQUIRED_MESSAGE`. Because the rule is about which members the structure HAS, the suite states that membership twice — in its module header and in the doc of the fixture that builds a config — and both statements name four members.

`ChannelSubtypeConfig` has FIVE. The model declares `telephony`, `sms`, `email`, `whatsApp` AND `task`, and the crate's own single statement of that membership says so: `channel_subtype_blocks!` is introduced as naming "the config members the whole of `ChannelSubtypeConfig`" and carries the row `Task => task as None`, from which `OptionalMembersOnly::holds_no_member` — "the one emptiness test every writer and the removal of a block decide by", and the exact predicate this suite exists to pin — is generated over all five blocks.

So the suite's two statements of the shape are false against the model and against `src/state.rs`, and the gap is not only in the prose: nothing in the file mentions `task` (`grep -n task tests/all/campaign_config_configuring_nothing.rs` matches nothing), every config it builds goes through `member_of`, which `panic!`s on anything outside `CHANNEL_SUBTYPE_VALUES`, and its row labelled "a channel subtype config configuring every channel" builds four of the five blocks. The consequence is that the one suite written to hold the emptiness test to its rule cannot observe the test losing a block: were `holds_no_member` to stop counting `task`, a config whose only block is `task` would be refused as "configuring no channel" by both writers of the member, and every row of this suite would still pass.

The fix is confined to this suite: correct the two sentences to name all five members of `ChannelSubtypeConfig` (noting, as `channel_subtype_blocks!` already does, that `task` has a block but no `ChannelSubtype` catalog value, so no reader reports it and no removal can name it), and either add the task block to the rows or say in the header that the rows are scoped to the catalog and that `tests/all/task_channel_subtype.rs` owns the task block. No handler, no response and no existing assertion changes.

NOT the fixed issue `20261129T084355Z-connectcampaignsv2-updatecampaignchannelsubtypeconfig-wrong-behavior--r2`: that one was about the HANDLER accepting a config configuring no channel at all (the refusal this suite now asserts), which is implemented and correct. This issue is about the suite's own enumeration of the structure's members being four of five. It is also not the fixed `20261224T105358Z-connectcampaignsv2-putoutboundrequestbatch-wrong-behavior--r3` (`attribute_keys_violation`'s "every such map" naming four of five, omitting the task block's) — the same `task` omission, but in `src/state.rs` and about Attributes-keyed maps, not about `ChannelSubtypeConfig`'s member list in this test file.

## Evidence

THE FALSE CLAIM (module header) — services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/campaign_config_configuring_nothing.rs:3-9:

```
//! A campaign configuration that configures NOTHING, end to end over the wire.
//!
//! Every member of `ChannelSubtypeConfig` (`telephony`, `sms`, `email`, `whatsApp`) and
//! of `CommunicationLimitsConfig` (`allChannelSubtypes`, `instanceLimitsHandling`) is
//! optional, and both members that carry them on `Campaign` are optional too, so a
//! request can carry a config holding no member at all. What each of the two members
//! does with one is its own rule, and both are under test here:
```

THE SAME CLAIM AGAIN, NAMING THE SHAPE AS ITS SOURCE — campaign_config_configuring_nothing.rs:46-59:

```
/// The `ChannelSubtypeConfig` member that carries the block of one `ChannelSubtype`
/// value.
///
/// Source: the `ChannelSubtypeConfig` shape, whose per-channel members are `telephony`,
/// `sms`, `email` and `whatsApp`.
fn member_of(channel_subtype: &str) -> &'static str {
    match channel_subtype {
        "EMAIL" => "email",
        "SMS" => "sms",
        "TELEPHONY" => "telephony",
        "WHATSAPP" => "whatsApp",
        other => panic!("{other} is not a ChannelSubtype value"),
    }
}
```

THE MODEL — `smithy_query(query="shape", shape="ChannelSubtypeConfig")` over services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/smithy-model/com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2.json:

```
"ChannelSubtypeConfig": {"type": "structure", "members": {
    "telephony": {"target": "TelephonyChannelSubtypeConfig"},
    "sms": {"target": "SmsChannelSubtypeConfig"},
    "email": {"target": "EmailChannelSubtypeConfig"},
    "whatsApp": {"target": "WhatsAppChannelSubtypeConfig"},
    "task": {"target": "TaskChannelSubtypeConfig"}}}
```

THE CRATE'S OWN STATEMENT OF THAT MEMBERSHIP, WHICH THE SUITE CONTRADICTS — src/state.rs:1714-1723:

```
// The catalog values are the model's own `ChannelSubtype` catalog
// (`CHANNEL_SUBTYPE_VALUES` in [`crate::ops::types`]), the union members the whole of
// `ChannelSubtypeParameters` and the config members the whole of `ChannelSubtypeConfig`.
channel_subtype_blocks! {
    Email => email as Some("EMAIL"),
    Sms => sms as Some("SMS"),
    Telephony => telephony as Some("TELEPHONY"),
    whatsApp => whats_app as Some("WHATSAPP"),
    Task => task as None,
}
```

and the predicate this suite exists to pin, generated over all five of those rows — src/state.rs:1632-1638:

```
        impl OptionalMembersOnly for ChannelSubtypeConfig {
            /// Every member of `ChannelSubtypeConfig` is a channel block, and the model
            /// marks none of them `@required`, so a config holding no block is
            /// configured for no channel.
            fn holds_no_member(&self) -> bool {
                $(self.$block.is_none())&&+
            }
        }
```

which is what the writers the suite drives refuse by — src/state.rs:558-564 and src/ops/update_campaign_channel_subtype_config.rs:205-217:

```
pub fn channel_subtype_config_violation(
    config: Option<&ChannelSubtypeConfig>,
) -> Option<&'static str> {
    config
        .is_some_and(|config| config.holds_no_member())
        .then_some(CHANNEL_SUBTYPE_REQUIRED_MESSAGE)
}
```
```
        if let Some(message) =
            crate::state::channel_subtype_config_violation(Some(&input.channel_subtype_config))
        {
            return Err(
                UpdateCampaignChannelSubtypeConfigErrorModeled::ValidationException(
```

THE ROWS, which never reach the fifth block — campaign_config_configuring_nothing.rs:99-107 (the only config builder) and :294-298 (the row labelled "every channel"):

```
/// A `channelSubtypeConfig` configuring each channel in `channels` — and, for an empty
/// `channels`, the config that configures no channel at all.
fn subtype_config(channels: &[&str]) -> Value {
    let mut config = json!({});
    for channel in channels {
        config[member_of(channel)] = block(channel);
    }
    config
}
```
```
        (
            "a channel subtype config configuring every channel".to_string(),
            channel_subtype_member("EMAIL"),
            subtype_config(CHANNEL_SUBTYPE_VALUES),
        ),
```

TEST COVERAGE SURVEYED (why this is doc/row-scope only and LOW): the task block's own behaviour IS pinned elsewhere — tests/all/task_channel_subtype.rs:11-13 owns "a config holding the `task` block alone configures a channel, is stored, and is read back by `DescribeCampaign`" — so no wire behaviour diverges today. What is missing is in THIS suite: `grep -n 'task' tests/all/campaign_config_configuring_nothing.rs` matches nothing, so the suite that owns the emptiness rule for `channelSubtypeConfig` has no row whose config holds the `task` block, and none holding all five blocks.

## Steps to Reproduce

1. Read services/service-com-amazonaws-connectcampaignsv2-amazonconnectcampaignservicev2/tests/all/campaign_config_configuring_nothing.rs:5 — "Every member of `ChannelSubtypeConfig` (`telephony`, `sms`, `email`, `whatsApp`) ... is optional" — and :49-50, "Source: the `ChannelSubtypeConfig` shape, whose per-channel members are `telephony`, `sms`, `email` and `whatsApp`".
2. Run `smithy_query(query="shape", shape="ChannelSubtypeConfig")` over the crate's smithy-model: the structure has five members — `telephony`, `sms`, `email`, `whatsApp` and `task`.
3. Read src/state.rs:1714-1723: the crate's one statement of that membership says the table's config members are "the whole of `ChannelSubtypeConfig`" and carries a fifth row, `Task => task as None`.
4. Read src/state.rs:1632-1638 and :558-564: `holds_no_member` — the emptiness test this suite exists to pin — is generated over all five rows, and `channel_subtype_config_violation` is what `src/ops/update_campaign_channel_subtype_config.rs:205-217` and `src/ops/create_campaign.rs:228-236` refuse an empty config by.
5. Run `grep -n 'task' tests/all/campaign_config_configuring_nothing.rs`: no match — no row of the suite builds or asserts the `task` block.
6. Read campaign_config_configuring_nothing.rs:99-107 and :294-298: every config is built by `subtype_config`, which indexes `member_of` (panicking outside `CHANNEL_SUBTYPE_VALUES`), so the row labelled "a channel subtype config configuring every channel" carries four of the structure's five blocks.
7. Read tests/all/task_channel_subtype.rs:11-13: the task block's own storage and read-back is owned there, confirming no wire behaviour diverges and that the correction is confined to this suite's header, its `member_of` doc and its row set.
