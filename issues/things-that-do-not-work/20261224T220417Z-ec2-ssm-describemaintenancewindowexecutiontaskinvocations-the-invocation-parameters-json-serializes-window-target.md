Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__ssm.window-target-with-six-tag-criteria-rejected-while-five-criteria-reach-the-tagged-instance
Issue-Key: ec2__ssm.window-target-with-six-tag-criteria-rejected-while-five-criteria-reach-the-tagged-instance|run#47|AssertionError|assert sent == [("SUCCESS", [{"targetKey": c["Key"], "targetValues": c["Values"]}
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 428a7a5048cdc8e9b2699883fbb284c7b3a377f4

# DescribeMaintenanceWindowExecutionTaskInvocations: the invocation Parameters JSON serializes window-target criteria with API member names (Key/Values) instead of AWS's targetKey/targetValues

> _Note: this issue was identified against the code base at commit `428a7a5048cdc8e9b2699883fbb284c7b3a377f4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeMaintenanceWindowExecutionTaskInvocations

## Description
Cause 1 of 1: the `Parameters` blob a maintenance-window RUN_COMMAND task invocation reports uses the wrong member names for the resolved target criteria.

AWS: `DescribeMaintenanceWindowExecutionTaskInvocations` returns, per `WindowExecutionTaskInvocationIdentities` entry, a `Parameters` member that is a JSON **string** holding the parameters the invocation was actually run with (Smithy: `MaintenanceWindowExecutionTaskInvocationIdentity.Parameters` — "The parameters that were provided for the invocation when it was run"; the model does not constrain the blob's internal keys, so the key naming is recorded behavior only). For a RUN_COMMAND task whose window target was registered via `RegisterTargetWithMaintenanceWindow` with tag criteria, that blob's `targets` array carries one object per criterion using the lowerCamel data-plane names Run Command uses on the wire: `{"targetKey": "tag:<key>", "targetValues": ["<value>"]}` — `targetKey`/`targetValues` are the blob's fixed key names, and the key string (`tag:<key>`) and the values list are taken verbatim from the criteria registered on the window target. The number and order of the objects follow the registered criteria.

Emulator: the same `targets` array is serialized with the control-plane API member names of `Target`, i.e. `{"Key": "tag:<key>", "Values": ["<value>"]}`. The replay shows the invocation reached `SUCCESS` and resolved all five registered tag criteria correctly — only the key names in the JSON blob diverge. Observed array (values elided to their template): `[{'Key': 'tag:<k1>', 'Values': ['<marker>']}, ... five entries ...]` where AWS emits `[{'targetKey': 'tag:<k1>', 'targetValues': ['<marker>']}, ...]`.

Why: `Parameters` is an opaque JSON string, so a client cannot rely on an SDK to normalize it — it parses the blob by key. Anything that audits which targets a window task actually ran against (reading `targets[].targetKey` / `targets[].targetValues`) sees `None`/`KeyError` against the emulator and concludes the invocation had no target criteria, even though the invocation succeeded and did reach the tagged node. The surrounding behavior in this check — the `ValidationException` for six criteria, the five-criterion registration, the window execution reaching SUCCESS, the command reaching the tagged instance and its stdout — all matched, so this is the sole divergence.

Fix: the serializer that builds the `Parameters` JSON string for maintenance-window task invocations (the DescribeMaintenanceWindowExecutionTaskInvocations handler, or the state that records a task invocation's parameters when the window task is dispatched to Run Command). The target criteria must be emitted with the keys `targetKey` and `targetValues`, not the `Target` shape's `Key`/`Values`.

Note: no open issue covers this — 20261216T215252Z-ssm-8-net-new-divergences-run-command-invocations.md touches maintenance-window surface but does not carry this check's replay key.

Traces: ec2__ssm.window-target-with-six-tag-criteria-rejected-while-five-criteria-reach-the-tagged-instance

## Evidence
Check ec2__ssm.window-target-with-six-tag-criteria-rejected-while-five-criteria-reach-the-tagged-instance, assertion at line 203 of the check:

  sent = [(i["Status"], json.loads(i["Parameters"]).get("targets")) for i in invocations]
  assert sent == [("SUCCESS", [{"targetKey": c["Key"], "targetValues": c["Values"]} for c in six[:5]])]

Expected (AWS): [('SUCCESS', [{'targetKey': 'tag:<k1>', 'targetValues': ['<marker>']}, {'targetKey': 'tag:<k2>', 'targetValues': ['<marker>']}, ... 5 entries ...])]

Actual (emulator): [('SUCCESS', [{'Key': 'tag:<k1>', 'Values': ['<marker>']}, {'Key': 'tag:<k2>', 'Values': ['<marker>']}, {'Key': 'tag:<k3>', 'Values': ['<marker>']}, {'Key': 'tag:<k4>', 'Values': ['<marker>']}, {'Key': 'tag:<k5>', 'Values': ['<marker>']}])]

(The per-run tag key suffixes and the marker value are request-supplied; the diverging part is purely the object key names `Key`/`Values` vs `targetKey`/`targetValues`.) Status `SUCCESS` matched; no HTTP status or error code is involved.

## Steps to Reproduce
1. Create an IAM instance profile with AmazonSSMManagedInstanceCore and launch a t3.micro instance tagged with five tag keys all set to the same marker value; wait for DescribeInstanceInformation to report PingStatus Online.
2. Create an SSM maintenance window (Duration=1, Cutoff=0, AllowUnassociatedTargets=false) scheduled ~150 s out.
3. RegisterTargetWithMaintenanceWindow with ResourceType=INSTANCE and the five tag criteria, e.g. Targets=[{Key: 'tag:<k1>', Values: ['<marker>']}, ... 5 entries ...].
4. RegisterTaskWithMaintenanceWindow with TaskType=RUN_COMMAND, TaskArn=AWS-RunShellScript, Targets=[{Key: 'WindowTargetIds', Values: [<windowTargetId>]}], MaxConcurrency=1, MaxErrors=0, Priority=1.
5. Poll DescribeMaintenanceWindowExecutions until the execution reaches SUCCESS, then DescribeMaintenanceWindowExecutionTasks and DescribeMaintenanceWindowExecutionTaskInvocations for that task.
6. json.loads the invocation's Parameters and read ['targets']: the emulator yields objects keyed Key/Values; AWS yields objects keyed targetKey/targetValues.
