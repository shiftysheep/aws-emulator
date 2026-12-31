Issue-Source: trace-sweep-divergence
Issue-Trace: mediatailor-function-mapping-blocks-function-delete
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediatailor-function-mapping-blocks-function-delete mediatailor-playback-configuration-ads-interaction-log-opt-in mediatailor-playback-configuration-insertion-mode-values mediatailor-prefetch-schedules-cleared-by-configuration-delete mediatailor-playback-configuration-beaconing-mode-enum-refused
Issue-Shape-Id: com.amazonaws.mediatailor#MediaTailor
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.AdConditioningConfiguration
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.AvailSuppression
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.BeaconingConfiguration
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.Bumper
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.CdnConfiguration
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.DashConfiguration.DualStackManifestEndpointPrefix
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.DashConfiguration.ManifestEndpointPrefix
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.DualStackPlaybackEndpointPrefix
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.DualStackSessionInitializationEndpointPrefix
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.LivePreRollConfiguration
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.ManifestProcessingRules
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.PlaybackEndpointPrefix
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.SessionInitializationEndpointPrefix
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.AdConditioningConfiguration
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.AvailSuppression
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.BeaconingConfiguration
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.Bumper
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.CdnConfiguration
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.DashConfiguration.DualStackManifestEndpointPrefix
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.DashConfiguration.ManifestEndpointPrefix
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.DualStackPlaybackEndpointPrefix
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.DualStackSessionInitializationEndpointPrefix
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.LiveAdBuffetMode
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.LivePreRollConfiguration
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.ManifestProcessingRules
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.PlaybackEndpointPrefix
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.SessionInitializationEndpointPrefix
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.VodAdBuffetMode
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.HlsConfiguration.DualStackManifestEndpointPrefix
Issue-Key: mediatailor|PutPlaybackConfiguration|2xx->2xx|$.HlsConfiguration.ManifestEndpointPrefix
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.HlsConfiguration.DualStackManifestEndpointPrefix
Issue-Key: mediatailor|GetPlaybackConfiguration|2xx->2xx|$.HlsConfiguration.ManifestEndpointPrefix
Issue-Finder-Service: com.amazonaws.mediatailor#MediaTailor
Issue-Trace-Services: com.amazonaws.mediatailor#MediaTailor
Issue-Commit: 33b9e6974ec82f90afa3dcfbeeccaa36591ff688

# mediatailor: playback-configuration responses omit always-present configuration containers and publish non-own endpoint prefixes (5 causes)

> _Note: this issue was identified against the code base at commit `33b9e6974ec82f90afa3dcfbeeccaa36591ff688`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetPlaybackConfiguration

## Description
MediaTailor's playback-configuration read/write responses are materially under-populated: the service always returns its configuration containers with their service-side defaults, whether or not the writer supplied them, and the emulator returns them as absent. The same responses also publish ad-insertion endpoint prefixes pointing at real AWS hostnames rather than at the address the emulator is reached on. 5 causes.

Cause 1 of 5: GetPlaybackConfiguration omits the always-present configuration containers.
AWS: Smithy: GetPlaybackConfigurationResponse models CdnConfiguration, AdConditioningConfiguration, AvailSuppression, Bumper, LivePreRollConfiguration, ManifestProcessingRules and BeaconingConfiguration. The recordings show MediaTailor returning every one of them on a configuration created without them, filled with service defaults: CdnConfiguration present with both URL prefixes null; AdConditioningConfiguration {StreamingMediaFileConditioning: "TRANSCODE"}; AvailSuppression {Mode: "OFF"}; Bumper with StartUrl/EndUrl null; LivePreRollConfiguration with AdDecisionServerUrl/MaxDurationSeconds null; ManifestProcessingRules {AdMarkerPassthrough: {Enabled: false}}; BeaconingConfiguration {ClientSide: {ReportingMode: "INSIGHTS", AdditionalEventTypes: null}} - consistent with the model doc on ClientSideBeaconingConfiguration.ReportingMode ("If you omit BeaconingConfiguration or ClientSide entirely, MediaTailor uses INSIGHTS").
Emulator: all seven members are absent from the 200 body (reported as `missing ... got None`).
Why: a client reading cfg.AvailSuppression.Mode, cfg.ManifestProcessingRules.AdMarkerPassthrough.Enabled or cfg.BeaconingConfiguration.ClientSide.ReportingMode to learn the effective setting dereferences null; round-tripping a Get into a Put silently drops defaults the service applied.
Fix: the GetPlaybackConfiguration response serializer/projection - emit each container with its service default when the stored configuration has none.
Traces: mediatailor-function-mapping-blocks-function-delete#task#3; mediatailor-playback-configuration-ads-interaction-log-opt-in#task#3 and #task#5; mediatailor-playback-configuration-insertion-mode-values#task#2 and #task#4.

