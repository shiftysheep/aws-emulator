Issue-Source: trace-sweep-divergence
Issue-Trace: mediapackage-vod-dash-period-triggers-value-outside-enum-rejected
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediapackage-vod-dash-period-triggers-value-outside-enum-rejected mediapackage-vod-dash-profile-enum mediapackage-vod-hls-stream-order-enum mediapackage-vod-mss-stream-order-enum
Issue-Shape-Id: com.amazonaws.mediapackagevod#MediaPackageVod
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|2xx->2xx|$.dashPackage.dashManifests[*].manifestLayout
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|2xx->2xx|$.dashPackage.segmentDurationSeconds
Issue-Key: mediapackage-vod|DescribePackagingConfiguration|2xx->2xx|$.dashPackage.dashManifests[*].manifestLayout
Issue-Key: mediapackage-vod|DescribePackagingConfiguration|2xx->2xx|$.dashPackage.segmentDurationSeconds
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|2xx->2xx|$.hlsPackage.hlsManifests[*].streamSelection.maxVideoBitsPerSecond
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|2xx->2xx|$.hlsPackage.hlsManifests[*].streamSelection.minVideoBitsPerSecond
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|2xx->2xx|$.hlsPackage.segmentDurationSeconds
Issue-Key: mediapackage-vod|DescribePackagingConfiguration|2xx->2xx|$.hlsPackage.hlsManifests[*].streamSelection.maxVideoBitsPerSecond
Issue-Key: mediapackage-vod|DescribePackagingConfiguration|2xx->2xx|$.hlsPackage.hlsManifests[*].streamSelection.minVideoBitsPerSecond
Issue-Key: mediapackage-vod|DescribePackagingConfiguration|2xx->2xx|$.hlsPackage.segmentDurationSeconds
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|2xx->2xx|$.mssPackage.mssManifests[*].streamSelection.maxVideoBitsPerSecond
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|2xx->2xx|$.mssPackage.mssManifests[*].streamSelection.minVideoBitsPerSecond
Issue-Key: mediapackage-vod|CreatePackagingConfiguration|2xx->2xx|$.mssPackage.segmentDurationSeconds
Issue-Key: mediapackage-vod|DescribePackagingConfiguration|2xx->2xx|$.mssPackage.mssManifests[*].streamSelection.maxVideoBitsPerSecond
Issue-Key: mediapackage-vod|DescribePackagingConfiguration|2xx->2xx|$.mssPackage.mssManifests[*].streamSelection.minVideoBitsPerSecond
Issue-Key: mediapackage-vod|DescribePackagingConfiguration|2xx->2xx|$.mssPackage.segmentDurationSeconds
Issue-Finder-Service: com.amazonaws.mediapackagevod#MediaPackageVod
Issue-Trace-Services: com.amazonaws.mediapackagevod#MediaPackageVod
Issue-Commit: 33b9e6974ec82f90afa3dcfbeeccaa36591ff688

# MediaPackage VOD packaging configurations omit server-applied package defaults

