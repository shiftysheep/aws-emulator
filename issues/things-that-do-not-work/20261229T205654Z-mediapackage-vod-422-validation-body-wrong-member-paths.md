Issue-Source: trace-sweep-divergence
Issue-Trace: mediapackage-vod-cmaf-speke-preset-audio-enum
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediapackage-vod-cmaf-speke-preset-audio-enum mediapackage-vod-dash-period-triggers-value-outside-enum-rejected mediapackage-vod-dash-profile-enum mediapackage-vod-hls-stream-order-enum mediapackage-vod-mss-stream-order-enum
Issue-Shape-Id: com.amazonaws.mediapackagevod#MediaPackageVod
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|4xx->4xx|$.errors.cmafPackage.Encryption.SpekeKeyProvider.EncryptionContractConfiguration.PresetSpeke20Audio
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|4xx->4xx|$.message
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|4xx->4xx|$.errors.dashPackage.PeriodTriggers
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|4xx->4xx|$.errors.dashPackage.DashManifests[*].Profile
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|4xx->4xx|$.errors.hlsPackage.HlsManifests[*].StreamSelection.StreamOrder
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|4xx->4xx|$.errors.mssPackage.MssManifests[*].StreamSelection.StreamOrder
Issue-Finder-Service: com.amazonaws.mediapackagevod#MediaPackageVod
Issue-Trace-Services: com.amazonaws.mediapackagevod#MediaPackageVod
Issue-Commit: 33b9e6974ec82f90afa3dcfbeeccaa36591ff688

# MediaPackage VOD 422 validation body: wrong member paths, wrong enum wording, no errors object