Cause 2 of 5: PutPlaybackConfiguration omits the same containers on its own echo response.
AWS: Smithy: PutPlaybackConfigurationResponse models the identical member set, and the recordings show the write echoing the defaulted containers immediately - the response of a Put is the same projection as a Get.
Emulator: the 200 echo omits CdnConfiguration, AdConditioningConfiguration, AvailSuppression, Bumper, LivePreRollConfiguration, ManifestProcessingRules and BeaconingConfiguration.
Why: a client that uses the Put response as its post-write view of the configuration (rather than re-reading) never sees the service-applied defaults.
Fix: share one projection between PutPlaybackConfiguration and GetPlaybackConfiguration so the write echo cannot drift from the read.
Traces: mediatailor-function-mapping-blocks-function-delete#task#6; mediatailor-playback-configuration-insertion-mode-values#task#1; mediatailor-prefetch-schedules-cleared-by-configuration-delete#task#6.

Cause 3 of 5: the top-level ad buffet modes are omitted.
AWS: the recordings show LiveAdBuffetMode and VodAdBuffetMode present at the top level of the playback-configuration response with value "INSERT_ALL" when the writer set neither (recorded behavior only - these members are not in the checked-in model's Get/PutPlaybackConfigurationResponse, so the recording is the authority).
Emulator: both absent (`missing ... got None`).
Why: clients reading the effective buffet mode get nothing; this was filed and resolved once before for GetPlaybackConfiguration ("MediaTailor GetPlaybackConfiguration response omits the top-level ad buffet mode settings"), but the corpus still shows it absent, and absent on PutPlaybackConfiguration too - a resolved issue does not cover this failure.
Fix: the playback-configuration state/projection - default LiveAdBuffetMode and VodAdBuffetMode to INSERT_ALL and emit them on both operations.
Traces: mediatailor-function-mapping-blocks-function-delete#task#6; mediatailor-playback-configuration-beaconing-mode-enum-refused#task#3.

Cause 4 of 5: the configuration's HLS/DASH manifest endpoint prefixes announce an AWS production host, not the emulator's own address.
AWS: Smithy: Get/PutPlaybackConfigurationResponse model DashConfiguration.ManifestEndpointPrefix, DashConfiguration.DualStackManifestEndpointPrefix, HlsConfiguration.ManifestEndpointPrefix and HlsConfiguration.DualStackManifestEndpointPrefix. AWS returns prefixes on the account's own MediaTailor endpoint, i.e. an address the caller can actually fetch manifests from.
Emulator: the replay flags every one of these as `host_not_own` - the emulator serves prefixes under `<hash>.mediatailor.us-west-2.amazonaws.com` / `...us-west-2.api.aws`, which is not the address it is reached on.
Why: a client that follows the returned manifest prefix leaves the emulator entirely - it resolves a real AWS hostname (or fails to resolve), so no personalized-manifest request can be exercised against the emulator. The host value itself is environment-specific and is not the requirement; announcing a host other than the emulator's own listener is the defect.
Fix: the endpoint-prefix construction for playback configurations - build these from the emulator's own advertised endpoint.
Traces: mediatailor-function-mapping-blocks-function-delete#task#3 and #task#6; mediatailor-playback-configuration-beaconing-mode-enum-refused#task#3 and #task#4.

Cause 5 of 5: the session-initialization and playback endpoint prefixes announce an AWS production host too.
AWS: Smithy: Get/PutPlaybackConfigurationResponse model PlaybackEndpointPrefix, DualStackPlaybackEndpointPrefix, SessionInitializationEndpointPrefix and DualStackSessionInitializationEndpointPrefix; AWS returns the account's reachable MediaTailor endpoint.
Emulator: all four are flagged `host_not_own`, pointing at `<hash>.mediatailor.us-west-2.amazonaws.com` / `...api.aws`.
Why: the session-initialization prefix is what a player POSTs to in order to start a session; announcing a non-own host makes the whole client-side session flow unreachable against the emulator.
Fix: same endpoint-prefix construction as cause 4, applied to the session/playback prefixes.
Traces: mediatailor-function-mapping-blocks-function-delete#task#3 and #task#6; mediatailor-playback-configuration-beaconing-mode-enum-refused#task#3 and #task#4.

## Evidence
All four clusters answered 200 (status correct) with an under-populated body.

GetPlaybackConfiguration, mediatailor-function-mapping-blocks-function-delete#task#3 (5 steps affected):
  $.CdnConfiguration: missing (expected {'ContentSegmentUrlPrefix': None, 'AdSegmentUrlPrefix': None}, got None)
  $.AdConditioningConfiguration: missing (expected {'StreamingMediaFileConditioning': 'TRANSCODE'}, got None)
  $.AvailSuppression: missing (expected {'Mode': 'OFF'}, got None)
  $.Bumper: missing (expected {'StartUrl': None, 'EndUrl': None}, got None)
  $.LivePreRollConfiguration: missing (expected {'AdDecisionServerUrl': None, 'MaxDurationSeconds': None}, got None)
  $.ManifestProcessingRules: missing (expected {'AdMarkerPassthrough': {'Enabled': False}}, got None)
  $.BeaconingConfiguration: missing (expected {'ClientSide': {'ReportingMode': 'INSIGHTS', 'AdditionalEventTypes': None}}, got None)
  $.DashConfiguration.ManifestEndpointPrefix / .DualStackManifestEndpointPrefix: host_not_own
  $.PlaybackEndpointPrefix / $.DualStackPlaybackEndpointPrefix: host_not_own
  $.SessionInitializationEndpointPrefix / $.DualStackSessionInitializationEndpointPrefix: host_not_own

PutPlaybackConfiguration, mediatailor-function-mapping-blocks-function-delete#task#6 (3 steps affected): the same seven missing containers, PLUS
  $.LiveAdBuffetMode: missing (expected 'INSERT_ALL', got None)
  $.VodAdBuffetMode: missing (expected 'INSERT_ALL', got None)
  and the same host_not_own endpoint prefixes.

PutPlaybackConfiguration, mediatailor-playback-configuration-beaconing-mode-enum-refused#task#3: missing CdnConfiguration, AdConditioningConfiguration, AvailSuppression, Bumper, LivePreRollConfiguration, ManifestProcessingRules, LiveAdBuffetMode, VodAdBuffetMode; host_not_own on all four Dash/Hls manifest prefixes and all four playback/session prefixes.

GetPlaybackConfiguration, mediatailor-playback-configuration-beaconing-mode-enum-refused#task#4 (2 steps affected): missing CdnConfiguration, AdConditioningConfiguration, AvailSuppression, Bumper, LivePreRollConfiguration, ManifestProcessingRules; host_not_own on all eight endpoint-prefix members.

The recorded hostnames and hashes are environment-specific and are not the requirement; the requirement is that these members are present, defaulted as listed, and that the endpoint prefixes resolve to the emulator's own address.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. PUT /playbackConfiguration with a minimal body (Name, AdDecisionServerUrl, VideoContentSourceUrl) and no CdnConfiguration/AvailSuppression/Bumper/LivePreRollConfiguration/ManifestProcessingRules/AdConditioningConfiguration/BeaconingConfiguration -> fixture mediatailor-function-mapping-blocks-function-delete, step task#6. The 200 echo omits all seven containers and both ad buffet modes (causes 2 and 3).
3. GET /playbackConfiguration/{Name} for the configuration written in step 2 -> same fixture, step task#3. The 200 body omits the same seven containers (cause 1).
4. In the same bodies, inspect DashConfiguration.ManifestEndpointPrefix, HlsConfiguration.ManifestEndpointPrefix and their DualStack twins (cause 4), and PlaybackEndpointPrefix / SessionInitializationEndpointPrefix and their DualStack twins (cause 5): each names a *.mediatailor.us-west-2.amazonaws.com / *.us-west-2.api.aws host rather than the emulator's own address.
5. Repeat with mediatailor-playback-configuration-beaconing-mode-enum-refused steps task#3 and task#4 for the Put/Get pair that also drops the HlsConfiguration prefixes.