> _Note: this issue was identified against the code base at commit `33b9e6974ec82f90afa3dcfbeeccaa36591ff688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePackagingConfiguration

## Description
Six net-new causes on the MediaPackage VOD (restJson1) control plane. When CreatePackagingConfiguration is called with a package structure that leaves optional members unset, AWS materializes server-side defaults into the stored configuration and echoes them in both the create response and every later DescribePackagingConfiguration. The emulator stores and returns only what the client sent, so those members come back absent — in the create response AND in the describe of the same record, for all three package types exercised (DASH, HLS, MSS). Status codes are correct throughout (202 on create, 200 on describe); only the body is short. A fixer MUST close all six causes below before submitting.

=== Cause 1 of 6: CreatePackagingConfiguration (DASH) omits dashPackage.segmentDurationSeconds and dashManifests[].manifestLayout ===
AWS: Smithy (services/service-com-amazonaws-mediapackagevod-mediapackagevod/smithy-model/com-amazonaws-mediapackagevod-mediapackagevod.json): CreatePackagingConfiguration POST /packaging_configurations, output CreatePackagingConfigurationResponse {DashPackage @jsonName("dashPackage") -> DashPackage, ...}; DashPackage.SegmentDurationSeconds @jsonName("segmentDurationSeconds") -> __integer; DashPackage.DashManifests @required -> __listOfDashManifest; DashManifest.ManifestLayout @jsonName("manifestLayout") -> enum ManifestLayout ['FULL','COMPACT']. The model declares no @default for either member, so this is recorded behavior only: the recording shows AWS filling in the service-side defaults when the request omits them — segmentDurationSeconds for a DASH package and manifestLayout FULL for each DASH manifest — and echoing them in the create response. The requirement is that an omitted optional member comes back with the service default, not that it comes back with one recording's particular number.
Emulator: answers the right status (202, matching) but the response body has neither member: `$.dashPackage.segmentDurationSeconds: missing (expected 2, got None)` and `$.dashPackage.dashManifests[0].manifestLayout: missing (expected 'FULL', got None)`. No status, error code or error message divergence.
Why: a client reads back the configuration to learn what the service actually provisioned. With the defaults absent, SDK accessors return null/None for segmentDurationSeconds and manifestLayout, so packagers, IaC providers and drift detectors either crash on the unexpected null or conclude the fields are unset and re-send a configuration update that AWS would consider a no-op — and a reconcile loop can oscillate forever on a field it can never observe as set.
Fix: the CreatePackagingConfiguration handler and the packaging-configuration state it writes in the mediapackagevod service crate: the package structures must be normalized on write (service defaults filled in for unset optional members) so the stored record is complete, and the response serializer must emit them. Normalizing on write is what also fixes the describe path (causes 2, 4, 6).
Traces: fixture mediapackage-vod-dash-period-triggers-value-outside-enum-rejected step task#4 (CreatePackagingConfiguration), verdict mismatch, 202 -> 202; same cluster also covers mediapackage-vod-dash-profile-enum#task#5.

=== Cause 2 of 6: DescribePackagingConfiguration (DASH) omits the same two defaults ===
AWS: Smithy: DescribePackagingConfiguration GET /packaging_configurations/{Id}, code 200, output DescribePackagingConfigurationResponse carrying the same DashPackage shape. Recorded behavior only: the describe of a configuration created without those members returns them populated with the service defaults — the stored record is complete, so describe is identical to the create echo.
Emulator: HTTP 200 (status matches) with `$.dashPackage.segmentDurationSeconds: missing (expected 2, got None)` and `$.dashPackage.dashManifests[0].manifestLayout: missing (expected 'FULL', got None)`.
Why: this is the read path every client uses to discover existing configuration, so the gap is permanent rather than confined to the moment of creation — a tool that describes a configuration it did not create cannot see the segment duration or the manifest layout at all.
Fix: the DescribePackagingConfiguration handler / the packaging-configuration state in the mediapackagevod service crate; if the record is normalized on write per cause 1, describe needs only to serialize every member of the stored package.
Traces: fixture mediapackage-vod-dash-period-triggers-value-outside-enum-rejected step task#5 (DescribePackagingConfiguration), verdict mismatch, 200 -> 200; same cluster also covers mediapackage-vod-dash-profile-enum#task#6.

=== Cause 3 of 6: CreatePackagingConfiguration (HLS) omits hlsPackage.segmentDurationSeconds and the streamSelection bitrate bounds ===
AWS: Smithy: HlsPackage.SegmentDurationSeconds @jsonName("segmentDurationSeconds") -> __integer; HlsPackage.HlsManifests @required -> __listOfHlsManifest; HlsManifest.StreamSelection -> StreamSelection {MinVideoBitsPerSecond @jsonName("minVideoBitsPerSecond"), MaxVideoBitsPerSecond @jsonName("maxVideoBitsPerSecond"), StreamOrder}. No @default in the model, so recorded behavior only: when the request supplies a streamSelection with only streamOrder set, AWS fills the bitrate window with its wide-open defaults (minimum 0, maximum the 32-bit signed integer ceiling) and fills the HLS segment duration, and echoes all three.
Emulator: 202 (status matches) with `$.hlsPackage.segmentDurationSeconds: missing (expected 6, got None)`, `$.hlsPackage.hlsManifests[0].streamSelection.minVideoBitsPerSecond: missing (expected 0, got None)` and `$.hlsPackage.hlsManifests[0].streamSelection.maxVideoBitsPerSecond: missing (expected 2147483647, got None)`.
Why: the bitrate window is what decides which renditions reach the player. A client that reads back min/maxVideoBitsPerSecond as null cannot tell whether the window is unrestricted or unset, and code that compares the readback against its desired configuration reports permanent drift on three fields it never set.
Fix: same handler/state normalization, for the HlsPackage and StreamSelection structures.
Traces: fixture mediapackage-vod-hls-stream-order-enum step task#5 (CreatePackagingConfiguration), verdict mismatch, 202 -> 202.

=== Cause 4 of 6: DescribePackagingConfiguration (HLS) omits the same three defaults ===
AWS: Smithy as in causes 2 and 3; recorded behavior only — describe returns the normalized HlsPackage with segmentDurationSeconds and the streamSelection bitrate bounds populated.
Emulator: HTTP 200 (status matches) with all three members absent (same three keys as cause 3).
Why: same as cause 2, on the read path.
Fix: same as cause 2, for HlsPackage.
Traces: fixture mediapackage-vod-hls-stream-order-enum step task#6 (DescribePackagingConfiguration), verdict mismatch, 200 -> 200.

=== Cause 5 of 6: CreatePackagingConfiguration (MSS) omits mssPackage.segmentDurationSeconds and the streamSelection bitrate bounds ===
AWS: Smithy: MssPackage.SegmentDurationSeconds @jsonName("segmentDurationSeconds"); MssPackage.MssManifests @required -> __listOfMssManifest; MssManifest.StreamSelection -> the same StreamSelection shape. Recorded behavior only: the same normalization as cause 3 applies to MSS.
Emulator: 202 (status matches) with `$.mssPackage.segmentDurationSeconds: missing (expected 2, got None)`, `$.mssPackage.mssManifests[0].streamSelection.minVideoBitsPerSecond: missing (expected 0, got None)` and `$.mssPackage.mssManifests[0].streamSelection.maxVideoBitsPerSecond: missing (expected 2147483647, got None)`.
Why: same as cause 3.
Fix: same handler/state normalization, for MssPackage.
Traces: fixture mediapackage-vod-mss-stream-order-enum step task#5 (CreatePackagingConfiguration), verdict mismatch, 202 -> 202.

=== Cause 6 of 6: DescribePackagingConfiguration (MSS) omits the same three defaults ===
AWS: as above; recorded behavior only.
Emulator: HTTP 200 (status matches) with the three mssPackage members absent.
Why: same as cause 2, on the read path.
Fix: same as cause 2, for MssPackage. Normalizing every package structure once on write and serializing every stored member closes all six causes, but all six steps must pass.
Traces: fixture mediapackage-vod-mss-stream-order-enum step task#6 (DescribePackagingConfiguration), verdict mismatch, 200 -> 200.

Related open issues, none a duplicate: "MediaPackage VOD responses drop required fields: filtered ListAssets body and empty-204 Content-Length" (20261029T174428Z) is about ListAssets filtering and 204 framing, not packaging-configuration package defaults.

## Evidence
Wire corpus simparity-wire-aws-v1 replayed against the booted emulator (emulator_up true, bootstrap_signal false, /__admin/health 200): 129 steps total, 110 passed, 19 mismatched, 0 errored, 0 blocked, score 85.3%, divergence_count 13. All divergences are mediapackage-vod (bootstrapped). No cluster here carries a stub_path or an owned_by.

Cause 1 — fixture mediapackage-vod-dash-period-triggers-value-outside-enum-rejected, step task#4, operation CreatePackagingConfiguration, verdict mismatch, affected_count 2 (also mediapackage-vod-dash-profile-enum#task#5)
  divergence_key: service=mediapackage-vod|CreatePackagingConfiguration|status=202->202|keys=$.dashPackage.dashManifests[0].manifestLayout,$.dashPackage.segmentDurationSeconds
  expected: 202 with dashPackage.segmentDurationSeconds populated (recording: 2) and dashPackage.dashManifests[0].manifestLayout populated (recording: 'FULL')
  actual:   202 with both members absent

Cause 2 — same fixture, step task#5, operation DescribePackagingConfiguration, affected_count 2 (also mediapackage-vod-dash-profile-enum#task#6)
  divergence_key: service=mediapackage-vod|DescribePackagingConfiguration|status=200->200|keys=$.dashPackage.dashManifests[0].manifestLayout,$.dashPackage.segmentDurationSeconds
  expected: 200 with the same two members populated; actual: 200 with both absent

Cause 3 — fixture mediapackage-vod-hls-stream-order-enum, step task#5, operation CreatePackagingConfiguration, affected_count 1
  divergence_key: service=mediapackage-vod|CreatePackagingConfiguration|status=202->202|keys=$.hlsPackage.hlsManifests[0].streamSelection.maxVideoBitsPerSecond,$.hlsPackage.hlsManifests[0].streamSelection.minVideoBitsPerSecond,$.hlsPackage.segmentDurationSeconds
  expected: 202 with hlsPackage.segmentDurationSeconds (recording: 6), streamSelection.minVideoBitsPerSecond (0) and maxVideoBitsPerSecond (2147483647)
  actual:   202 with all three absent

Cause 4 — same fixture, step task#6, operation DescribePackagingConfiguration, affected_count 1
  divergence_key: service=mediapackage-vod|DescribePackagingConfiguration|status=200->200|keys=$.hlsPackage.hlsManifests[0].streamSelection.maxVideoBitsPerSecond,$.hlsPackage.hlsManifests[0].streamSelection.minVideoBitsPerSecond,$.hlsPackage.segmentDurationSeconds
  expected: 200 with the same three populated; actual: 200 with all three absent

Cause 5 — fixture mediapackage-vod-mss-stream-order-enum, step task#5, operation CreatePackagingConfiguration, affected_count 1
  divergence_key: service=mediapackage-vod|CreatePackagingConfiguration|status=202->202|keys=$.mssPackage.mssManifests[0].streamSelection.maxVideoBitsPerSecond,$.mssPackage.mssManifests[0].streamSelection.minVideoBitsPerSecond,$.mssPackage.segmentDurationSeconds
  expected: 202 with mssPackage.segmentDurationSeconds (recording: 2), streamSelection.minVideoBitsPerSecond (0), maxVideoBitsPerSecond (2147483647); actual: 202 with all three absent

Cause 6 — same fixture, step task#6, operation DescribePackagingConfiguration, affected_count 1
  divergence_key: service=mediapackage-vod|DescribePackagingConfiguration|status=200->200|keys=$.mssPackage.mssManifests[0].streamSelection.maxVideoBitsPerSecond,$.mssPackage.mssManifests[0].streamSelection.minVideoBitsPerSecond,$.mssPackage.segmentDurationSeconds
  expected: 200 with the same three populated; actual: 200 with all three absent

Model citations (smithy_query, model_path services/service-com-amazonaws-mediapackagevod-mediapackagevod/smithy-model/com-amazonaws-mediapackagevod-mediapackagevod.json): CreatePackagingConfiguration http {POST /packaging_configurations, code 200 modeled} output {CmafPackage, DashPackage, HlsPackage, MssPackage, Id, PackagingGroupId, Arn, CreatedAt, Tags}; DescribePackagingConfiguration http {GET /packaging_configurations/{Id}, code 200} with the same output members; DashPackage {SegmentDurationSeconds -> __integer, DashManifests @required}; DashManifest {ManifestLayout -> enum ManifestLayout ['FULL','COMPACT'], StreamSelection}; HlsPackage {SegmentDurationSeconds, HlsManifests @required}; MssPackage {SegmentDurationSeconds, MssManifests @required}; StreamSelection {MinVideoBitsPerSecond, MaxVideoBitsPerSecond, StreamOrder}. None of these members carries a @default or @required trait, so the defaulting itself is recorded behavior only; the particular numbers above are the recorded values of the service defaults, not per-run environment values.

## Steps to Reproduce
1. git clone the repo and build/boot the emulator from that checkout.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus).
3. Causes 1 and 2: fixture mediapackage-vod-dash-period-triggers-value-outside-enum-rejected, steps task#4 (CreatePackagingConfiguration) and task#5 (DescribePackagingConfiguration). By hand: POST /packaging_configurations with a dashPackage that supplies dashManifests[0] without manifestLayout and no segmentDurationSeconds, then GET /packaging_configurations/<id>. Observe both responses lack dashPackage.segmentDurationSeconds and dashPackage.dashManifests[0].manifestLayout.
4. Causes 3 and 4: fixture mediapackage-vod-hls-stream-order-enum, steps task#5 and task#6 — create an hlsPackage whose hlsManifests[0].streamSelection sets only streamOrder, then describe it. Observe hlsPackage.segmentDurationSeconds and the streamSelection min/maxVideoBitsPerSecond are absent from both bodies.
5. Causes 5 and 6: fixture mediapackage-vod-mss-stream-order-enum, steps task#5 and task#6 — the same for mssPackage/mssManifests.
6. Compare each body against the recorded response: AWS returns the service defaults filled in (segment duration for the package type, manifestLayout FULL, bitrate window 0 .. 2147483647) in both the create echo and the describe.
7. After fixing, re-replay and confirm ALL SIX steps pass: mediapackage-vod-dash-period-triggers-value-outside-enum-rejected#task#4 and #task#5, mediapackage-vod-hls-stream-order-enum#task#5 and #task#6, mediapackage-vod-mss-stream-order-enum#task#5 and #task#6 (plus the clustered mediapackage-vod-dash-profile-enum#task#5 and #task#6).
