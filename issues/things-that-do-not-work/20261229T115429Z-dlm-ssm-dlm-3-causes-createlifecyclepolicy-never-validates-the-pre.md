Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: dlm__ssm.script-policy-automation-document-rejected dlm__ssm.script-policy-document-without-script-values-rejected dlm__ssm.script-policy-missing-document-rejected
Issue-Key: dlm__ssm.script-policy-automation-document-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected CreateLifecyclePolicy to be refused, it returned {result!r}")
Issue-Key: dlm__ssm.script-policy-document-without-script-values-rejected|_refusal#12|AssertionError|raise AssertionError(f"expected CreateLifecyclePolicy to be refused, it returned {result!r}")
Issue-Key: dlm__ssm.script-policy-missing-document-rejected|_refusal#9|AssertionError|raise AssertionError(f"expected CreateLifecyclePolicy to be refused, it returned {result!r}")
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.dlm#dlm_20180112 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 938a2846b8285290b255d7361558474bef6af9f1

# dlm: 3 causes — CreateLifecyclePolicy never validates the pre/post-script ExecutionHandler document (type, allowedValues, existence)

> _Note: this issue was identified against the code base at commit `938a2846b8285290b255d7361558474bef6af9f1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLifecyclePolicy

## Description
Three net-new causes, all in the same unimplemented check: the DLM CreateLifecyclePolicy handler stores Schedules[].CreateRule.Scripts[].ExecutionHandler without resolving or inspecting the SSM document it names. Each of the three rejections AWS performs is modelled as HTTP 400 `InvalidRequestException` (Smithy com-amazonaws-dlm: CreateLifecyclePolicy errors include InvalidRequestException, client, HTTP 400); the message texts are recorded behavior and share the fixed prefix `The following parameter(s) are invalid: `, with the braces-wrapped values taken from the request (`{<documentName>}` from ExecutionHandler, `{AWS_SYSTEMS_MANAGER}` from ExecutionHandlerService, `{<scheduleName>}` from the schedule's Name).

Cause 1 of 3: an Automation document is accepted as an ExecutionHandler.
AWS: refused with `InvalidRequestException` / `The following parameter(s) are invalid: Document type {Automation} for ExecutionHandler {<documentName>} for ExecutionHandlerService {AWS_SYSTEMS_MANAGER} in CreateRule.Scripts for Schedule {<scheduleName>}. The specified SSM document must have a document type of 'Command'.` Fixed text is every word outside the braces; the variable parts are the document's actual DocumentType, the document name, the handler service and the schedule name.
Emulator: HTTP 200 with a PolicyId.
Why: only a Command document can be run as a snapshot hook; the client stores a policy whose hook can never execute.
Fix: the ExecutionHandler document-type check in the DLM CreateLifecyclePolicy validation.
Traces: dlm__ssm.script-policy-automation-document-rejected.

Cause 2 of 3: a Command document that does not declare `parameters.command.allowedValues` is accepted.
AWS: refused with `InvalidRequestException` / `The following parameter(s) are invalid: ExecutionHandler {<documentName>} for ExecutionHandlerService {AWS_SYSTEMS_MANAGER} in CreateRule.Scripts for Schedule {<scheduleName>}. The specified SSM document must provide allowed values in {parameters.command.allowedValues}. Refer to the user guide for more information.`
Emulator: HTTP 200 with a PolicyId.
Why: DLM drives the hook through the document's `command` parameter and requires its allowed values to contain the lifecycle phases; without the check the policy is accepted and the hook is unrunnable.
Fix: the ExecutionHandler document-content check in the same validation path (inspect the resolved document's `parameters.command.allowedValues`).
Traces: dlm__ssm.script-policy-document-without-script-values-rejected.

Cause 3 of 3: an ExecutionHandler naming no document at all is accepted.
AWS: refused with `InvalidRequestException` / `The following parameter(s) are invalid: ExecutionHandler {<documentName>} for ExecutionHandlerService {AWS_SYSTEMS_MANAGER} in CreateRule.Scripts for Schedule {<scheduleName>}. The specified SSM document does not exist.`, and GetLifecyclePolicies lists nothing.
Emulator: HTTP 200 with a PolicyId and the policy is listed.
Why: the most basic existence check on a cross-service reference is missing, so a typo'd runbook name is stored as a working policy.
Fix: resolve the ExecutionHandler document before storing the policy in the DLM CreateLifecyclePolicy handler.
Traces: dlm__ssm.script-policy-missing-document-rejected.

## Evidence
Cause 1: `expected CreateLifecyclePolicy to be refused, it returned 'policy-0000000000000002'`; expected code InvalidRequestException with "...Document type {Automation} for ExecutionHandler {<doc>} ... must have a document type of 'Command'."
Cause 2: `expected CreateLifecyclePolicy to be refused, it returned 'policy-0000000000000001'`; expected InvalidRequestException with "...must provide allowed values in {parameters.command.allowedValues}. Refer to the user guide for more information."
Cause 3: `expected CreateLifecyclePolicy to be refused, it returned 'policy-0000000000000001'`; expected InvalidRequestException with "...The specified SSM document does not exist." and GetLifecyclePolicies listing no policy for the target tag.

## Steps to Reproduce
For each cause, call dlm:CreateLifecyclePolicy with ResourceTypes=['INSTANCE'], a valid ExecutionRoleArn, and Schedules=[{'Name': '<schedule>', 'CreateRule': {'Scripts': [{'ExecutionHandler': <doc>, 'ExecutionHandlerService': 'AWS_SYSTEMS_MANAGER', ...}], ...}, 'RetainRule': {...}}], where <doc> is:
1. an SSM document of DocumentType 'Automation';
2. a Command document whose content has no parameters.command.allowedValues;
3. a name for which no SSM document exists.
Each must answer HTTP 400 InvalidRequestException with the message above and store nothing; the emulator returns a PolicyId in all three cases.
