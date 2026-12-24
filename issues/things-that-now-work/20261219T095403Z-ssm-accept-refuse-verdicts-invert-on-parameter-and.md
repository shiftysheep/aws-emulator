Issue-Source: trace-sweep-divergence
Issue-Trace: ssm-put-parameter-advanced-tier-policy-attribute-refusals
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ssm-put-parameter-advanced-tier-policy-attribute-refusals ssm-put-parameter-empty-policy-array-needs-advanced-tier ssm-put-parameter-name-arn-length-limit ssm-deregister-patch-group-baseline-id-charset-edge ssm-describe-maintenance-window-executions-id-length-and-filter-count ssm-effective-patches-baseline-id-and-page-size-ceilings ssm-list-commands-command-id-and-max-results-above-max ssm-maintenance-window-tasks-describe-window-id-and-filter-count-limits ssm-create-document-reserved-name-prefixes ssm-create-document-schema-version-by-document-type
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm|PutParameter|2xx->4xx|$.Tier
Issue-Key: ssm|PutParameter|2xx->4xx|$.Version
Issue-Key: ssm|PutParameter|2xx->4xx|status
Issue-Key: ssm|GetParameter|4xx->2xx|$.__type
Issue-Key: ssm|GetParameter|4xx->2xx|status
Issue-Key: ssm|PutParameter|4xx->2xx|$.Message
Issue-Key: ssm|PutParameter|4xx->2xx|$.__type
Issue-Key: ssm|PutParameter|4xx->2xx|status
Issue-Key: ssm|GetParameter|4xx->2xx|$.Message
Issue-Key: ssm|DeregisterPatchBaselineForPatchGroup|4xx->2xx|$.__type
Issue-Key: ssm|DeregisterPatchBaselineForPatchGroup|4xx->2xx|status
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->4xx|$.WindowExecutions
Issue-Key: ssm|DescribeMaintenanceWindowExecutions|2xx->4xx|status
Issue-Key: ssm|DescribeEffectivePatchesForPatchBaseline|2xx->4xx|$.EffectivePatches
Issue-Key: ssm|DescribeEffectivePatchesForPatchBaseline|2xx->4xx|status
Issue-Key: ssm|ListCommands|2xx->4xx|$.Commands
Issue-Key: ssm|ListCommands|2xx->4xx|status
Issue-Key: ssm|DescribeMaintenanceWindowTasks|2xx->4xx|$.Tasks
Issue-Key: ssm|DescribeMaintenanceWindowTasks|2xx->4xx|status
Issue-Key: ssm|DescribeDocument|2xx->4xx|$.Document
Issue-Key: ssm|DescribeDocument|2xx->4xx|$.Document.Status
Issue-Key: ssm|DescribeDocument|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 24cc10a71abceb75e08f4c31e5a161f482dd3db6

# ssm: accept/refuse verdicts invert on parameter and patch/window reads (10 causes)

