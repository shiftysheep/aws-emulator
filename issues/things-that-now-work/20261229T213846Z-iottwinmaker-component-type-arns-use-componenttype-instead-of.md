Issue-Source: trace-sweep-divergence
Issue-Trace: iottwinmaker-component-type-default-expression-length
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: iottwinmaker-component-type-default-expression-length iottwinmaker-component-type-default-string-value-keeps-line-feed iottwinmaker-component-type-property-group-member-name-length-bound iottwinmaker-component-type-property-group-name-pattern
Issue-Shape-Id: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Key: iottwinmaker|CreateComponentType|2xx->2xx|$.arn
Issue-Key: iottwinmaker|CreateComponentType|2xx->2xx|$.creationDateTime
Issue-Key: iottwinmaker|GetComponentType|2xx->2xx|$.arn
Issue-Key: iottwinmaker|GetComponentType|2xx->2xx|$.creationDateTime
Issue-Key: iottwinmaker|GetComponentType|2xx->2xx|$.updateDateTime
Issue-Key: iottwinmaker|GetComponentType|2xx->2xx|$.propertyGroups.motor_readings-1
Issue-Finder-Service: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Trace-Services: com.amazonaws.iottwinmaker#AWSIoTTwinMaker
Issue-Commit: a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f

# iottwinmaker component-type ARNs use componentType instead of component-type

> _Note: this issue was identified against the code base at commit `a93f1d3cf1df1eb5cd93e22bde85747b0d90bb4f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComponentType

## Description
Three net-new causes sharing one fault: the resource-type segment the emulator writes into a component-type ARN is the camelCase API token `componentType` instead of the hyphenated `component-type` AWS uses, so every ARN this service hands back for a component type is wrong. No open iottwinmaker issue covers ARN construction.

AWS: Smithy: CreateComponentType.arn and GetComponentType.arn both target TwinMakerArn, @required, @length 20..2048, @pattern "^arn:((aws)|(aws-cn)|(aws-us-gov)):iottwinmaker:[a-z0-9-]+:[0-9]{12}:[\\/a-zA-Z0-9_\\-\\.:]+$"; the model does not spell out the resource path, so: recorded behavior only -- the recording shows the resource part as `workspace/<workspaceId>/component-type/<componentTypeId>`, i.e. the hyphenated segment `component-type`, matching the operations' own HTTP URI binding `/workspaces/{workspaceId}/component-types/{componentTypeId}`. The variable parts are the partition, region, 12-digit account, workspaceId and componentTypeId taken from the request and the emulator's state; the fixed text is `arn:aws:iottwinmaker:<region>:<account>:workspace/` + `/component-type/`.
Emulator: emits `...:workspace/<workspaceId>/componentType/<componentTypeId>` -- the segment is `componentType`, not `component-type`. Everything else about the ARN (partition, service, region, account, workspace segment, trailing id) matches.
Why: the ARN is the identity a client hands to IAM policies, tagging, CloudFormation and cross-service references; an ARN with the wrong resource-type segment does not match any policy resource pattern written for real IoT TwinMaker and cannot be fed back to TagResource/UntagResource or to any consumer that parses the resource type out of it. A client that stores the ARN also persists an identifier that is invalid against AWS.
Fix: the component-type ARN builder in the iottwinmaker crate (the state/ARN-formatting helper that the CreateComponentType and GetComponentType handlers share) -- emit the `component-type` resource segment. The same helper is used by both the create and the get path, so one change closes all three causes.

Cause 1 of 3: CreateComponentType response `arn`. Fixture iottwinmaker-component-type-default-expression-length step task#7 (cluster also covers iottwinmaker-component-type-default-string-value-keeps-line-feed task#5 and task#7 and iottwinmaker-component-type-property-group-member-name-length-bound task#5).
Cause 2 of 3: GetComponentType response `arn`. Fixture iottwinmaker-component-type-default-expression-length step task#8 (cluster also covers iottwinmaker-component-type-default-string-value-keeps-line-feed task#6 and task#8 and iottwinmaker-component-type-property-group-member-name-length-bound task#6).
Cause 3 of 3: GetComponentType response `arn` on the property-group fixture, where the SAME wrong segment appears alongside a missing `propertyGroups` entry. Fixture iottwinmaker-component-type-property-group-name-pattern step task#8. The missing `propertyGroups.motor_readings-1` entry in that step is a downstream effect of the missing map-key validation filed separately (iottwinmaker: map-key length and pattern constraints are not validated...); the ARN segment is this issue's cause and is wrong independently of it.

Traces: the three fixture#step bindings above. These clusters additionally report the `creationDateTime`/`updateDateTime` precision defect filed as "iottwinmaker response timestamps are serialized at sub-millisecond precision"; both must be fixed for the steps to pass.

## Evidence
Replay of simparity-wire-aws-v1: 298 steps, 250 passed, 48 mismatched.

Cause 1 -- iottwinmaker-component-type-default-expression-length#task#7 (CreateComponentType, 200 -> 200), affected_count 4:
  $.arn: value_mismatch
    expected 'arn:aws:iottwinmaker:us-west-2:000000000000:workspace/sim2real-probe-twin-ws-b28ca6c2/component-type/sim2real.probe.twin.expr.e0e28bc5'
    got      'arn:aws:iottwinmaker:us-west-2:000000000000:workspace/sim2real-probe-twin-ws-b28ca6c2/componentType/sim2real.probe.twin.expr.e0e28bc5'

Cause 2 -- iottwinmaker-component-type-default-expression-length#task#8 (GetComponentType, 200 -> 200), affected_count 4: identical `component-type` vs `componentType` divergence on $.arn.

Cause 3 -- iottwinmaker-component-type-property-group-name-pattern#task#8 (GetComponentType, 200 -> 200):
  $.arn: value_mismatch
    expected 'arn:aws:iottwinmaker:us-west-2:000000000000:workspace/sim2real-probe-twin-ws-871912e8/component-type/sim2real.probe.twin.grp.79a39f6f'
    got      'arn:aws:iottwinmaker:us-west-2:000000000000:workspace/sim2real-probe-twin-ws-871912e8/componentType/sim2real.probe.twin.grp.79a39f6f'
  $.propertyGroups.motor_readings-1: missing (expected {'groupType': 'TABULAR', 'isInherited': False, 'propertyNames': ['Temp', 'Speed']}, got None)

The workspace ids, component-type ids, region and account above are per-recording values that fill the template; the requirement is the literal `component-type` resource segment.

## Steps to Reproduce
1. CreateWorkspace.
2. CreateComponentType(workspaceId, componentTypeId='sim2real.probe.twin.expr', propertyDefinitions={...}) and read `arn` from the 200 response.
3. GetComponentType(workspaceId, componentTypeId) and read `arn`.
4. Compare the resource-type segment: AWS writes `workspace/<workspaceId>/component-type/<componentTypeId>`, the emulator writes `.../componentType/<componentTypeId>`.
Replay fixtures iottwinmaker-component-type-default-expression-length (task#7, task#8) and iottwinmaker-component-type-property-group-name-pattern (task#8).
