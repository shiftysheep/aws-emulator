Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-app-default-environments-and-tags
Issue-Step: task#6
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-app-default-environments-and-tags amplifygen3-branch-refusals-in-own-environment amplifygen3-frontend-app-default-environments-read-and-delete amplifygen3-list-environment-aliases amplifygen3-undeployed-environment-alias-and-access-control-refusals amplifygen3-update-environment-role-and-web-settings integration-connection-lifecycle amplifygen3-environment-update-and-runtime-refusals
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|GetEnvironment|2xx->2xx|$.Web.EnvironmentAliasConfig
Issue-Key: amplifygen3|GetEnvironment|2xx->2xx|$.Web.SkewProtectionConfig
Issue-Related: 20261217T133139Z-amplifygen3-app-and-environment-reads-omit-updatedat-and.md
Issue-Related: 20261217T133139Z-amplifygen3-updates-to-environment-role-and-app-build.md
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 7cb282f2dffe42e55b8610ca6f4a379d83d772f6

# amplifygen3 GetEnvironment omits environment configuration sub-structures and reads back stale role settings

> _Note: this issue was identified against the code base at commit `7cb282f2dffe42e55b8610ca6f4a379d83d772f6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetEnvironment

## Description
GetEnvironment answers 200 (the status line is correct in every cause) but its body is incomplete and, after an UpdateEnvironment, stale. Two faults travel together across four clusters: (a) the environment projection never emits GradualRolloutConfig, NetworkConfig, UpdatedAt or the EnvironmentAliasConfig / SkewProtectionConfig members of Web, and (b) the EnvironmentRoleArn and EnvironmentRolePermissionMode supplied at create time and by UpdateEnvironment are not written to state, so the read returns the creation-time role ARN and the enum's first value SCOPED.

Two open issues describe closely related symptoms but do NOT own these replay keys, which is why this is filed separately: 20261217T133139Z-amplifygen3-app-and-environment-reads-omit-updatedat-and.md (its Issue-Key for GetEnvironment is the whole $.Web member; the emulator now emits Web with AccessLogConfig only, so the divergence has moved to $.Web.EnvironmentAliasConfig / $.Web.SkewProtectionConfig and is no longer covered) and 20261217T133139Z-amplifygen3-updates-to-environment-role-and-app-build.md (its GetEnvironment keys no longer match these clusters). A fixer must close all four causes below and re-replay each named fixture/step.

Cause 1 of 4 - GetEnvironment omits GradualRolloutConfig, NetworkConfig, UpdatedAt and the alias/skew members of Web (fixture amplifygen3-app-default-environments-and-tags, step task#6; cluster covers 10 steps).
AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json - GetEnvironmentResponse models GradualRolloutConfig (union GradualRolloutConfig with member PresetConfig), NetworkConfig (structure EnvironmentNetworkConfig with BuildNetworkConnectorArn / ComputeNetworkConnectorArn), Web (structure EnvironmentWebConfig with AccessLogConfig, EnvironmentAliasConfig{RoutingMode}, SkewProtectionConfig{Status, CookieMaxAgeSeconds}) and UpdatedAt (Timestamp). Recorded behavior: for an environment created by CreateApp's DefaultEnvironmentsConfiguration the 200 carries all of them - GradualRolloutConfig as the preset variant holding the rollout preset, NetworkConfig as an empty object when no network connector is attached, Web.EnvironmentAliasConfig with the alias routing mode, Web.SkewProtectionConfig with its status and cookie max age, and an UpdatedAt timestamp (its clock value is per-run and not asserted).
Emulator: the 200 body has no GradualRolloutConfig, no NetworkConfig, no UpdatedAt, and a Web block that contains AccessLogConfig but neither EnvironmentAliasConfig nor SkewProtectionConfig.
Why: GetEnvironment is the only way to discover an environment's rollout schedule, VPC wiring, alias routing mode and skew-protection settings. A client reading them back gets nothing and concludes those features are unconfigured; a client reading UpdatedAt to detect change or display last-modified time sees no modification time at all.
Fix: the GetEnvironment serializer and the environment state record it projects from - the record must carry the rollout, network, alias and skew-protection sub-structures with the defaults AWS applies at create time, plus an updated-at timestamp set at create and refreshed on every mutation.

Cause 2 of 4 - the environment role permission mode is not retained, on top of the same missing members (fixture amplifygen3-environment-update-and-runtime-refusals, step task#5).
AWS: GetEnvironmentResponse.EnvironmentRolePermissionMode targets enum EnvironmentRolePermissionMode with values SCOPED and FULL; the recorded read reports the mode the fixture established for that environment (FULL in the recording).
Emulator: reports SCOPED, the enum's first value, so the mode supplied on the create/update path never reached state. The Cause 1 members are missing here too.
Why: a caller that scopes an execution role's permissions and verifies by reading back is told the environment is SCOPED when it is FULL - in a real account that is a privilege-scoping decision reported wrongly.
Fix: the CreateEnvironment / CreateApp default-environment path and the environment state record - store the supplied permission mode instead of defaulting it.

Cause 3 of 4 - UpdateEnvironment's EnvironmentRoleArn and EnvironmentRolePermissionMode are dropped (fixture amplifygen3-update-environment-role-and-web-settings, step task#6).
AWS: UpdateEnvironment (PATCH /apps/{AppName}/environments/{EnvironmentName}) accepts EnvironmentRoleArn (@length 20..2048) and EnvironmentRolePermissionMode and returns an empty 200; the recorded GetEnvironment that follows reports the NEW role ARN and the NEW mode.
Emulator: GetEnvironment still reports the role ARN the environment was created with and the mode SCOPED - both updated members were discarded - plus the Cause 1 members are absent.
Why: the PATCH answers 200 exactly as AWS does, so the loss is silent. Infrastructure tooling that applies a desired configuration and verifies it by reading back either loops waiting for convergence or reports drift that does not exist.
Fix: the UpdateEnvironment handler and the environment state record it mutates - merge the request's EnvironmentRoleArn and EnvironmentRolePermissionMode into the stored record.

Cause 4 of 4 - the role ARN is still stale on the following read, confirming the write was lost rather than delayed (fixture amplifygen3-update-environment-role-and-web-settings, step task#8).
AWS: after a further UpdateEnvironment the recorded GetEnvironment reports the role ARN that update supplied.
Emulator: reports the creation-time role ARN again, with the Cause 1 members still absent.
Why: there is no eventual convergence a client can wait for; the value never changes.
Fix: same component as Cause 3 - the UpdateEnvironment handler's write to environment state.

The concrete role ARNs, app/environment names, preset names, cookie max-age values and epoch timestamps in the evidence are per-run or per-fixture values filling the template; the requirements are the PRESENCE of UpdatedAt, GradualRolloutConfig, NetworkConfig, Web.EnvironmentAliasConfig and Web.SkewProtectionConfig, and that EnvironmentRoleArn / EnvironmentRolePermissionMode equal what the preceding create or UpdateEnvironment supplied.

Traces: amplifygen3-app-default-environments-and-tags#task#6; amplifygen3-environment-update-and-runtime-refusals#task#5; amplifygen3-update-environment-role-and-web-settings#task#6; amplifygen3-update-environment-role-and-web-settings#task#8.

## Evidence
Replay verdict: mismatch on all 4 clusters; expected_status == actual_status == 200 throughout, so the status line and the error-free path are correct and only the response body diverges.

Cause 1 - GetEnvironment, amplifygen3-app-default-environments-and-tags#task#6, 10 affected steps (also amplifygen3-app-default-environments-and-tags#task#7, amplifygen3-branch-refusals-in-own-environment#task#5, amplifygen3-frontend-app-default-environments-read-and-delete#task#7 and #task#11, amplifygen3-list-environment-aliases#task#3 and #task#4, amplifygen3-undeployed-environment-alias-and-access-control-refusals#task#4, amplifygen3-update-environment-role-and-web-settings#task#4, integration-connection-lifecycle#setup#5):
  $.GradualRolloutConfig: missing (expected {'PresetConfig': {'Preset': 'ALL_AT_ONCE'}}, got None)
  $.NetworkConfig: missing (expected {}, got None)
  $.UpdatedAt: missing (expected a timestamp - '<shaped-not-asserted>' - got None)
  $.Web.EnvironmentAliasConfig: missing (expected {'RoutingMode': 'AUTO_ROUTE_TO_LATEST'}, got None)
  $.Web.SkewProtectionConfig: missing (expected {'CookieMaxAgeSeconds': 86400, 'Status': 'ENABLED'}, got None)

Cause 2 - GetEnvironment, amplifygen3-environment-update-and-runtime-refusals#task#5:
  $.EnvironmentRolePermissionMode: value_mismatch (expected 'FULL', got 'SCOPED')
  $.GradualRolloutConfig: missing (expected {'PresetConfig': {'Preset': 'ALL_AT_ONCE'}}, got None)
  $.NetworkConfig: missing (expected {}, got None)
  $.UpdatedAt: missing (expected a timestamp, got None)
  $.Web.EnvironmentAliasConfig: missing (expected {'RoutingMode': 'AUTO_ROUTE_TO_LATEST'}, got None)
  $.Web.SkewProtectionConfig: missing (expected {'CookieMaxAgeSeconds': 86400, 'Status': 'ENABLED'}, got None)

Cause 3 - GetEnvironment after UpdateEnvironment, amplifygen3-update-environment-role-and-web-settings#task#6:
  $.EnvironmentRoleArn: value_mismatch (expected the role ARN set by the preceding update, got the role ARN the environment was created with; in the recording 'arn:aws:iam::000000000000:role/sim2real-probe-ag3-role-04dde2d1' vs 'arn:aws:iam::000000000000:role/sim2real-probe-ag3-role-abe55152' - the two differ only in their generated suffix, which is per-run)
  $.EnvironmentRolePermissionMode: value_mismatch (expected 'FULL', got 'SCOPED')
  $.GradualRolloutConfig: missing (expected {'PresetConfig': {'Preset': 'ALL_AT_ONCE'}}, got None)
  $.NetworkConfig: missing (expected {}, got None)
  $.UpdatedAt: missing (expected a timestamp, got None)
  $.Web.EnvironmentAliasConfig: missing (expected {'RoutingMode': 'AUTO_ROUTE_TO_LATEST'}, got None)
  $.Web.SkewProtectionConfig: missing (expected {'CookieMaxAgeSeconds': 3600, 'Status': 'ENABLED'}, got None)

Cause 4 - GetEnvironment, amplifygen3-update-environment-role-and-web-settings#task#8:
  $.EnvironmentRoleArn: value_mismatch (expected the updated role ARN, got the creation-time one)
  $.GradualRolloutConfig: missing (expected {'PresetConfig': {'Preset': 'ALL_AT_ONCE'}}, got None)
  $.NetworkConfig: missing (expected {}, got None)
  $.UpdatedAt: missing (expected a timestamp, got None)
  $.Web.EnvironmentAliasConfig: missing (expected {'RoutingMode': 'AUTO_ROUTE_TO_LATEST'}, got None)
  $.Web.SkewProtectionConfig: missing (expected {'CookieMaxAgeSeconds': 3600, 'Status': 'ENABLED'}, got None)

Model citation: Smithy GetEnvironment output = {AppName @required, EnvironmentName @required, EnvironmentArn @required, Type @required, EnvironmentRoleArn @required, EnvironmentRolePermissionMode (enum SCOPED|FULL), SourceConfig, WafLogConfigs, GradualRolloutConfig, Web, Backend, NetworkConfig, CreatedAt @required, UpdatedAt}; UpdateEnvironment input accepts EnvironmentRoleArn (@length 20..2048) and EnvironmentRolePermissionMode and returns an empty 200.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: CreateApp with DefaultEnvironmentsConfiguration, then GetEnvironment for one of the created default environments (fixture amplifygen3-app-default-environments-and-tags, step task#6). The 200 body has no GradualRolloutConfig, NetworkConfig or UpdatedAt, and its Web block has neither EnvironmentAliasConfig nor SkewProtectionConfig.
3. Cause 2: establish an environment whose role permission mode is FULL, then GetEnvironment (fixture amplifygen3-environment-update-and-runtime-refusals, step task#5). The read reports EnvironmentRolePermissionMode = SCOPED.
4. Cause 3: create a second IAM role, call UpdateEnvironment with EnvironmentRoleArn=<new role> and EnvironmentRolePermissionMode=FULL (PATCH answers 200), then GetEnvironment (fixture amplifygen3-update-environment-role-and-web-settings, step task#6). Both members read back at their creation-time values.
5. Cause 4: issue a further UpdateEnvironment and GetEnvironment again (same fixture, step task#8). EnvironmentRoleArn is still the creation-time ARN.
6. Diff each 200 body against the recorded response for that step; every divergence is in the body, never the status.