> _Note: this issue was identified against the code base at commit `24cc10a71abceb75e08f4c31e5a161f482dd3db6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutParameter

## Description
SHARED FAULT: on these steps the emulator's verdict is the opposite of AWS's — it refuses a request AWS serves, or serves one AWS refuses. Every one of them changes the HTTP status, so no client can paper over it.

Cause 1 of 10: PutParameter with Advanced tier + parameter policies is refused where AWS creates the parameter.
AWS: 200 with {"Tier": "Advanced", "Version": 1}. Smithy: PutParameter.Tier -> ParameterTier enum, Policies -> ParameterPolicies @length 1..4096; the modelled success output carries Version and Tier.
Emulator: 400, no Tier/Version.
Why: Advanced-tier parameters with Expiration/ExpirationNotification policies cannot be created at all, so every policy-driven workflow stops at step one.
Fix: PutParameter's handler/state — accept Tier=Advanced with a well-formed Policies document and return the new Version and Tier.
Traces: ssm-put-parameter-advanced-tier-policy-attribute-refusals#task#7 (also ssm-put-parameter-empty-policy-array-needs-advanced-tier#task#4).

Cause 2 of 10: GetParameter answers 200 for a parameter whose PutParameter AWS refused.
AWS: 400 {"__type": "ParameterNotFound"} — the earlier PutParameter was rejected, so the name does not exist.
Emulator: 200 with a parameter body.
Why: the emulator persisted a parameter from a request AWS rejected; a client's existence check now disagrees with AWS in the opposite direction.
Fix: PutParameter must not commit state on the rejected path (see cause 1 of the "parameter policies" causes in the ssm response-body bundle); GetParameter then reports ParameterNotFound.
Traces: ssm-put-parameter-advanced-tier-policy-attribute-refusals#task#6 (also ssm-put-parameter-empty-policy-array-needs-advanced-tier#task#3).

Cause 3 of 10: PutParameter on a name longer than the ARN budget is served instead of denied.
AWS: 400 {"__type": "AccessDeniedException", "Message": "User: <callerArn> is not authorized to perform: ssm:PutParameter on resource: <parameterArn>"} — fixed text "User: ", " is not authorized to perform: ssm:PutParameter on resource: "; the variable parts are the caller principal ARN and the parameter ARN built from the requested Name.
Emulator: 200.
Why: AWS caps the effective parameter name by the resource ARN it must authorize against; the emulator accepts a name AWS can never address, so the parameter exists only in the emulator.
Fix: PutParameter's authorization/ARN-length gate.
Traces: ssm-put-parameter-name-arn-length-limit#task#4.

Cause 4 of 10: GetParameter on the same over-long name is served instead of denied.
AWS: 400 AccessDeniedException, "User: <callerArn> is not authorized to perform: ssm:GetParameter on resource: <parameterArn>".
Emulator: 200.
Fix: the same gate on GetParameter's read path.
Traces: ssm-put-parameter-name-arn-length-limit#task#5.

Cause 5 of 10: DeregisterPatchBaselineForPatchGroup accepts a baseline id AWS rejects.
AWS: 400 {"__type": "InvalidResourceId"}.
Emulator: 200.
Why: a client that relies on the refusal to detect a mistyped baseline id silently de-registers nothing and believes it succeeded.
Fix: DeregisterPatchBaselineForPatchGroup's BaselineId validation — reject out-of-charset ids with InvalidResourceId.
Traces: ssm-deregister-patch-group-baseline-id-charset-edge#task#5.

Cause 6 of 10: DescribeMaintenanceWindowExecutions refuses a request AWS answers with an empty page.
AWS: 200 {"WindowExecutions": []}.
Emulator: 400, body carries no WindowExecutions.
Why: "no executions yet" is a normal empty result; turning it into a 400 breaks pollers.
Fix: DescribeMaintenanceWindowExecutions' handler — a well-formed request that matches nothing returns an empty list.
Traces: ssm-describe-maintenance-window-executions-id-length-and-filter-count#task#4.

Cause 7 of 10: DescribeEffectivePatchesForPatchBaseline refuses where AWS returns an empty list.
AWS: 200 {"EffectivePatches": []}.
Emulator: 400.
Fix: as cause 6, in DescribeEffectivePatchesForPatchBaseline.
Traces: ssm-effective-patches-baseline-id-and-page-size-ceilings#task#3.

Cause 8 of 10: ListCommands refuses where AWS returns an empty list.
AWS: 200 {"Commands": []}.
Emulator: 400.
Fix: as cause 6, in ListCommands.
Traces: ssm-list-commands-command-id-and-max-results-above-max#task#2 (also #task#4).

Cause 9 of 10: DescribeMaintenanceWindowTasks refuses where AWS returns an empty list.
AWS: 200 {"Tasks": []}.
Emulator: 400.
Fix: as cause 6, in DescribeMaintenanceWindowTasks.
Traces: ssm-maintenance-window-tasks-describe-window-id-and-filter-count-limits#task#3.

Cause 10 of 10: a document created under a reserved-looking name prefix never becomes describable.
AWS: after CreateDocument, DescribeDocument returns 200 with the full DocumentDescription (DocumentType 'Command', SchemaVersion '2.2', Status 'Active', Owner the account, PlatformTypes ['Linux','MacOS'], HashType 'Sha256').
Emulator: DescribeDocument answers 400 and the Status poll never reaches 'Active' (30 attempts).
Why: names merely beginning with a reserved-looking prefix (e.g. 'awsx-') are legal customer names; refusing to serve them makes the created document unusable.
Fix: CreateDocument's reserved-prefix check (it must match AWS's exact reserved prefixes) and DescribeDocument's lookup for such names.
Traces: ssm-create-document-reserved-name-prefixes#task#8 (also #task#9, ssm-create-document-schema-version-by-document-type#task#4, #task#6).

## Evidence
Representative (PutParameter, ssm-put-parameter-advanced-tier-policy-attribute-refusals#task#7): expected 200 with $.Tier='Advanced' and $.Version=1; actual 400 with neither member. GetParameter (task#6): expected 400 __type='ParameterNotFound', actual 200. PutParameter/GetParameter over-long name (ssm-put-parameter-name-arn-length-limit#task#4/#task#5): expected 400 __type='AccessDeniedException' with Message 'User: <callerArn> is not authorized to perform: ssm:PutParameter|ssm:GetParameter on resource: <parameterArn>', actual 200 with no error members. DeregisterPatchBaselineForPatchGroup (task#5): expected 400 __type='InvalidResourceId', actual 200. DescribeMaintenanceWindowExecutions (task#4) expected 200 {'WindowExecutions': []} / actual 400; DescribeEffectivePatchesForPatchBaseline (task#3) expected 200 {'EffectivePatches': []} / actual 400; ListCommands (task#2) expected 200 {'Commands': []} / actual 400; DescribeMaintenanceWindowTasks (task#3) expected 200 {'Tasks': []} / actual 400. DescribeDocument (ssm-create-document-reserved-name-prefixes#task#8): expected 200 with the full Document (DocumentType 'Command', SchemaVersion '2.2', Status 'Active'), actual 400 and 'poll: not in [Active] after 30 attempt(s)'.

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (trace set simparity-wire-aws-v1).
2. PutParameter with Tier='Advanced' and an Expiration policy -> observe 400 where AWS returns 200 {Tier:'Advanced', Version:1}; then GetParameter the same name -> observe 200 where AWS returns ParameterNotFound.
3. PutParameter (then GetParameter) with a Name long enough that the derived parameter ARN exceeds AWS's budget -> observe 200 where AWS returns AccessDeniedException.
4. DeregisterPatchBaselineForPatchGroup with an out-of-charset BaselineId -> observe 200 where AWS returns InvalidResourceId.
5. Issue the four read calls (DescribeMaintenanceWindowExecutions, DescribeEffectivePatchesForPatchBaseline, ListCommands, DescribeMaintenanceWindowTasks) in their fixtures' shapes -> observe 400 where AWS returns an empty list with 200.
6. CreateDocument with a name beginning 'awsx-' then DescribeDocument it -> observe 400 and a Status that never reaches 'Active'.
