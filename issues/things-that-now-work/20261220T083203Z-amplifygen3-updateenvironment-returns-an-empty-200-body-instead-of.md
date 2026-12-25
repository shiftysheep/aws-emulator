Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-environment-update-and-runtime-refusals
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-environment-update-and-runtime-refusals amplifygen3-update-environment-role-and-web-settings
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|UpdateEnvironment|2xx->2xx|$
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: e2719b054867b373a0c1619ecf1b45f31dac68e8

# UpdateEnvironment returns an empty 200 body instead of the updated environment representation

> _Note: this issue was identified against the code base at commit `e2719b054867b373a0c1619ecf1b45f31dac68e8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateEnvironment

## Description
Cause 1 of 1: a successful PATCH /apps/{AppName}/environments/{EnvironmentName} (UpdateEnvironment) answers HTTP 200 with a completely empty JSON body, so the caller never receives the environment it just updated.

AWS: recorded behavior only for the response body. The on-disk Smithy model (services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json) declares com.amazonaws.amplifygen3#UpdateEnvironmentResponse as a structure with NO members and binds the op to PATCH /apps/{AppName}/environments/{EnvironmentName} with success code 200, so the model alone says nothing about the payload. The recorded wire responses show AWS returning 200 with the FULL updated environment representation on success — the same member set GetEnvironmentResponse models: AppName, EnvironmentName, EnvironmentArn, Type, EnvironmentRoleArn, EnvironmentRolePermissionMode, SourceConfig, WafLogConfigs, GradualRolloutConfig, Web, Backend, NetworkConfig, CreatedAt and UpdatedAt, reflecting the merge this request just applied (the role ARN and permission mode it set, the merged Web settings, and a refreshed UpdatedAt). The member names, the enum values and the ARN template (app/{AppName}/environment/{EnvironmentName}) are the fixed part of the contract; the concrete app/environment names, role ARN, account, region and timestamps in any one recording are values taken from the request and from the emulator's state, not part of the requirement.

Emulator: the request is accepted and the state merge happens, but the response body is serialized as {} — the replay reports `$: empty_body (expected {'AppName': ..., 'EnvironmentArn': ..., 'EnvironmentName': ..., 'EnvironmentRoleArn': ..., 'EnvironmentRolePermissionMode': 'FULL', 'GradualRolloutConfig': {'PresetConfig': {'Preset': 'ALL_AT_ONCE'}}, 'NetworkConfig': {}, 'Type': 'PREVIEW', 'Web': {...}, 'CreatedAt'/'UpdatedAt': <shaped>}, got {})` on every passing UpdateEnvironment step. The status (200) and headers match; only the payload is missing. GetEnvironment on the same environment does report the representation, so the state write itself is correct and only the update's own response is empty.

Why: a client that uses the UpdateEnvironment response — to confirm which members the merge actually took, to read back the new UpdatedAt, or to pick up the EnvironmentArn for a follow-up tagging/ARN-based call — gets an empty object. SDK response fields come back unset/None, so code that reads env.environment_arn() or compares the returned permission mode after a successful update either dereferences nothing or silently takes a default, and callers are forced into an extra GetEnvironment round-trip that AWS does not require. Anything asserting the update echoed what it wrote fails against the emulator while succeeding against AWS.

Fix: the UpdateEnvironment handler/serializer in services/service-com-amazonaws-amplifygen3-omega/src/ops/update_environment.rs — the handler finishes the merge and then returns an output struct with no members, so the operation's output type (and the output schema it serializes through) must carry the environment representation and the handler must populate it from the environment it just merged, exactly as GetEnvironment builds its response from the same stored environment.

Traces: amplifygen3-environment-update-and-runtime-refusals#task#4 (representative); amplifygen3-update-environment-role-and-web-settings#task#5 and #task#7 show the same empty body after role/permission-mode and web-settings updates.

No open issue covers this cluster: the replay reports no owner for it, and the existing amplifygen3 issues it sits near (20261217T133139Z-amplifygen3-enum-validation-messages-list-the-enum-value.md, which owns the UpdateEnvironment enum-ordering and not-found message divergences) concern error message rendering, not the success-path payload.

## Evidence
Replay cluster service=amplifygen3|UpdateEnvironment|status=200->200|keys=$ (3 affected steps).
Expected (recorded AWS, 200): body with AppName, EnvironmentName, EnvironmentArn (arn:aws:amplifygen3:<region>:<account>:app/<app>/environment/<env>), Type, EnvironmentRoleArn, EnvironmentRolePermissionMode, GradualRolloutConfig.PresetConfig.Preset, NetworkConfig, Web (AccessLogConfig, EnvironmentAliasConfig.RoutingMode, SkewProtectionConfig), CreatedAt, UpdatedAt.
Actual (emulator, 200): {} — `$: empty_body`.
Model: UpdateEnvironmentResponse declares no members; GetEnvironmentResponse declares the full environment member set. Handler returns `Ok(UpdateEnvironmentOutput {})` at services/service-com-amazonaws-amplifygen3-omega/src/ops/update_environment.rs:280.

## Steps to Reproduce
1. CreateApp with an environment, then PATCH /apps/<app>/environments/<env> (UpdateEnvironment) setting EnvironmentRoleArn plus EnvironmentRolePermissionMode=FULL (or any Web settings).
2. Observe HTTP 200 with body {} instead of the updated environment representation.
3. Replay fixture amplifygen3-environment-update-and-runtime-refusals step task#4, and amplifygen3-update-environment-role-and-web-settings steps task#5 and task#7, for the same divergence.
