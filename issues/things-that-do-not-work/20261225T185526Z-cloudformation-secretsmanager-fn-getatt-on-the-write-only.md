Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__secretsmanager.output-getatt-on-writeonly-secretstring-rejected
Issue-Key: cloudformation__secretsmanager.output-getatt-on-writeonly-secretstring-rejected|run#11|AssertionError|assert reasons == [expected_reason], (
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 2c780cac1411256b05005af57c8eb2a51d5ba088

# cloudformation__secretsmanager: Fn::GetAtt on the write-only AWS::SecretsManager::Secret SecretString rolls back with "Attribute 'SecretString' does not exist" instead of AWS's readonly-property-in-schema reason

> _Note: this issue was identified against the code base at commit `2c780cac1411256b05005af57c8eb2a51d5ba088`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the stack-level ROLLBACK_IN_PROGRESS reason CloudFormation records when a template Output does Fn::GetAtt on a property the resource type's schema declares write-only (createOnlyProperties/writeOnlyProperties, e.g. AWS::SecretsManager::Secret's SecretString) is the generic "attribute does not exist" sentence rather than AWS's distinct readonly-property-in-schema sentence.

AWS: recorded behavior only — the CloudFormation Smithy model types StackEvent.ResourceStatusReason only as a free-form string ("Success/failure message associated with the resource.") and models no reason vocabulary, so the requirement comes from the recording. AWS distinguishes two cases for Fn::GetAtt against a registry-backed resource type: an attribute that is not in the type's schema at all, and an attribute that IS a schema property but is not readable (write-only). For the second case CloudFormation does NOT say the attribute is missing; it puts, on the stack's own ROLLBACK_IN_PROGRESS event, the reason "Requested attribute <AttributeName> must be a readonly property in schema for <ResourceType>. Rollback requested by user." Fixed text: "Requested attribute ", " must be a readonly property in schema for ", ". Rollback requested by user." Variable parts taken from the request: <AttributeName> is the second argument of the template's Fn::GetAtt (here SecretString) and <ResourceType> is the Type of the resource it names (here AWS::SecretsManager::Secret). The stack ends ROLLBACK_COMPLETE, and the already-created secret is deleted by the rollback.

Emulator: the same template reaches ROLLBACK_COMPLETE, but the single stack ROLLBACK_IN_PROGRESS event carries the reason "Attribute 'SecretString' does not exist. Rollback requested by user." — i.e. the emulator routes every unreadable Fn::GetAtt attribute through its unknown-attribute path and never consults the resource type's schema to tell "not a property of this type" apart from "a write-only property of this type". The attribute name is also quoted ('SecretString') where AWS leaves it bare.

Why: a client diagnosing a failed deploy reads the rollback reason to decide what to change. AWS's sentence tells the author that SecretString IS a property of AWS::SecretsManager::Secret but is write-only, so the fix is to GetAtt a readable attribute (or Ref the secret). The emulator's sentence asserts the attribute does not exist on the type at all, pointing the author at a nonexistent typo or a missing schema; tooling and tests that match on the readonly-property wording (CDK/cfn-lint-style assertions, CI log scrapers, runbooks) see no match and either misreport the cause or fail outright. The two cases are also the only signal distinguishing a template bug from an unsupported attribute.

Fix: CloudFormation's Fn::GetAtt attribute resolution in the stack deployment/outputs path — where the resolver fails an attribute lookup it must first check the resource type's schema for a declared-but-not-readable (write-only) property and emit the readonly-property-in-schema reason for that case, keeping the "does not exist" reason only for attributes absent from the schema; the reason is then recorded verbatim on the stack's own ROLLBACK_IN_PROGRESS stack event (the emulator's stack-event reason writer).

Traces: cloudformation__secretsmanager.output-getatt-on-writeonly-secretstring-rejected. Note this is not covered by the open issue 20261129T054559Z-cloudformation-ec2-ec2-cloudformation-resource-schemas-omit-documented-fn-getatt.md, which is the inverse defect (EC2 type schemas omitting attributes AWS does expose); here the attribute is correctly absent from the readable set and only the reason classification is wrong.

## Evidence
Check cloudformation__secretsmanager.output-getatt-on-writeonly-secretstring-rejected, assertion at line 102:

AssertionError: expected one stack rollback reason 'Requested attribute SecretString must be a readonly property in schema for AWS::SecretsManager::Secret. Rollback requested by user.', got ["Attribute 'SecretString' does not exist. Rollback requested by user."]

Expected (AWS), on the single (<stack>, ROLLBACK_IN_PROGRESS) event:
  ResourceStatusReason = "Requested attribute SecretString must be a readonly property in schema for AWS::SecretsManager::Secret. Rollback requested by user."
Actual (emulator), same event:
  ResourceStatusReason = "Attribute 'SecretString' does not exist. Rollback requested by user."

Fixed text of the AWS message: "Requested attribute " + " must be a readonly property in schema for " + ". Rollback requested by user."
Values from the request: attribute name SecretString (second element of Fn::GetAtt: ["Secret", "SecretString"]); resource type AWS::SecretsManager::Secret (the Type of the logical resource "Secret").

The rest of the check passed: StackStatus reached ROLLBACK_COMPLETE, the event order Secret/CREATE_COMPLETE -> <stack>/ROLLBACK_IN_PROGRESS -> Secret/DELETE_COMPLETE -> <stack>/ROLLBACK_COMPLETE was observed, the rolled-back secret was absent from Secrets Manager, and the positive control (same template with {"Ref": "Secret"}) deployed to CREATE_COMPLETE with the ARN as its Output. Only the reason text diverged.

## Steps to Reproduce
1. CreateStack with TemplateBody:
   {"Resources": {"Secret": {"Type": "AWS::SecretsManager::Secret", "Properties": {"Name": "<unique-secret-name>", "SecretString": "placeholder-value"}}},
    "Outputs": {"Out": {"Value": {"Fn::GetAtt": ["Secret", "SecretString"]}}}}
2. Poll DescribeStacks by StackId until a terminal status; it is ROLLBACK_COMPLETE (correct).
3. DescribeStackEvents for that StackId and select the events whose LogicalResourceId equals the StackName and whose ResourceStatus is ROLLBACK_IN_PROGRESS; read ResourceStatusReason.
4. Observed: "Attribute 'SecretString' does not exist. Rollback requested by user."
   Expected: "Requested attribute SecretString must be a readonly property in schema for AWS::SecretsManager::Secret. Rollback requested by user."
5. Control: the identical template with Outputs.Out.Value = {"Ref": "Secret"} deploys to CREATE_COMPLETE (already correct).
