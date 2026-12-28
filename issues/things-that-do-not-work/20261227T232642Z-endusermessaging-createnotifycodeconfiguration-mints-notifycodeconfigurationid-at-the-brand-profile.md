Issue-Source: trace-sweep-divergence
Issue-Trace: endusermessaging-notify-code-configuration-channels-and-tags
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: endusermessaging-notify-code-configuration-channels-and-tags endusermessaging-notify-code-configuration-validation-and-idempotency endusermessaging-notify-code-configuration-lifecycle
Issue-Shape-Id: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Key: endusermessaging|CreateNotifyCodeConfiguration|2xx->2xx|$.notifyCodeConfiguration.notifyCodeConfigurationArn
Issue-Key: endusermessaging|CreateNotifyCodeConfiguration|2xx->2xx|$.notifyCodeConfiguration.notifyCodeConfigurationId
Issue-Finder-Service: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Trace-Services: com.amazonaws.endusermessaging#EndUserMessaging
Issue-Commit: 2913ee797aaf6616de498cc5a937470cd758ca45

# endusermessaging CreateNotifyCodeConfiguration mints notifyCodeConfigurationId at the brand-profile identifier shape

> _Note: this issue was identified against the code base at commit `2913ee797aaf6616de498cc5a937470cd758ca45`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNotifyCodeConfiguration

## Description
1 net-new root cause, reported by the replay as TWO separate divergence clusters that a fixer must BOTH re-replay (they differ only in which members of the same response the corpus asserts the shape of): cluster A endusermessaging-notify-code-configuration-channels-and-tags#task#1 ($.notifyCodeConfiguration.notifyCodeConfigurationId AND $.notifyCodeConfiguration.notifyCodeConfigurationArn, 2 affected steps) and cluster B endusermessaging-notify-code-configuration-lifecycle#task#1 ($.notifyCodeConfiguration.notifyCodeConfigurationId). The replay report marks neither cluster stub-blocked nor owned by an open issue; the one open endusermessaging issue (20261117T042000Z-endusermessaging-createbrandprofile-attributescreated-undercounts-the-service-default-attribute.md) is about CreateBrandProfile's attributesCreated and does not cover this.

