Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dlm__iam__ssm.script-policy-role-without-document-read-rejected
Issue-Key: dlm__iam__ssm.script-policy-role-without-document-read-rejected|_refused#24|AssertionError|raise AssertionError(f"expected the create to be refused, it returned {result!r}")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.dlm#dlm_20180112 com.amazonaws.iam#AWSIdentityManagementV20100508 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# dlm: CreateLifecyclePolicy accepts a pre/post script whose ExecutionHandler document the policy role cannot read

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLifecyclePolicy

## Description
Cause 1 of 1: the pre/post-script ExecutionHandler is not checked against the policy's ExecutionRoleArn.

AWS: CreateLifecyclePolicy whose PolicyDetails.Schedules[].CreateRule.Scripts[].ExecutionHandler names an SSM document the given ExecutionRoleArn cannot `ssm:GetDocument` is refused with HTTP 400 `InvalidRequestException` and the message `Unable to use ARN {<executionRoleArn>} to perform SSM.GetDocument on document {<documentName>}.`, and no policy is created. Smithy (com-amazonaws-dlm): CreateLifecyclePolicy models InvalidRequestException (client, HTTP 400); the role-read precondition is recorded behavior only. Message fixed text: `Unable to use ARN {`, `} to perform SSM.GetDocument on document {`, `}.`; the variable parts are the role ARN from the request's ExecutionRoleArn and the document name from the request's ExecutionHandler.
Emulator: returns 200 with a PolicyId (`policy-0000000000000002`) and the policy is listed by GetLifecyclePolicies.
Why: DLM is the component that proves, at create time, that the lifecycle role can actually run the hook. A client gets a policy that AWS would have refused, and the failure is deferred to a snapshot window where the pre-script silently cannot be fetched — the exact class of misconfiguration this refusal exists to surface.
Fix: the Scripts/ExecutionHandler validation in the DLM CreateLifecyclePolicy handler, which must resolve the document as the request's ExecutionRoleArn (not as the caller) before the policy is stored.
Traces: dlm__iam__ssm.script-policy-role-without-document-read-rejected.

## Evidence
Expected: ('InvalidRequestException', 'Unable to use ARN {<executionRoleArn>} to perform SSM.GetDocument on document {<documentName>}.') with GetLifecyclePolicies listing nothing for the target tag.
Actual: `expected the create to be refused, it returned 'policy-0000000000000002'` — HTTP 200 and a stored policy.

## Steps to Reproduce
1. iam:CreateRole a DLM execution role whose policy does NOT allow ssm:GetDocument on the document below.
2. ssm:CreateDocument a Command document usable as a pre/post script ExecutionHandler.
3. dlm:CreateLifecyclePolicy with ResourceTypes=['INSTANCE'], ExecutionRoleArn=<that role>, and Schedules[].CreateRule.Scripts=[{'ExecutionHandler': <document>, 'ExecutionHandlerService': 'AWS_SYSTEMS_MANAGER', ...}].
4. Expect HTTP 400 InvalidRequestException; the emulator returns a PolicyId and GetLifecyclePolicies lists the policy.
