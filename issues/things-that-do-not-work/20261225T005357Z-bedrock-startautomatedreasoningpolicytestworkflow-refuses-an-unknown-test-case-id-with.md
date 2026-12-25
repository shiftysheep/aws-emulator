Issue-Source: trace-sweep-divergence
Issue-Trace: automated-reasoning-test-workflow-test-case-refusals
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: automated-reasoning-test-workflow-test-case-refusals
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|StartAutomatedReasoningPolicyTestWorkflow|4xx->4xx|$.message
Issue-Key: bedrock|StartAutomatedReasoningPolicyTestWorkflow|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: bedrock|StartAutomatedReasoningPolicyTestWorkflow|4xx->4xx|status
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 6dd5269968de6da05717ffc8f262f2f92ba496e5

# StartAutomatedReasoningPolicyTestWorkflow refuses an unknown test case id with 400 ValidationException about build-workflow status instead of 404 ResourceNotFoundException

> _Note: this issue was identified against the code base at commit `6dd5269968de6da05717ffc8f262f2f92ba496e5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAutomatedReasoningPolicyTestWorkflow

## Description
Cause 1 of 1: StartAutomatedReasoningPolicyTestWorkflow, asked to start a test workflow naming a testCaseIds entry the policy does not hold, is refused with the wrong status, the wrong error shape and an emulator-authored sentence about build-workflow state.

AWS: the operation POSTs to /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/test-workflows and models ResourceNotFoundException with httpError 404 alongside ValidationException (400), ResourceInUseException (400), AccessDeniedException (403), ThrottlingException (429) and InternalServerException (500) (Smithy: StartAutomatedReasoningPolicyTestWorkflow.errors; input member testCaseIds -> AutomatedReasoningPolicyTestCaseIdList, @length min 1 max 1). Per the recorded response, when a named test case id is not a test case of the addressed policy AWS answers HTTP 404 with the message 'Provided test case id <testCaseId> does not exist' — 'Provided test case id ' and ' does not exist' are the fixed text, and <testCaseId> is the offending value taken verbatim from the request's testCaseIds entry. The recorded step does NOT assert the error-shape header, so the requirement carried by the recording is the 404 status and that message; the model's 404-bearing shape for this operation is ResourceNotFoundException.

Emulator: it answers HTTP 400 with x-amzn-errortype: ValidationException and the message 'Build workflow: <buildWorkflowId> is not in COMPLETED status'. That is a different status family, a different error class and a sentence about a precondition AWS did not report: the emulator gates on the build workflow's status before it ever resolves the requested test case ids, so a request whose only fault is an unknown test case id never reaches the test-case existence check and is reported as a state problem on a different resource.

Why: a client that distinguishes 'you named something that does not exist' from 'the request was malformed' breaks here. SDK retry/classification logic sees a 400 ValidationException — a non-retryable request-shaping fault — instead of a 404 ResourceNotFoundException, so code that catches ResourceNotFoundException to create or re-list test cases never runs, and the message blames the build workflow rather than naming the bad test case id, so an operator cannot find the real fault from the error alone.

Fix: the StartAutomatedReasoningPolicyTestWorkflow handler's precondition ordering and refusal construction — resolve the requested testCaseIds against the policy's test cases and raise the 404-family not-found refusal for an unresolvable id before applying the build-workflow status gate, and word that refusal as AWS does rather than as the emulator's own state sentence.

Related open issues that do NOT cover this one: '20261217T070813Z-bedrock-identifier-refusals-return-the-generic-validation-template.md' and '20261223T164617Z-bedrock-error-responses-diverge-in-constraint-order-message.md' concern constraint-template wording on identifier refusals that already answer 400; this divergence is a wrong status family and a wrong precondition order on an existing-resource lookup.

Traces: automated-reasoning-test-workflow-test-case-refusals#task#4.

## Evidence
Fixture automated-reasoning-test-workflow-test-case-refusals, step task#4, operation StartAutomatedReasoningPolicyTestWorkflow.

Expected (recorded AWS response):
  status: 404
  $.message: 'Provided test case id LATE7FEE2XQZ does not exist'  ('Provided test case id ' + <testCaseId from the request> + ' does not exist')
  $headers.x-amzn-errortype: <shaped-not-asserted> (the model's 404 shape for this operation is ResourceNotFoundException)

Actual (emulator response):
  status: 400
  $.message: 'Build workflow: c2f64e64-96a3-436d-8d1a-4caab46cbdf7 is not in COMPLETED status'  (the uuid is a per-run generated id, not part of any requirement)
  $headers.x-amzn-errortype: 'ValidationException'

Replay verdict: mismatch; divergence key service=bedrock|StartAutomatedReasoningPolicyTestWorkflow|status=404->400|keys=$.message,$headers.x-amzn-errortype,status. Affected steps: automated-reasoning-test-workflow-test-case-refusals#task#4 (1).

## Steps to Reproduce
1. Replay the wire fixture corpus (trace set simparity-wire-aws-v1) against the emulator.
2. Take fixture 'automated-reasoning-test-workflow-test-case-refusals' and run it to step task#4: the fixture creates/imports an automated-reasoning policy, drives its build workflow, and then calls StartAutomatedReasoningPolicyTestWorkflow on POST /automated-reasoning-policies/{policyArn}/build-workflows/{buildWorkflowId}/test-workflows with a testCaseIds list naming one test case id that the policy does not hold.
3. Observe the emulator answers HTTP 400 with x-amzn-errortype: ValidationException and the message 'Build workflow: <buildWorkflowId> is not in COMPLETED status', where AWS answers HTTP 404 with 'Provided test case id <testCaseId> does not exist'.