Cause 1 of 1 (clusters A and B): the notifyCodeConfigurationId CreateNotifyCodeConfiguration mints is not of the shape AWS mints identifiers of this resource in; the notifyCodeConfigurationArn is built from that id, so it diverges with it.
AWS: Smithy (com.amazonaws.endusermessaging#EndUserMessaging, restJson1): CreateNotifyCodeConfiguration POST /v1/notify-code-configurations -> 200, output member notifyCodeConfiguration (@required) targets NotifyCodeConfiguration, whose notifyCodeConfigurationId (@required) targets NotifyCodeConfigurationId @length(1..64) @pattern(^[A-Za-z0-9_-]+$) documented 'The unique identifier of a notify code configuration. This is the bare ID, not an ARN. Treat identifiers as opaque values and don't assume a length or format.', and whose notifyCodeConfigurationArn (@required) targets AmazonResourceName @length(20..256) @pattern(^arn:[A-Za-z0-9_:/-]+$); the resource's aws.api#arn template is 'notify-code-configuration/{notifyCodeConfigurationId}' (regional, account-qualified), which the emulator's ARN rendering already matches. The model therefore states no literal id format, so for the shape itself: recorded behavior only. The corpus does NOT assert the recorded id literally - it is a per-run value and carries the expectation '<shaped-not-asserted>' - it asserts the SHAPE of the minted value (its prefix, character class and width). Every recorded CreateNotifyCodeConfiguration response fails that shape assertion against the emulator, while the sibling resource's per-run brandProfileId/brandProfileArn pass it in every brand-profile fixture, so this is a divergence in the FORM of the minted identifier and not merely a per-run value difference: the requirement is that a minted notifyCodeConfigurationId be of the form AWS mints identifiers of THIS resource in, not that it equal any recorded value.
Emulator: 200 with notifyCodeConfiguration.notifyCodeConfigurationId = 'ncc-' + 17 lowercase hexadecimal characters (e.g. the replay's 'ncc-75fd8036e6f6f9db1', 'ncc-be4ae605aa64d96fc'), and notifyCodeConfigurationArn = that id appended to 'arn:<partition>:end-user-messaging:<region>:<account>:notify-code-configuration/'. The shape is hardwired: services/service-com-amazonaws-endusermessaging-endusermessaging/src/state.rs:89 draws every minted body from MINTED_ID_DIGITS = "0123456789abcdef" and state.rs:96 sets MINTED_ID_BODY_LENGTH = BRAND_PROFILE_ID_BODY_LENGTH (17), i.e. the BRAND-PROFILE identifier width is reused for every resource this service mints; mint_notify_code_configuration_id (state.rs:298-305) just calls minted_id("ncc"), so every notify code configuration gets a brand-profile-shaped token. Hypothesis (not stated by the model or the recording): the width and/or character class AWS uses for this resource differs from the brand-profile one the emulator reuses, which is why the bp- ids pass the same shape assertion and the ncc- ids do not.
Why: the id and the ARN are both @required members of the create response and are the only handles a caller has on the new configuration - they are what it stores, logs, embeds in an IAM resource policy or a CloudFormation/Terraform state, passes back on GetNotifyCodeConfiguration / UpdateNotifyCodeConfiguration / DeleteNotifyCodeConfiguration / SendNotifyCodeVerification, and what any client-side validation of an identifier column or ARN parser is written against. A client whose fixtures, regexes, or stored identifiers were produced against AWS sees tokens of a different shape here, so identifier round-trips that work against AWS fail against the emulator (and vice versa) even though the create answered 200.
Fix: the notify-code-configuration identifier minting in this service's state - mint_notify_code_configuration_id and the shared minted_id helper in services/service-com-amazonaws-endusermessaging-endusermessaging/src/state.rs, together with the per-resource width/character-class constants MINTED_ID_BODY_LENGTH / MINTED_ID_DIGITS - must mint this resource's ids at the shape AWS mints them at rather than inheriting the brand-profile width, and notify_code_configuration_arn must keep deriving the ARN from whatever id is minted (it already does), so the ARN follows the id by construction. The acceptor in src/state/notify_code_configuration_ids.rs must keep admitting the new form.
Traces: endusermessaging-notify-code-configuration-channels-and-tags#task#1 (cluster A, with endusermessaging-notify-code-configuration-validation-and-idempotency#task#2) and endusermessaging-notify-code-configuration-lifecycle#task#1 (cluster B). Both clusters close only when both re-replay clean.

## Evidence
Replayed the simparity-wire-aws-v1 corpus against the emulator built from this checkout (emulator_up=true, 113 steps, 108 passed, score 95.6%).

Cluster A - endusermessaging-notify-code-configuration-channels-and-tags#task#1, CreateNotifyCodeConfiguration, expected 200 / actual 200, 2 affected steps (also endusermessaging-notify-code-configuration-validation-and-idempotency#task#2):
  $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-75fd8036e6f6f9db1')
  $.notifyCodeConfiguration.notifyCodeConfigurationArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:end-user-messaging:us-west-2:000000000000:notify-code-configuration/ncc-75fd8036e6f6f9db1')

Cluster B - endusermessaging-notify-code-configuration-lifecycle#task#1, CreateNotifyCodeConfiguration, expected 200 / actual 200, 1 affected step:
  $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-be4ae605aa64d96fc')

expected: notifyCodeConfigurationId is a system-generated token of the form AWS mints notify-code-configuration identifiers in (the corpus asserts that form, not the recorded literal - '<shaped-not-asserted>' is the corpus marking the value as per-run and unasserted), and notifyCodeConfigurationArn is 'arn:<partition>:end-user-messaging:<region>:<account>:notify-code-configuration/<that id>' per the resource's aws.api#arn template.
actual:  notifyCodeConfigurationId is always 'ncc-' + 17 lowercase hex characters - the brand-profile identifier width (BRAND_PROFILE_ID_BODY_LENGTH = 17) reused via MINTED_ID_BODY_LENGTH - and the ARN carries that same token.

The specific id strings above, the region 'us-west-2' and the account '000000000000' in the ARN are per-run/environment values and are NOT the requirement; the requirement is the FORM of the minted identifier. That this is a form divergence rather than per-run noise is shown by the corpus itself: the same shape assertion over the sibling resource's equally per-run brandProfileId/brandProfileArn ('bp-' + 17 hex, same minted_id helper) passes in all five brand-profile fixtures, while every notify-code-configuration create fails it.

## Steps to Reproduce
1. POST /v1/notify-code-configurations with {"notifyCodeConfigurationName": "<any name matching ^[A-Za-z0-9_ -]*[A-Za-z0-9_-][A-Za-z0-9_ -]*$"} (CreateNotifyCodeConfiguration), optionally with codeConfigurationParameters/channelParameters/tags/clientToken.
2. Read notifyCodeConfiguration.notifyCodeConfigurationId from the 200 response: the emulator always returns 'ncc-' + 17 lowercase hexadecimal characters, i.e. the brand-profile identifier shape, not the shape AWS mints this resource's identifiers in.
3. Read notifyCodeConfiguration.notifyCodeConfigurationArn: it is the same token appended to 'arn:<partition>:end-user-messaging:<region>:<account>:notify-code-configuration/', so it inherits the wrong identifier shape.
4. Compare with a brandProfileId from POST /v1/brand-profiles in the same run: it is 'bp-' + 17 lowercase hex from the same minted_id helper and passes the corpus's shape assertion, which isolates the divergence to this resource's identifier form.
Replay: fixture endusermessaging-notify-code-configuration-channels-and-tags step task#1 (cluster A, also endusermessaging-notify-code-configuration-validation-and-idempotency#task#2) AND fixture endusermessaging-notify-code-configuration-lifecycle step task#1 (cluster B) - both must be re-replayed to confirm a fix.
