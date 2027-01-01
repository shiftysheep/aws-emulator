Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ssm.automation-refused-api-step-reports-verification-failure-details ssm.automation-api-step-failure-reports-the-api-error-and-skips-later-steps
Issue-Shape-Id: com.amazonaws.ssm#AmazonSSM
Issue-Key: ssm.automation-refused-api-step-reports-verification-failure-details|run#23|AssertionError|assert step.get("FailureDetails") == expected_details, (
Issue-Key: ssm.automation-api-step-failure-reports-the-api-error-and-skips-later-steps|run#25|AssertionError|assert details == {
Issue-Finder-Service: com.amazonaws.ssm#AmazonSSM
Issue-Trace-Services: com.amazonaws.ssm#AmazonSSM
Issue-Commit: 228252d7974de642c5bbc1e7dde3ddf107b0d1ac

# SSM Automation: a refused aws:executeAwsApi step reports FailureType "Action" with API diagnostics instead of "Verification" with only VerificationErrorMessage

> _Note: this issue was identified against the code base at commit `228252d7974de642c5bbc1e7dde3ddf107b0d1ac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomationExecution

## Description
Cause 1 of 1: when an aws:executeAwsApi step's call is refused by the target service, the step's FailureDetails classify and populate the failure differently from AWS.

AWS: Smithy (services/service-com-amazonaws-ssm-amazonssm) — StepExecution.FailureDetails is a FailureDetails{FailureStage, FailureType, Details:AutomationParameterMap}. FailureType is documented as one of "Action, Permission, Throttling, Verification, Internal" and FailureStage as one of "InputValidation, PreVerification, Invocation, PostVerification". For an aws:executeAwsApi step whose call is refused, Automation reports FailureStage "Invocation" with FailureType "Verification", and Details carries exactly one key, VerificationErrorMessage, whose single value is the SDK rendering of the refusal — fixed text "An error occurred (<ErrorCode>) when calling the <Api> operation: " followed by the service's message (empty for ParameterNotFound), with ErrorCode and Api taken from the refused call. No ServiceName/APIName/StatusCode/ExceptionMessage keys appear for this failure class. The step's FailureMessage carries that same cause, and the execution's FailureMessage equals the failed step's.

Emulator: the same step reports FailureStage "Invocation" but FailureType "Action", and Details carries five keys — VerificationErrorMessage (correct text), plus APIName ['GetParameter'], ServiceName ['ssm'], StatusCode ['400'] and ExceptionMessage [''] — i.e. the API-call diagnostic shape instead of the verification shape. Both failing checks show the identical structure, so this is one classifier/serializer, not two.

Why: a client that branches on FailureType ("Verification" means the step's own call was refused, "Action" means the action itself misbehaved) routes the failure to the wrong handler, and one that reads Details expecting a single VerificationErrorMessage sees unexpected keys; conversely anything asserting the absence of API diagnostics for this class breaks.

Fix: the Automation executor's step-failure classification and FailureDetails serializer for aws:executeAwsApi — classify a refused API call as Invocation/Verification and emit Details with VerificationErrorMessage only.

Traces: ssm.automation-refused-api-step-reports-verification-failure-details and ssm.automation-api-step-failure-reports-the-api-error-and-skips-later-steps (the second one asserts the same FailureDetails on a two-step runbook whose second step must stay Pending).

## Evidence
Expected FailureDetails: {'FailureStage': 'Invocation', 'FailureType': 'Verification', 'Details': {'VerificationErrorMessage': ['An error occurred (ParameterNotFound) when calling the GetParameter operation: ']}}
Actual FailureDetails: {'FailureStage': 'Invocation', 'FailureType': 'Action', 'Details': {'APIName': ['GetParameter'], 'ExceptionMessage': [''], 'ServiceName': ['ssm'], 'VerificationErrorMessage': ['An error occurred (ParameterNotFound) when calling the GetParameter operation: '], 'StatusCode': ['400']}}
Assertions: check_ssm_automation_refused_api_step_reports_verification_failure_details.py line 146; check_ssm_automation_api_step_failure_reports_the_api_error_and_skips_later_steps.py line 190.

## Steps to Reproduce
1. CreateDocument (DocumentType Automation, schemaVersion 0.3) with one aws:executeAwsApi step: inputs {Service: ssm, Api: GetParameter, Name: '{{Lookup}}'} and an output selector $.Parameter.Value; wait for Status Active.
2. StartAutomationExecution with Lookup set to a parameter name that does not exist.
3. Poll GetAutomationExecution until Failed and read StepExecutions[0].FailureDetails: FailureType is 'Action' with APIName/ServiceName/StatusCode/ExceptionMessage present, instead of 'Verification' with only VerificationErrorMessage.
