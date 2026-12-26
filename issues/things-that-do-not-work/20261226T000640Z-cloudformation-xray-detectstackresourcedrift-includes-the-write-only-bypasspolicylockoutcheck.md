Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__xray.deploy-xray-resource-policy-bypass-lockout-check-is-write-only-in-drift-detection
Issue-Key: cloudformation__xray.deploy-xray-resource-policy-bypass-lockout-check-is-write-only-in-drift-detection|run#14|AssertionError|assert got == ("IN_SYNC", model, model, []), (
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.xray#AWSXRay
Issue-Commit: 9c078bc5a892a6b5c287eec43c006244615a2bf9

# cloudformation__xray: DetectStackResourceDrift includes the write-only BypassPolicyLockoutCheck in ExpectedProperties for AWS::XRay::ResourcePolicy

> _Note: this issue was identified against the code base at commit `9c078bc5a892a6b5c287eec43c006244615a2bf9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DetectStackResourceDrift

## Description
ONE net-new root cause in CloudFormation's drift detection for AWS::XRay::ResourcePolicy. The failing check is listed by the replay report under `### cloudformation__xray` and is marked neither ALREADY FILED nor OWNED, so no open issue carries its replay key.

RELATED, NOT COVERING: open issue 20261217T040416Z-cloudformation-xray-5-net-new-causes-aws-xray.md lists this same check id under its Cause 3, but that cause is a DIFFERENT defect (`PropertyDifferences` absent from the StackResourceDrift — Issue-Key `...|run#13|KeyError|json.loads(drift["ActualProperties"]), drift["PropertyDifferences"]`). On this build PropertyDifferences IS now present and empty, and the check gets one statement further before failing on a different assertion (run#13 AssertionError on the expected/actual model), which is why the replay report does not mark it OWNED. The cause below is filed in its own right and that issue is named rather than relied on.

Cause 1 of 1: the drift model of a deployed AWS::XRay::ResourcePolicy carries the resource type's write-only property BypassPolicyLockoutCheck in ExpectedProperties.
AWS: Smithy (services/service-com-amazonaws-cloudformation-cloudformation/smithy-model/com-amazonaws-cloudformation-cloudformation.json) models DetectStackResourceDrift as input {StackName (required), LogicalResourceId (required)} -> required output StackResourceDrift, whose ExpectedProperties is documented as "A JSON structure that contains the expected property values of the stack resource, as defined in the stack template and any values specified as template parameters" and whose ActualProperties holds the values read back from the resource. The resource type reference (https://docs.aws.amazon.com/AWSCloudFormation/latest/TemplateReference/aws-resource-xray-resourcepolicy.html) declares BypassPolicyLockoutCheck as a write-only property of AWS::XRay::ResourcePolicy: X-Ray never reads it back, so CloudFormation drift detection leaves write-only properties OUT of BOTH the expected and the actual model and never produces a PropertyDifference for them. Recorded behavior: for a stack whose single Grant resource declares PolicyName, PolicyDocument and BypassPolicyLockoutCheck=true, DetectStackResourceDrift(LogicalResourceId='Grant') answers StackResourceDriftStatus 'IN_SYNC' with ExpectedProperties and ActualProperties BOTH equal to exactly {PolicyName, PolicyDocument} — the deployed document in the compact form X-Ray stores it — and PropertyDifferences []. After an out-of-band PutResourcePolicy changes the document, the same call answers 'MODIFIED' with ActualProperties {PolicyName, PolicyDocument: <changed>} and exactly one difference (PropertyPath '/PolicyDocument', DifferenceType 'NOT_EQUAL').
Emulator: ExpectedProperties is the raw template property bag INCLUDING the write-only flag — {'PolicyName': <name>, 'PolicyDocument': <document>, 'BypassPolicyLockoutCheck': True} — while ActualProperties is correctly {'PolicyName', 'PolicyDocument'}; the status is still 'IN_SYNC' and PropertyDifferences is []. So the two models the response publishes are not comparable to each other, and the expected model advertises a property the resource can never report.
Why: a client that diffs ExpectedProperties against ActualProperties itself — the documented way to interpret a drift result, and what console/drift tooling and compliance checks do — sees a phantom removed property (BypassPolicyLockoutCheck present on the expected side, absent on the actual side) on a resource CloudFormation itself calls IN_SYNC. Tooling that reconciles the two sides therefore reports drift that does not exist, or writes the write-only flag back into a remediation template; and since the emulator's own status/PropertyDifferences disagree with its own ExpectedProperties, a client cannot tell which side to trust.
Fix: the drift-model construction for AWS::XRay::ResourcePolicy in the DetectStackResourceDrift handler (the resource provider's drift/read-back projection): filter the resource type's write-only properties out of ExpectedProperties the same way they are already filtered out of ActualProperties, before the two are compared and serialized. No status or error code changes — the response is a 200 in both AWS and the emulator.
Traces: cloudformation__xray.deploy-xray-resource-policy-bypass-lockout-check-is-write-only-in-drift-detection.

## Evidence
Check cloudformation__xray.deploy-xray-resource-policy-bypass-lockout-check-is-write-only-in-drift-detection — suite verdict `mismatch`.

Sequence: CreateStack with one resource `Grant` of type AWS::XRay::ResourcePolicy {PolicyName: <unique name>, PolicyDocument: Fn::Sub of a one-statement SNS tracing grant, BypassPolicyLockoutCheck: true}; the stack reaches CREATE_COMPLETE and ListResourcePolicies reports exactly one policy under the name with the deployed document (both asserts passed). Then DetectStackResourceDrift(StackName=<stack id>, LogicalResourceId='Grant').

Expected (AWS): (StackResourceDriftStatus, ExpectedProperties, ActualProperties, PropertyDifferences) == ('IN_SYNC', {'PolicyName': <name>, 'PolicyDocument': <deployed document>}, the SAME dict, []).

Actual (emulator), from the replay assertion:
  ('IN_SYNC',
   {'PolicyName': 'sim2real-xsvc-p-<id>', 'PolicyDocument': '{"Version":"2012-10-17","Statement":[{"Sid":"TopicSegments","Effect":"Allow","Principal":{"Service":"sns.amazonaws.com"},"Action":"xray:PutTraceSegments","Resource":"*","Condition":{"StringEquals":{"aws:SourceAccount":"<account>"}}}]}', 'BypassPolicyLockoutCheck': True},
   {'PolicyName': 'sim2real-xsvc-p-<id>', 'PolicyDocument': '<same document>'},
   [])
  AssertionError: drift of the deployed policy (...), expected IN_SYNC without the write-only flag.

The policy name, account id and document text above are this run's values filling the template; the requirement is structural: ExpectedProperties must contain exactly the non-write-only template properties of the resource (here PolicyName and PolicyDocument) and must equal ActualProperties when the status is IN_SYNC. PropertyDifferences is now present and empty (the earlier KeyError defect of 20261217T040416Z-cloudformation-xray-5-net-new-causes-aws-xray.md cause 3 no longer reproduces); only ExpectedProperties diverges.

## Steps to Reproduce
1. git_clone, then run_behavioral_suite (it builds and boots the emulator); bootstrap_signal is false and cloudformation/xray are answering.
2. cloudformation.CreateStack with TemplateBody {"AWSTemplateFormatVersion": "2010-09-09", "Resources": {"Grant": {"Type": "AWS::XRay::ResourcePolicy", "Properties": {"PolicyName": "<unique-name>", "PolicyDocument": {"Fn::Sub": "<compact SNS xray:PutTraceSegments grant using ${AWS::AccountId}>"}, "BypassPolicyLockoutCheck": true}}}}; wait for CREATE_COMPLETE.
3. xray.ListResourcePolicies — confirm one policy under <unique-name> with the deployed document.
4. cloudformation.DetectStackResourceDrift(StackName=<stack id>, LogicalResourceId="Grant").
5. Observe StackResourceDrift.ExpectedProperties parses to {"PolicyName", "PolicyDocument", "BypassPolicyLockoutCheck": true} while ActualProperties parses to {"PolicyName", "PolicyDocument"} — AWS omits the write-only BypassPolicyLockoutCheck from both, so the two models are identical and the status IN_SYNC is self-consistent.
6. Re-replay cloudformation__xray.deploy-xray-resource-policy-bypass-lockout-check-is-write-only-in-drift-detection to confirm the fix (the check then goes on to assert the MODIFIED drift after an out-of-band PutResourcePolicy and the stack delete).
