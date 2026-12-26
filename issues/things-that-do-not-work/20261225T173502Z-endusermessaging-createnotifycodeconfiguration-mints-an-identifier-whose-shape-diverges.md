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
Issue-Commit: 0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7

# endusermessaging CreateNotifyCodeConfiguration mints an identifier whose shape diverges from AWS

> _Note: this issue was identified against the code base at commit `0abba6cd2e86d8f3b9f5cf06b92835c41ae1f1f7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateNotifyCodeConfiguration

## Description
CreateNotifyCodeConfiguration answers HTTP 200 with a well-formed body, but the system-generated identifier it reports for the new configuration — and the ARN that is rendered from that identifier — do not have the shape the recorded AWS response carries. The replay harness does not assert the recorded identifier literally (it is a per-run value); it asserts the value's SHAPE, and the emulator's minted value fails that shape assertion on every CreateNotifyCodeConfiguration step in the corpus. Note that the sibling resource's minted ids (CreateBrandProfile's `bp-` identifiers, minted by exactly the same `minted_id` helper) replay clean in the same corpus, so the defect is specific to how the notify-code-configuration identifier is formed, not to the emulator's id-minting machinery in general.

Two divergence clusters were reported and BOTH must be closed; they share one root cause.

Cause 1 of 2 — fixture `endusermessaging-notify-code-configuration-channels-and-tags`, step `task#1` (same cluster also covers `endusermessaging-notify-code-configuration-validation-and-idempotency` step `task#2`, the idempotent repeat of a create): both `$.notifyCodeConfiguration.notifyCodeConfigurationId` and `$.notifyCodeConfiguration.notifyCodeConfigurationArn` diverge.
  AWS: Smithy model `com.amazonaws.endusermessaging#NotifyCodeConfiguration$notifyCodeConfigurationId` targets `NotifyCodeConfigurationId` — a string with `@length(min 1, max 64)` and `@pattern ^[A-Za-z0-9_-]+$`, documented as "The unique identifier of a notify code configuration. This is the bare ID, not an ARN. Treat identifiers as opaque values and don't assume a length or format." `notifyCodeConfigurationArn` targets `AmazonResourceName` (`@length(20..256)`, `@pattern ^arn:[A-Za-z0-9_:/-]+$`) and the model's `aws.api#arn` resource template for the resource is `notify-code-configuration/{notifyCodeConfigurationId}` under `arnNamespace` `end-user-messaging`. The model states no concrete body format for this identifier (unlike `BrandProfileIdOrArn`, whose documentation does give the `bp-abc12345678901234` form), so for the identifier's actual written form this is recorded behavior only: the recording's identifier is what the harness's shape assertion for this member was derived from, and the emulator's value is not of that shape. Status (200) and body structure are otherwise correct — only these two string members diverge.
  Emulator: mints `"ncc"` + `'-'` + 17 characters drawn uniformly from the lowercase hex alphabet `0123456789abcdef`, e.g. the replayed `ncc-ad7a81493e3881be3`, and renders the ARN as `arn:<partition>:end-user-messaging:<region>:<account>:notify-code-configuration/<that id>`. The replay reports `value_mismatch (expected '<shaped-not-asserted>', got 'ncc-ad7a81493e3881be3')` for the id and the corresponding mismatch for the ARN that embeds it. (Hypothesis: because the ARN is a pure function of the identifier, the ARN cluster is collateral — fixing the identifier's form fixes the ARN in the same step; the one fixture that reports only the identifier asserts fewer members.)
  Why: a client that persists, logs, matches or round-trips the identifier (or the ARN built from it, e.g. through TagResource/ListTagsForResource, which take `resourceArn`) sees identifiers that do not look like the ones AWS issues. Test fixtures, regex-based assertions and anything that recognises this resource from its identifier shape pass against AWS and fail against the emulator, or vice versa — the exact class of mismatch this resource's identifiers are supposed to be indistinguishable in.
  Fix: the identifier minting for this resource — `ComAmazonawsEndusermessagingEndusermessagingState::mint_notify_code_configuration_id` and the `minted_id` / `MINTED_ID_BODY_LENGTH` / `NOTIFY_CODE_CONFIGURATION_ID_PREFIX` constants it draws on — plus the ARN rendering in `notify_code_configuration_arn`, which must keep embedding whatever identifier is minted. The acceptance gate `is_notify_code_configuration_id` / `notify_code_configuration_id_of` must be kept in step with the minted form so GET/UPDATE/DELETE and `SendNotifyCodeVerification` keep accepting both the bare id and the ARN.
  Traces: endusermessaging-notify-code-configuration-channels-and-tags#task#1; endusermessaging-notify-code-configuration-validation-and-idempotency#task#2.

Cause 2 of 2 — fixture `endusermessaging-notify-code-configuration-lifecycle`, step `task#1`: `$.notifyCodeConfiguration.notifyCodeConfigurationId` diverges on its own (`value_mismatch (expected '<shaped-not-asserted>', got 'ncc-4589cbe2ed7daa2a0')`).
  AWS: as above — `NotifyCodeConfigurationId`, `@length(1..64)`, `@pattern ^[A-Za-z0-9_-]+$`, opaque, with the written form taken from the recording (recorded behavior only).
  Emulator: the same mint, here `ncc-4589cbe2ed7daa2a0`; the later lifecycle steps (get/update/delete on that identifier) replay clean, so the identifier is used consistently inside the emulator — only its FORM is wrong.
  Why: same as above; in a create→get→update→delete flow the wrongly shaped identifier is the value the client carries through every later call.
  Fix: same component as Cause 1 — one change to the minting rule closes both clusters, but both must be re-replayed.
  Traces: endusermessaging-notify-code-configuration-lifecycle#task#1.

No open issue covers this: the only other open endusermessaging issue is "endusermessaging CreateBrandProfile attributesCreated undercounts the service default attribute template", which is about a different operation and a different member.

## Evidence
Replay of trace set simparity-wire-aws-v1 (113 steps, 108 passed, 5 mismatched, score 95.6%); both reported divergence clusters are CreateNotifyCodeConfiguration, verdict `mismatch`, expected status 200 / actual status 200, neither carrying a `stub_path` or an `owned_by` owner.

Cluster 1 — divergence_key `service=endusermessaging|CreateNotifyCodeConfiguration|status=200->200|keys=$.notifyCodeConfiguration.notifyCodeConfigurationArn,$.notifyCodeConfiguration.notifyCodeConfigurationId`, fixture `endusermessaging-notify-code-configuration-channels-and-tags` step `task#1`, affected_count 2 (also `endusermessaging-notify-code-configuration-validation-and-idempotency#task#2`):
  $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-ad7a81493e3881be3')
  $.notifyCodeConfiguration.notifyCodeConfigurationArn: value_mismatch (expected '<shaped-not-asserted>', got 'arn:aws:end-user-messaging:us-west-2:000000000000:notify-code-configuration/ncc-ad7a81493e3881be3')

Cluster 2 — divergence_key `service=endusermessaging|CreateNotifyCodeConfiguration|status=200->200|keys=$.notifyCodeConfiguration.notifyCodeConfigurationId`, fixture `endusermessaging-notify-code-configuration-lifecycle` step `task#1`, affected_count 1:
  $.notifyCodeConfiguration.notifyCodeConfigurationId: value_mismatch (expected '<shaped-not-asserted>', got 'ncc-4589cbe2ed7daa2a0')

Expected (AWS): a 200 whose `notifyCodeConfiguration.notifyCodeConfigurationId` is an identifier of the form AWS issues for this resource (within `@length(1..64)` and `^[A-Za-z0-9_-]+$`), with `notifyCodeConfigurationArn` = `arn:<partition>:end-user-messaging:<region>:<account>:notify-code-configuration/<that same identifier>`.
Actual (emulator): a 200 whose identifier is `ncc-` followed by 17 lowercase-hex characters, failing the shape the recorded response asserts; the ARN embeds that same identifier.

Source of the emulator behavior (citations, not values to copy): services/service-com-amazonaws-endusermessaging-endusermessaging/src/ops/create_notify_code_configuration.rs:251 (`store.mint_notify_code_configuration_id()`) and :254 (`notify_code_configuration_arn(&region, &id)`); services/service-com-amazonaws-endusermessaging-endusermessaging/src/state.rs:89 (`MINTED_ID_DIGITS = b"0123456789abcdef"`), :96 (`MINTED_ID_BODY_LENGTH = BRAND_PROFILE_ID_BODY_LENGTH` = 17, state.rs:80), :109-117 (`minted_id`), :298-305 (`mint_notify_code_configuration_id`), :611-617 (`notify_code_configuration_arn`), :783-796 (`notify_code_configuration_view`); services/service-com-amazonaws-endusermessaging-endusermessaging/src/state/notify_code_configuration_ids.rs:19 (prefix `"ncc"`) and :42-53 (the acceptance gate that must stay in step). Note state.rs:92-96 justifies the 17-character body from the brand-profile example rather than from this resource's own recorded form.

## Steps to Reproduce
1. Boot the emulator from this checkout (cargo run -p aws-emulator-router) and point a client at it.
2. POST /v1/notify-code-configurations (CreateNotifyCodeConfiguration) with a valid `notifyCodeConfigurationName`, e.g. together with `channelParameters`/`tags` as fixture `endusermessaging-notify-code-configuration-channels-and-tags` step `task#1` does, or bare as `endusermessaging-notify-code-configuration-lifecycle` step `task#1` does.
3. Read `notifyCodeConfiguration.notifyCodeConfigurationId` and `notifyCodeConfiguration.notifyCodeConfigurationArn` off the 200 response: the id comes back as `ncc-` + 17 lowercase-hex characters and the ARN as `...:notify-code-configuration/<that id>`, which is not the identifier shape the recorded AWS response carries.
4. Equivalently, replay the corpus: fixture `endusermessaging-notify-code-configuration-channels-and-tags` step `task#1`, fixture `endusermessaging-notify-code-configuration-validation-and-idempotency` step `task#2`, and fixture `endusermessaging-notify-code-configuration-lifecycle` step `task#1` each report `value_mismatch` on those members while every other step of those fixtures passes.
