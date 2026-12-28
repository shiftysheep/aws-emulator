Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__ec2.proactive-evaluation-of-live-subnet-with-text-boolean-rejected
Issue-Key: config__ec2.proactive-evaluation-of-live-subnet-with-text-boolean-rejected|_refusal#17|AssertionError|raise AssertionError(f"the evaluation was accepted: {result!r}")
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.ec2#AmazonEC2
Issue-Commit: d5cc7b2d092eb4b58cf48fa0b659dc2e39efc931

# config: StartResourceEvaluation does not validate ResourceConfiguration against the CloudFormation resource schema — a PROACTIVE AWS::EC2::Subnet evaluation with MapPublicIpOnLaunch as text is accepted instead of refused InvalidParameterValueException

> _Note: this issue was identified against the code base at commit `d5cc7b2d092eb4b58cf48fa0b659dc2e39efc931`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartResourceEvaluation

## Description
ONE net-new root cause, grounded in a failing behavioral check under service heading `config__ec2`. ONE CAUSE must be closed before submitting.

Not covered by an open issue. Nearest neighbours checked: 20261216T225905Z-config-five-net-new-write-path-and-limit.md (its Cause 5) covers only GetResourceEvaluationSummary echoing ResourceConfigurationSchemaType back in ResourceDetails, and 20261216T061934Z-config-2-net-new-causes-conformance-pack-deployment.md covers the ResourceEvaluationId SHAPE — neither covers whether the submitted ResourceConfiguration is validated against the declared resource type's CloudFormation schema at all. The resolved issue 20261023T140058Z-config-resource-evaluation-surface-wrong-terminal-status-compliance.md covers terminal Status/Compliance of an ACCEPTED evaluation, a different concern; this check fails on an acceptance, not on a refusal, so it is not a reopen of it.

--- Cause 1 of 1: StartResourceEvaluation accepts a ResourceConfiguration that does not conform to the CloudFormation schema of its ResourceType.
AWS: when ResourceDetails.ResourceConfigurationSchemaType is CFN_RESOURCE_SCHEMA, the JSON in ResourceDetails.ResourceConfiguration is type-checked against the CloudFormation resource schema for ResourceDetails.ResourceType before any evaluation is started. A member whose schema type is boolean, supplied as a JSON string (here AWS::EC2::Subnet's MapPublicIpOnLaunch sent as the text "false" rather than the boolean false), fails that check: the call is refused HTTP 400 with error code `InvalidParameterValueException` and the message "The provided resource configuration doesn't match the CloudFormation Schema for AWS::EC2::Subnet resource type." In that message the fixed text is "The provided resource configuration doesn't match the CloudFormation Schema for " ... " resource type."; the only variable part is the submitted ResourceDetails.ResourceType, interpolated verbatim (AWS::EC2::Subnet here). No evaluation is recorded: ListResourceEvaluations filtered on that EvaluationContextIdentifier stays empty, and resubmitting the SAME request in the SAME context with the member as a real boolean is then accepted and listed. Smithy: StartResourceEvaluation models InvalidParameterValueException (errorKind client, httpError 400); ResourceDetails = {ResourceId (required), ResourceType (required), ResourceConfiguration (required), ResourceConfigurationSchemaType (optional enum, CFN_RESOURCE_SCHEMA)}. The per-type CloudFormation schema and the exact message are recorded behavior.
Emulator: answers HTTP 200 and mints a ResourceEvaluationId for the malformed configuration — it never consults the resource type's CloudFormation schema, so ResourceConfigurationSchemaType=CFN_RESOURCE_SCHEMA has no effect on validation. The configuration body is stored and evaluated as-is.
Why: a client using proactive evaluation as a pre-deployment gate submits a configuration AWS would reject outright and is told the evaluation started. It then polls an evaluation that in AWS does not exist, and a malformed configuration (string where the schema requires a boolean) is graded COMPLIANT instead of being refused — the gate passes resources AWS would have blocked at submission. The refused evaluation also wrongly appears in ListResourceEvaluations for that context, so the context's listing diverges from AWS for every later call in it.
Fix: StartResourceEvaluation's input validation (the operation's handler in the configservice crate) — when ResourceConfigurationSchemaType is CFN_RESOURCE_SCHEMA, validate the parsed ResourceConfiguration against the CloudFormation resource schema for ResourceType (member presence and JSON type at minimum) and refuse with the 400/InvalidParameterValueException and the message above, writing NO evaluation record before the check passes.
Traces: config__ec2.proactive-evaluation-of-live-subnet-with-text-boolean-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout: 201/237 passed, bootstrap_signal false (the `config` service answered 179/199 checks, so it was serving; EC2 created the VPC and subnet, and the positive control evaluation in this very check succeeded).

