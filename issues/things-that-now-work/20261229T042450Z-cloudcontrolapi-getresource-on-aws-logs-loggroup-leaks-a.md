Issue-Source: trace-sweep-divergence
Issue-Trace: cloudcontrol-log-group-read-and-patch
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cloudcontrol-log-group-read-and-patch
Issue-Shape-Id: com.amazonaws.cloudcontrol#CloudApiService
Issue-Key: cloudcontrolapi|GetResource|2xx->2xx|$.ResourceDescription.Properties
Issue-Finder-Service: com.amazonaws.cloudcontrol#CloudApiService
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService
Issue-Commit: 7df03f160164070f74b6d785299c3ace745f97db

# cloudcontrolapi: GetResource on AWS::Logs::LogGroup leaks a LogGroupArn property that the resource type schema does not declare

> _Note: this issue was identified against the code base at commit `7df03f160164070f74b6d785299c3ace745f97db`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResource

## Description
One net-new root cause in the cloudcontrolapi wire surface.

=== Cause 1 of 1: the Cloud Control read model for AWS::Logs::LogGroup carries an extra LogGroupArn member ===

AWS: Smithy: GetResource input is TypeName (@required, pattern ^[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}::[A-Za-z0-9]{2,64}$) + Identifier (@required); output is ResourceDescription, whose Properties member is the resource's read model serialized as a JSON document. Which members that document may contain is fixed by the resource type's schema, not by the underlying service API: Cloud Control projects exactly the properties the registered AWS::Logs::LogGroup schema declares. For a log group created with a retention setting, the recorded read model is {FieldIndexPolicies, RetentionInDays, BearerTokenAuthenticationEnabled, LogGroupClass, LogGroupName, Arn, DeletionProtectionEnabled, DataProtectionPolicy} — the ARN appears once, under the schema's read-only `Arn` property, in the CloudWatch Logs log-group ARN form ending in ":*" (arn:aws:logs:<region>:<account>:log-group:<LogGroupName>:*). There is no `LogGroupArn` property in that schema.

Emulator: GetResource(TypeName="AWS::Logs::LogGroup", Identifier=<log group name>) answers 200 with every expected member present and correct, plus one member AWS never emits: "LogGroupArn": "arn:aws:logs:<region>:<account>:log-group:<LogGroupName>" — the same ARN again, this time WITHOUT the trailing ":*". Hypothesis: the read handler serializes the emulator's internal CloudWatch Logs log-group record straight through, so the Logs DescribeLogGroups-era field `logGroupArn` (which that API really does return alongside `arn`) is pascal-cased into the Cloud Control read model instead of being filtered to the resource type schema's property set. The same extra member is returned on the post-patch reads as well, so it is not a staleness artifact. Only the member set differs; property ordering inside the JSON document is not a requirement.

Why: a client that round-trips the read model — the documented Cloud Control workflow of GetResource, edit, then UpdateResource/CreateResource with that document as DesiredState — submits a DesiredState containing a property the type schema does not declare, which real Cloud Control refuses with ValidationException ("Model validation failed (#: extraneous key [LogGroupArn] is not permitted)"). Drift detection and template generation built on the read model likewise see a property that exists in no schema, and a consumer reading the ARN out of the model can pick up the ":*"-less variant, which is not the ARN AWS publishes for a log group resource.

Fix: the Cloud Control GetResource read handler / read-model projection for AWS::Logs::LogGroup (the mapping from internal CloudWatch Logs log-group state to ResourceDescription.Properties) must emit only the properties declared by the registered resource type schema and must publish the ARN solely as the read-only `Arn` property; the internal `logGroupArn`/`LogGroupArn` field must not be projected.

Traces: cloudcontrol-log-group-read-and-patch#task#3 (representative), with the same cluster also failing at task#6 and task#8 of the same fixture.

Not covered by an existing open issue: 20261222T171506Z-cloudcontrol-cloudformation-6-net-new-causes-guardhook-createresource.md covers read models for AWS::IAM::Role (missing RoleName), AWS::ElasticLoadBalancingV2::LoadBalancer (missing Subnets) and AWS::EC2::RouteTable (refused as NotFound) — all MISSING or refused data, none of them AWS::Logs::LogGroup and none about an EXTRA property; 20261217T020047Z-cloudcontrol-cloudformation-logs-the-type-registry-exposes-no.md covers the type registry's IMMUTABLE public types and the schemas' handlers block; 20261102T095426Z-cloudcontrol-9-net-new-causes-desiredstate-patchdocument-are.md covers DesiredState/PatchDocument validation on the write path, not the read model.

## Evidence
Wire replay of simparity-wire-aws-v1 against this build: 261 steps, 258 passed, 3 mismatched; the 3 mismatches are one cluster.

Fixture cloudcontrol-log-group-read-and-patch, steps task#3 / task#6 / task#8, operation GetResource (service cloudcontrolapi).
Verdict: mismatch. Expected status 200, actual status 200 — the divergence is in the body at $.ResourceDescription.Properties.

expected Properties:
  {"FieldIndexPolicies":[],"RetentionInDays":7,"BearerTokenAuthenticationEnabled":false,"LogGroupClass":"STANDARD","LogGroupName":"<log group name>","Arn":"arn:aws:logs:<region>:<account>:log-group:<log group name>:*","DeletionProtectionEnabled":false,"DataProtectionPolicy":{}}

actual Properties:
  {"LogGroupName":"<log group name>","Arn":"arn:aws:logs:<region>:<account>:log-group:<log group name>:*","LogGroupArn":"arn:aws:logs:<region>:<account>:log-group:<log group name>","LogGroupClass":"STANDARD","RetentionInDays":7,"DataProtectionPolicy":{},"FieldIndexPolicies":[],"DeletionProtectionEnabled":false,"BearerTokenAuthenticationEnabled":false}

The log group name, region and account id above are per-run/per-environment values; the requirement is the member SET: every expected member with its expected value, and no "LogGroupArn" member.

## Steps to Reproduce
1. Replay the wire fixture cloudcontrol-log-group-read-and-patch and inspect step task#3 (the same mismatch recurs at task#6 and task#8).
2. By hand: create a CloudWatch Logs log group with RetentionInDays=7 (directly, or via cloudcontrol CreateResource with TypeName="AWS::Logs::LogGroup").
3. Call cloudcontrol GetResource(TypeName="AWS::Logs::LogGroup", Identifier="<log group name>") and json.loads(ResourceDescription.Properties).
4. Observe the extra "LogGroupArn" key (the log-group ARN without the trailing ":*") alongside the schema's "Arn"; AWS returns only "Arn".
5. Feed that document back as DesiredState to cloudcontrol UpdateResource/CreateResource to see the round-trip break on the undeclared property.
