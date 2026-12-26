Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudcontrol__cloudformation.cloudcontrol-failed-stack-update-keeps-applied-termination-protection
Issue-Key: cloudcontrol__cloudformation.cloudcontrol-failed-stack-update-keeps-applied-termination-protection|run#15|AssertionError|assert (failed["OperationStatus"], failed.get("ErrorCode"), failed["Operation"]) == (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudcontrol#CloudApiService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 6e8ee8028264ec79c890c4340baf1ba74752e6e1

# cloudcontrol__cloudformation: a Cloud Control UpdateResource on AWS::CloudFormation::Stack that CloudFormation refuses on its template ends FAILED with ErrorCode InvalidRequest instead of GeneralServiceException

> _Note: this issue was identified against the code base at commit `6e8ee8028264ec79c890c4340baf1ba74752e6e1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateResource

## Description
One net-new root cause in Cloud Control's handler-failure classification for CloudFormation-backed resources.

Cause 1 of 1: the terminal ProgressEvent of an UpdateResource whose downstream CloudFormation call is refused for a template-format reason carries HandlerErrorCode `InvalidRequest`, where AWS carries `GeneralServiceException`.
Failing check ids: cloudcontrol__cloudformation.cloudcontrol-failed-stack-update-keeps-applied-termination-protection

AWS: Smithy (com.amazonaws.cloudcontrol) models ProgressEvent.ErrorCode as `HandlerErrorCode`, whose values include both `InvalidRequest` and `GeneralServiceException`. `InvalidRequest` is the code for a request the resource type's own contract rejects (a bad patch path, a value outside the schema); `GeneralServiceException` is the code for a failure the downstream AWS service returned to the handler. Recorded behavior: when UpdateResource on TypeName `AWS::CloudFormation::Stack` carries a patch whose `/TemplateBody` value CloudFormation itself refuses (the same body ValidateTemplate refuses with ValidationError "Template format error: Unrecognized resource types: [<type>]"), the request is accepted, the progress event settles `OperationStatus=FAILED`, `Operation=UPDATE`, and `ErrorCode=GeneralServiceException`, with StatusMessage being CloudFormation's own refusal message followed by the SDK request wrapper (the message text is fixed for that refusal class; the resource types inside the brackets, and the ids inside the wrapper, come from the request and the run).

Emulator: the same patch produces `OperationStatus=FAILED`, `Operation=UPDATE` (both correct) but `ErrorCode='InvalidRequest'`, and a StatusMessage that is exactly `Template format error: Unrecognized resource types: [AWS::Nope::Thing]` with nothing appended. The check asserts the code first and stops there, so the trailing SDK wrapper is the next thing the same check will assert once the code is right — fix both in one pass.

Why: a client that branches on HandlerErrorCode cannot tell a request it can repair (InvalidRequest — fix the patch) from a downstream service failure it must retry or escalate (GeneralServiceException). CDK/Cloud Control-based tooling classifies `InvalidRequest` as a permanent caller error and `GeneralServiceException` as a service-side failure, so the two take opposite remediation paths. Here the patch itself is well-formed Cloud Control input; it is CloudFormation that refused the template, so AWS reports a service exception.

Fix: the error-classification step of Cloud Control's UpdateResource handler for AWS::CloudFormation::Stack — the place that maps a downstream CloudFormation error onto ProgressEvent.ErrorCode. A failure raised by the downstream service call must map to GeneralServiceException; only refusals the resource-type contract itself raises keep InvalidRequest. The same step should wrap the downstream message in the SDK request detail rather than passing the bare sentence through.

Related open issue, not a duplicate: 20261216T220230Z-cloudformation-sqs-sqs-handler-failures-are-classified-invalidrequest.md reports the same misclassification for SQS resource handlers in CloudFormation; it carries SQS checks only and does not carry this replay key. Note also the resolved 20261121T195413Z-cloudcontrol-3-net-new-causes-downstream-handler-input.md, which moved cloudcontrol *input* refusals from GeneralServiceException to InvalidRequest — this cause is the complementary class and must not be fixed by flipping the mapping back globally.

Traces: cloudcontrol__cloudformation.cloudcontrol-failed-stack-update-keeps-applied-termination-protection (suite report, service heading `cloudcontrol__cloudformation`).

## Evidence
Check: cloudcontrol__cloudformation.cloudcontrol-failed-stack-update-keeps-applied-termination-protection [mismatch]

Assertion:
  assert (failed["OperationStatus"], failed.get("ErrorCode"), failed["Operation"]) == (
      "FAILED", "GeneralServiceException", "UPDATE"), f"the mixed patch ended {failed!r}"

Expected (AWS): OperationStatus='FAILED', ErrorCode='GeneralServiceException', Operation='UPDATE'
Actual (emulator): OperationStatus='FAILED', ErrorCode='InvalidRequest', Operation='UPDATE'

Full terminal ProgressEvent from the replay:
  {'TypeName': 'AWS::CloudFormation::Stack', 'Identifier': 'arn:aws:cloudformation:<region>:<account>:stack/<name>/<uuid>', 'RequestToken': '<uuid>', 'Operation': 'UPDATE', 'OperationStatus': 'FAILED', 'EventTime': <ts>, 'ResourceModel': '{"StackId":...,"EnableTerminationProtection":true,...}', 'StatusMessage': 'Template format error: Unrecognized resource types: [AWS::Nope::Thing]', 'ErrorCode': 'InvalidRequest'}

Message anatomy: 'Template format error: Unrecognized resource types: [' + <the unrecognized type names from the submitted template> + ']' is the fixed refusal text CloudFormation emits (the check pins it from ValidateTemplate in the same run); AWS appends the SDK request detail ' (Service: CloudFormation, Status Code: 400, Request ID: <id>)' after it, which the emulator omits. The next assertion in the same check is:
  assert failed.get("StatusMessage", "").startswith(validated[1] + " ")

Smithy (com.amazonaws.cloudcontrol#HandlerErrorCode) values: NotUpdatable, InvalidRequest, AccessDenied, UnauthorizedTaggingOperation, InvalidCredentials, AlreadyExists, NotFound, ResourceConflict, Throttling, ServiceLimitExceeded, NotStabilized, GeneralServiceException, ServiceInternalError, ServiceTimeout, NetworkFailure, InternalFailure.

## Steps to Reproduce
1. CreateResource TypeName='AWS::CloudFormation::Stack' with DesiredState naming a stack and a valid TemplateBody; wait for the progress event to reach SUCCESS. DescribeStacks shows CREATE_COMPLETE, EnableTerminationProtection=false.
2. Confirm the reference refusal: cloudformation.ValidateTemplate(TemplateBody=<body whose only resource Type is an unregistered type, e.g. AWS::Nope::Thing>) answers ValidationError 'Template format error: Unrecognized resource types: [AWS::Nope::Thing]'.
3. UpdateResource TypeName='AWS::CloudFormation::Stack', Identifier=<stack id>, PatchDocument=[{"op":"replace","path":"/EnableTerminationProtection","value":true},{"op":"replace","path":"/TemplateBody","value":<that broken body>}].
4. Poll GetResourceRequestStatus until the ProgressEvent leaves PENDING/IN_PROGRESS.
5. Observe ErrorCode='InvalidRequest'; AWS reports 'GeneralServiceException'. Observe StatusMessage carries only CloudFormation's bare sentence, with no ' (Service: ..., Status Code: ..., Request ID: ...)' suffix.