> _Note: this issue was identified against the code base at commit `33b9e6974ec82f90afa3dcfbeeccaa36591ff688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePackagingConfiguration

## Description
Five net-new causes on the MediaPackage VOD (restJson1, sdkId "MediaPackage Vod") control plane, all on CreatePackagingConfiguration input validation. Every one of them rejects the bad request with the CORRECT status (HTTP 422, UnprocessableEntityException) but serializes a 422 body that diverges from AWS in the same two ways: (a) the member path inside $.message is rendered in the emulator's internal deserializer vocabulary (`...dash_manifests.1.member.profile`, a 1-based dotted path with a synthetic `member` segment) instead of AWS's `...dash_manifests[0].profile` (a 0-based bracket index on the list member itself), and (b) the enum clause is worded `must be one of A, B, C` with the allowed values bare and re-sorted alphabetically instead of AWS's `must be in ['A', 'B', 'C']` with the values quoted and in the order the model declares them. In addition every recorded 422 body carries a top-level `errors` object keyed by the offending member's request path, and the emulator's body has no `errors` member at all. A fixer MUST close all five causes below before submitting.

=== Cause 1 of 5: CmafPackage SPEKE EncryptionContractConfiguration.PresetSpeke20Audio — missing-member clause dropped, enum clause mis-worded, errors object absent ===
AWS: Smithy (services/service-com-amazonaws-mediapackagevod-mediapackagevod/smithy-model/com-amazonaws-mediapackagevod-mediapackagevod.json): CreatePackagingConfiguration POST /packaging_configurations, input CreatePackagingConfigurationRequest {CmafPackage @jsonName("cmafPackage") -> CmafPackage, ...}; CmafPackage.Encryption -> CmafEncryption -> SpekeKeyProvider.EncryptionContractConfiguration -> EncryptionContractConfiguration {PresetSpeke20Audio @jsonName("presetSpeke20Audio") @required -> PresetSpeke20Audio, PresetSpeke20Video @required}; enum PresetSpeke20Audio values ['PRESET-AUDIO-1','PRESET-AUDIO-2','PRESET-AUDIO-3','SHARED','UNENCRYPTED']; modeled error UnprocessableEntityException @httpError(422) {Message @jsonName("message")}. Recorded behavior: HTTP 422 whose body reports BOTH violations for the same member, comma-joined in one message — the required-member violation first and then the enum violation: `<path> is missing, <path> must be in ['SHARED', 'UNENCRYPTED', 'PRESET-AUDIO-1', 'PRESET-AUDIO-2', 'PRESET-AUDIO-3']`, where the fixed text is ` is missing, `, ` must be in [` ... `]` and the quoted, comma-separated value list, and the variable part is the member path taken from the request (here the snake_case path cmaf_package.encryption.speke_key_provider.encryption_contract_configuration.preset_speke20_audio). The body also carries `errors.cmafPackage.Encryption.SpekeKeyProvider.EncryptionContractConfiguration.PresetSpeke20Audio`.
Emulator: HTTP 422 (status matches) with $.message = 'cmaf_package.encryption.speke_key_provider.encryption_contract_configuration.preset_speke20_audio must be one of PRESET-AUDIO-1, PRESET-AUDIO-2, PRESET-AUDIO-3, SHARED, UNENCRYPTED' — the `is missing` clause is dropped entirely, the enum clause uses `must be one of` with unquoted values re-sorted alphabetically instead of `must be in ['...']` in model order, and the `errors` object is not serialized (`$.errors.cmafPackage.Encryption.SpekeKeyProvider.EncryptionContractConfiguration.PresetSpeke20Audio: missing`).
Why: a client that parses the 422 to tell the user WHICH field it got wrong loses the information. The absent `errors` object means any consumer keyed on it (console forms, IaC providers that map field errors back to template properties) finds nothing to attach the error to, and the one clause that says the required member was absent — as opposed to merely out of range — is gone, so an operator who omitted presetSpeke20Audio is told the value is wrong rather than missing.
Fix: the request-validation / error-rendering component of CreatePackagingConfiguration in the mediapackagevod service crate — the shared code that turns a deserializer constraint violation into the UnprocessableEntityException body. It must (1) emit both the required-member and the enum violation for the same member, comma-joined in that order, (2) render enum violations as `must be in ['V1', 'V2', ...]` with the model's declaration order, and (3) populate the `errors` object keyed by the member's request path. The status 422 is already correct and must not change.
Traces: fixture mediapackage-vod-cmaf-speke-preset-audio-enum step task#2 (CreatePackagingConfiguration), verdict mismatch, 422 -> 422; same cluster also covers task#3.

=== Cause 2 of 5: DashPackage.PeriodTriggers list element outside the enum ===
AWS: Smithy: DashPackage.PeriodTriggers @jsonName("periodTriggers") -> __listOf__PeriodTriggersElement, enum __PeriodTriggersElement values ['ADS']. Recorded behavior: HTTP 422 with $.message = `dash_package.period_triggers must be in ['ADS']` — the path names the list MEMBER as `dash_package.period_triggers` and the clause is `must be in ['ADS']`; the body carries `errors.dashPackage.PeriodTriggers`.
Emulator: HTTP 422 with $.message = 'dash_package.period_triggers.1.member must be one of ADS' — a 1-based index plus a synthetic `.member` segment appended to the path, and the `must be one of` wording; `$.errors.dashPackage.PeriodTriggers` is absent.
Why: the path in the message does not correspond to anything in the request the client sent (there is no `1.member` key in the JSON), so a client cannot map the error back to the field it submitted, and nothing is keyed under `errors`.
Fix: same validation/error-rendering component; list-element violations must be reported on the list member's own path with AWS's bracket/zero-based convention, never with the deserializer's internal `.N.member` suffix.
Traces: fixture mediapackage-vod-dash-period-triggers-value-outside-enum-rejected step task#2 (CreatePackagingConfiguration), verdict mismatch, 422 -> 422.

=== Cause 3 of 5: DashManifest.Profile outside the enum ===
AWS: Smithy: DashPackage.DashManifests @required -> __listOfDashManifest; DashManifest.Profile @jsonName("profile") -> enum Profile values ['NONE','HBBTV_1_5']. Recorded behavior: HTTP 422 with $.message = `dash_package.dash_manifests[0].profile must be in ['NONE', 'HBBTV_1_5']` — bracketed 0-based index on the list element, quoted values in model order (NONE before HBBTV_1_5); body carries `errors.dashPackage.DashManifests[0].Profile`.
Emulator: HTTP 422 with $.message = 'dash_package.dash_manifests.1.member.profile must be one of NONE, HBBTV_1_5' and no `errors` object.
Why: same as cause 2 — the indexed path is unresolvable against the submitted document and the field-level error map is missing, so clients cannot attribute the failure to dashManifests[0].profile.
Fix: same component; the index rendering is the shared defect.
Traces: fixture mediapackage-vod-dash-profile-enum step task#2 (CreatePackagingConfiguration), verdict mismatch, 422 -> 422; same cluster also covers task#3.

=== Cause 4 of 5: HlsManifest.StreamSelection.StreamOrder outside the enum ===
AWS: Smithy: HlsPackage.HlsManifests @required -> __listOfHlsManifest; HlsManifest.StreamSelection -> StreamSelection.StreamOrder @jsonName("streamOrder") -> enum StreamOrder values ['ORIGINAL','VIDEO_BITRATE_ASCENDING','VIDEO_BITRATE_DESCENDING']. Recorded behavior: HTTP 422 with $.message = `hls_package.hls_manifests[0].stream_selection.stream_order must be in ['ORIGINAL', 'VIDEO_BITRATE_ASCENDING', 'VIDEO_BITRATE_DESCENDING']`; body carries `errors.hlsPackage.HlsManifests[0].StreamSelection.StreamOrder`.
Emulator: HTTP 422 with $.message = 'hls_package.hls_manifests.1.member.stream_selection.stream_order must be one of ORIGINAL, VIDEO_BITRATE_ASCENDING, VIDEO_BITRATE_DESCENDING' and no `errors` object.
Why: same as causes 2 and 3, now on a nested structure inside a list element.
Fix: same component.
Traces: fixture mediapackage-vod-hls-stream-order-enum step task#2 (CreatePackagingConfiguration), verdict mismatch, 422 -> 422; same cluster also covers task#3.

=== Cause 5 of 5: MssManifest.StreamSelection.StreamOrder outside the enum ===
AWS: Smithy: MssPackage.MssManifests @required -> __listOfMssManifest; MssManifest.StreamSelection -> StreamSelection.StreamOrder -> enum StreamOrder as above. Recorded behavior: HTTP 422 with $.message = `mss_package.mss_manifests[0].stream_selection.stream_order must be in ['ORIGINAL', 'VIDEO_BITRATE_ASCENDING', 'VIDEO_BITRATE_DESCENDING']`; body carries `errors.mssPackage.MssManifests[0].StreamSelection.StreamOrder`.
Emulator: HTTP 422 with $.message = 'mss_package.mss_manifests.1.member.stream_selection.stream_order must be one of ORIGINAL, VIDEO_BITRATE_ASCENDING, VIDEO_BITRATE_DESCENDING' and no `errors` object.
Why: same as above.
Fix: same component; fixing the path renderer and the enum clause wording once in the shared validation layer closes all five causes, but all five fixtures must pass.
Traces: fixture mediapackage-vod-mss-stream-order-enum step task#2 (CreatePackagingConfiguration), verdict mismatch, 422 -> 422; same cluster also covers task#3.

Related open issues, none a duplicate: "MediaPackage VOD responses drop required fields: filtered ListAssets body and empty-204 Content-Length" (20261029T174428Z) and "DeletePackagingGroup empty 204 response omits the Content-Length: 0 framing header" (20261025T172535Z) concern success-path serialization (ListAssets filtering, Content-Length framing); neither touches CreatePackagingConfiguration validation bodies. "MediaPackage VOD: egress manifest URL serves nothing, CreatePackagingGroup is not authorization-gated, and DeleteAsset answers the wrong success status" (20261022T132356Z) is behavioral and about other operations.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the booted emulator (emulator_up true, bootstrap_signal false, /__admin/health 200, data listener :39111 accepting): 129 steps total, 110 passed, 19 mismatched, 0 errored, 0 blocked, score 85.3%, divergence_count 13. All 13 divergences belong to mediapackage-vod, which is bootstrapped. No cluster in this issue carries a stub_path or an owned_by.

Cause 1 — fixture mediapackage-vod-cmaf-speke-preset-audio-enum, step task#2, operation CreatePackagingConfiguration, verdict mismatch, affected_count 2 (also task#3)
  divergence_key: service=mediapackage-vod|CreatePackagingConfiguration|status=422->422|keys=$.errors.cmafPackage.Encryption.SpekeKeyProvider.EncryptionContractConfiguration.PresetSpeke20Audio,$.message
  expected: 422, $.message "cmaf_package.encryption.speke_key_provider.encryption_contract_configuration.preset_speke20_audio is missing, cmaf_package.encryption.speke_key_provider.encryption_contract_configuration.preset_speke20_audio must be in ['SHARED', 'UNENCRYPTED', 'PRESET-AUDIO-1', 'PRESET-AUDIO-2', 'PRESET-AUDIO-3']", plus $.errors.cmafPackage.Encryption.SpekeKeyProvider.EncryptionContractConfiguration.PresetSpeke20Audio present
  actual:   422, $.message 'cmaf_package.encryption.speke_key_provider.encryption_contract_configuration.preset_speke20_audio must be one of PRESET-AUDIO-1, PRESET-AUDIO-2, PRESET-AUDIO-3, SHARED, UNENCRYPTED', $.errors absent

Cause 2 — fixture mediapackage-vod-dash-period-triggers-value-outside-enum-rejected, step task#2, affected_count 1
  divergence_key: service=mediapackage-vod|CreatePackagingConfiguration|status=422->422|keys=$.errors.dashPackage.PeriodTriggers,$.message
  expected: 422, $.message "dash_package.period_triggers must be in ['ADS']", $.errors.dashPackage.PeriodTriggers present
  actual:   422, $.message 'dash_package.period_triggers.1.member must be one of ADS', $.errors absent

Cause 3 — fixture mediapackage-vod-dash-profile-enum, step task#2, affected_count 2 (also task#3)
  divergence_key: service=mediapackage-vod|CreatePackagingConfiguration|status=422->422|keys=$.errors.dashPackage.DashManifests[0].Profile,$.message
  expected: 422, $.message "dash_package.dash_manifests[0].profile must be in ['NONE', 'HBBTV_1_5']", $.errors.dashPackage.DashManifests[0].Profile present
  actual:   422, $.message 'dash_package.dash_manifests.1.member.profile must be one of NONE, HBBTV_1_5', $.errors absent

Cause 4 — fixture mediapackage-vod-hls-stream-order-enum, step task#2, affected_count 2 (also task#3)
  divergence_key: service=mediapackage-vod|CreatePackagingConfiguration|status=422->422|keys=$.errors.hlsPackage.HlsManifests[0].StreamSelection.StreamOrder,$.message
  expected: 422, $.message "hls_package.hls_manifests[0].stream_selection.stream_order must be in ['ORIGINAL', 'VIDEO_BITRATE_ASCENDING', 'VIDEO_BITRATE_DESCENDING']", $.errors... present
  actual:   422, $.message 'hls_package.hls_manifests.1.member.stream_selection.stream_order must be one of ORIGINAL, VIDEO_BITRATE_ASCENDING, VIDEO_BITRATE_DESCENDING', $.errors absent

Cause 5 — fixture mediapackage-vod-mss-stream-order-enum, step task#2, affected_count 2 (also task#3)
  divergence_key: service=mediapackage-vod|CreatePackagingConfiguration|status=422->422|keys=$.errors.mssPackage.MssManifests[0].StreamSelection.StreamOrder,$.message
  expected: 422, $.message "mss_package.mss_manifests[0].stream_selection.stream_order must be in ['ORIGINAL', 'VIDEO_BITRATE_ASCENDING', 'VIDEO_BITRATE_DESCENDING']", $.errors... present
  actual:   422, $.message 'mss_package.mss_manifests.1.member.stream_selection.stream_order must be one of ORIGINAL, VIDEO_BITRATE_ASCENDING, VIDEO_BITRATE_DESCENDING', $.errors absent

Model citations (smithy_query, model_path services/service-com-amazonaws-mediapackagevod-mediapackagevod/smithy-model/com-amazonaws-mediapackagevod-mediapackagevod.json): CreatePackagingConfiguration http {POST /packaging_configurations, code 200}, errors include UnprocessableEntityException @httpError(422) {Message @jsonName("message")}; enum PresetSpeke20Audio ['PRESET-AUDIO-1','PRESET-AUDIO-2','PRESET-AUDIO-3','SHARED','UNENCRYPTED']; enum __PeriodTriggersElement ['ADS']; enum Profile ['NONE','HBBTV_1_5']; enum StreamOrder ['ORIGINAL','VIDEO_BITRATE_ASCENDING','VIDEO_BITRATE_DESCENDING']; EncryptionContractConfiguration.PresetSpeke20Audio @required. The `errors` object itself is recorded behavior only — UnprocessableEntityException models only Message — so its presence and keying come from the recorded responses.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Cause 1: fixture mediapackage-vod-cmaf-speke-preset-audio-enum step task#2 — POST /packaging_configurations with a cmafPackage whose encryption.spekeKeyProvider.encryptionContractConfiguration omits presetSpeke20Audio (or sets it to a value outside the enum). Observe 422 with only the `must be one of ...` clause and no `errors` object; AWS answers 422 with `<path> is missing, <path> must be in ['SHARED', 'UNENCRYPTED', 'PRESET-AUDIO-1', 'PRESET-AUDIO-2', 'PRESET-AUDIO-3']` and an errors entry for that member.
4. Cause 2: fixture mediapackage-vod-dash-period-triggers-value-outside-enum-rejected step task#2 — POST with dashPackage.periodTriggers containing a value other than ADS. Observe the path rendered as `dash_package.period_triggers.1.member`; AWS reports `dash_package.period_triggers must be in ['ADS']`.
5. Cause 3: fixture mediapackage-vod-dash-profile-enum step task#2 — dashPackage.dashManifests[0].profile set outside ['NONE','HBBTV_1_5'].
6. Causes 4 and 5: fixtures mediapackage-vod-hls-stream-order-enum and mediapackage-vod-mss-stream-order-enum, step task#2 of each — streamSelection.streamOrder outside the StreamOrder enum inside hlsManifests[0] / mssManifests[0].
7. By hand for any of them: `curl -i -X POST 'http://<emulator-host>:<data-port>/packaging_configurations' -H 'content-type: application/json' -d '<the fixture body>'` with credentials the emulator accepts, and compare $.message and $.errors with the recorded response.
8. After fixing, re-replay and confirm ALL FIVE steps pass: mediapackage-vod-cmaf-speke-preset-audio-enum#task#2 (and #task#3), mediapackage-vod-dash-period-triggers-value-outside-enum-rejected#task#2, mediapackage-vod-dash-profile-enum#task#2 (and #task#3), mediapackage-vod-hls-stream-order-enum#task#2 (and #task#3), mediapackage-vod-mss-stream-order-enum#task#2 (and #task#3).
