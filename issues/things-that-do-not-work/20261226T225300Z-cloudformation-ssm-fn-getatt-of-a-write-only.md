Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ssm.output-getatt-on-writeonly-ssm-parameter-property-rejected
Issue-Key: cloudformation__ssm.output-getatt-on-writeonly-ssm-parameter-property-rejected|run#11|AssertionError|assert reasons == [expected_reason], (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ssm#AmazonSSM
Issue-Commit: e5b75d94b84fe70f5930d0a4a5fa65f80f473f5d

# cloudformation__ssm: Fn::GetAtt of a write-only resource property is refused with an emulator-authored 'must be a readonly property in schema' reason instead of CloudFormation's "Attribute '<name>' does not exist."

> _Note: this issue was identified against the code base at commit `e5b75d94b84fe70f5930d0a4a5fa65f80f473f5d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause in CloudFormation's attribute resolution, grounded in a failing behavioral check of cloudformation__ssm. No open cloudformation__ssm issue carries this replay key (the nearest, 20261216T215252Z-cloudformation-ssm-2-net-new-divergences-patchbaseline-create.md, is about a PatchBaseline CREATE_FAILED reason prefix, not about GetAtt on a write-only property).

Cause 1 of 1: the rollback reason for an Output whose Fn::GetAtt names a property the resource type does not expose as an attribute is worded in the emulator's own schema vocabulary.
AWS: a template whose Outputs resolve Fn::GetAtt [<logical id>, <property>] for a write-only property of AWS::SSM::Parameter (for example 'Description', which the resource type accepts as a property but does not publish as an attribute) fails the stack, which rolls back, and the stack-level rollback reason is CloudFormation's fixed sentence for an unknown attribute followed by the rollback clause: "Attribute '<attribute name>' does not exist. Rollback requested by user." The fixed text is "Attribute '" ... "' does not exist. Rollback requested by user."; the only variable part is the attribute name taken verbatim from the template's Fn::GetAtt. Recorded behavior only for the exact clause ordering — the Smithy model carries no message text, it models only ResourceStatusReason as a free string.
Emulator: the stack does roll back, but the single rollback reason reads 'Requested attribute Description must be a readonly property in schema for AWS::SSM::Parameter. Rollback requested by user.' — a sentence no CloudFormation stack ever produces, naming the emulator's internal resource-schema concept ('must be a readonly property in schema') and the resource type instead of stating that the attribute does not exist.
Why: this reason is the only thing a client gets back when a template asks for an attribute that does not exist, and it is what CI output, console tooling and anyone grepping events keys off. A client matching CloudFormation's documented wording (or a test asserting it) treats the failure as an unknown error class, and the message points at a schema property-classification that AWS does not expose, so it cannot be acted on by fixing the template's GetAtt.
Fix: the CloudFormation template attribute-resolution step that refuses an Fn::GetAtt against a non-attribute property, and the reason text it hands to the stack-rollback event — it must emit "Attribute '<name>' does not exist." with the attribute name from the request, not a schema-classification sentence.
Traces: cloudformation__ssm.output-getatt-on-writeonly-ssm-parameter-property-rejected.

## Evidence
Check cloudformation__ssm.output-getatt-on-writeonly-ssm-parameter-property-rejected, verdict [mismatch]:
  AssertionError: expected one stack rollback reason "Attribute 'Description' does not exist. Rollback requested by user.", got ['Requested attribute Description must be a readonly property in schema for AWS::SSM::Parameter. Rollback requested by user.']
Expected: exactly one rollback reason, "Attribute 'Description' does not exist. Rollback requested by user." — fixed text with the attribute name ('Description' here) copied from the template's Fn::GetAtt.
Actual: 'Requested attribute Description must be a readonly property in schema for AWS::SSM::Parameter. Rollback requested by user.'

## Steps to Reproduce
1. CreateStack with a template whose Resources.Param is an AWS::SSM::Parameter (Type String, a Value, and a Description), and whose Outputs publish {"Value": {"Fn::GetAtt": ["Param", "Description"]}} — Description is a write-only property of that resource type.
2. Poll DescribeStacks until the stack settles; it reaches ROLLBACK_COMPLETE.
3. Page DescribeStackEvents and read the stack-level rollback ResourceStatusReason.
4. The reason is 'Requested attribute Description must be a readonly property in schema for AWS::SSM::Parameter. Rollback requested by user.' instead of "Attribute 'Description' does not exist. Rollback requested by user."
5. Or replay check cloudformation__ssm.output-getatt-on-writeonly-ssm-parameter-property-rejected.