Cause 1 — config__ec2.proactive-evaluation-of-live-subnet-with-text-boolean-rejected [mismatch]:
  Positive control (passes): StartResourceEvaluation(EvaluationMode='PROACTIVE', EvaluationContext={'EvaluationContextIdentifier': <good ctx>}, ResourceDetails={'ResourceId': <subnet id>, 'ResourceType': 'AWS::EC2::Subnet', 'ResourceConfiguration': json.dumps({VpcId, CidrBlock, AvailabilityZone, MapPublicIpOnLaunch: false}), 'ResourceConfigurationSchemaType': 'CFN_RESOURCE_SCHEMA'}) -> accepted, summary echoes the submitted ResourceId/ResourceConfiguration, listing shows exactly that one evaluation.
  The one break: the identical request with MapPublicIpOnLaunch=json.dumps(false), i.e. the string "false" instead of the boolean, in a fresh EvaluationContextIdentifier.
  expected: HTTP 400 ('InvalidParameterValueException', "The provided resource configuration doesn't match the CloudFormation Schema for AWS::EC2::Subnet resource type.") and ListResourceEvaluations(Filters={'EvaluationContextIdentifier': <bad ctx>}) == []
  got:      HTTP 200 with a ResourceEvaluationId —
    File "check_config__ec2_proactive_evaluation_of_live_subnet_with_text_boolean_rejected.py", line 127, in run
      got = _refusal(lambda: start(as_text, bad_context))
    File "check_config__ec2_proactive_evaluation_of_live_subnet_with_text_boolean_rejected.py", line 43, in _refusal
      raise AssertionError(f"the evaluation was accepted: {result!r}")
    AssertionError: the evaluation was accepted: '0d257623-e6fc-4cb3-a9f0-478f552523fd-34d7e1943ba'

The evaluation id, the subnet/VPC ids, the availability zone and the ctx.unique_name context identifiers are per-run values and are not part of any requirement; the requirement is the 400 status, the `InvalidParameterValueException` code, the message template above with ResourceType interpolated, and that no evaluation is recorded in the refused context.

Model grounding (services/service-com-amazonaws-configservice-starlingdoveservice/smithy-model/com-amazonaws-configservice-starlingdoveservice.json): StartResourceEvaluation input ResourceDetails (required), EvaluationMode (required, enum DETECTIVE|PROACTIVE), EvaluationContext, EvaluationTimeout @range 0..3600, ClientToken @length 64..256; errors IdempotentParameterMismatch and InvalidParameterValueException, both client/httpError 400.

## Steps to Reproduce
1. git_clone the repo; build and boot the emulator; replay simparity-behavioral-aws-v1.
2. Create a VPC (10.42.0.0/16) and a subnet (10.42.1.0/24) in it; wait for subnet_available; DescribeSubnets confirms MapPublicIpOnLaunch is false.
3. Positive control: StartResourceEvaluation(EvaluationMode='PROACTIVE', EvaluationContext={'EvaluationContextIdentifier': <ctx A>}, ResourceDetails={ResourceId: <subnet id>, ResourceType: 'AWS::EC2::Subnet', ResourceConfiguration: JSON with MapPublicIpOnLaunch as the boolean false, ResourceConfigurationSchemaType: 'CFN_RESOURCE_SCHEMA'}) — must be accepted and listed under ctx A.
4. Repeat the identical call in a fresh context <ctx B> with MapPublicIpOnLaunch as the STRING "false" — must be refused HTTP 400 InvalidParameterValueException with "The provided resource configuration doesn't match the CloudFormation Schema for AWS::EC2::Subnet resource type." (ResourceType interpolated), and ListResourceEvaluations(Filters={'EvaluationContextIdentifier': <ctx B>}) must stay [].
5. Resubmit the boolean form in <ctx B> — must be accepted, and ctx B must then list exactly that one evaluation.
6. Re-replay config__ec2.proactive-evaluation-of-live-subnet-with-text-boolean-rejected to confirm the fix.
