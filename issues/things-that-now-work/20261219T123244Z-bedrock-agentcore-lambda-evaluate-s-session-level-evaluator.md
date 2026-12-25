Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore__lambda.session-level-code-evaluator-given-trace-ids-rejected
Issue-Key: bedrock-agentcore__lambda.session-level-code-evaluator-given-trace-ids-rejected|run#42|AssertionError|assert (code, message) == ("ValidationException", expected_message), (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 39b910122afa2953d0f7d004d1fce4a35f8a6161

# bedrock-agentcore__lambda: Evaluate's SESSION-level-evaluator-with-traceIds refusal uses an emulator-authored sentence instead of AWS's "Evaluator <id> (level: SESSION) cannot be used with traceIds" message

> _Note: this issue was identified against the code base at commit `39b910122afa2953d0f7d004d1fce4a35f8a6161`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
Evaluate

## Description
One net-new root cause, grounded in the single failing check the suite lists under `### bedrock-agentcore__lambda` that this run marks neither ALREADY FILED nor OWNED.

Cause 1 of 1: Evaluate correctly refuses a SESSION-level evaluator that is given `evaluationTarget.traceIds`, and correctly classifies the refusal as ValidationException, but the message text it serves is not AWS's. AWS names the evaluator and its level in the sentence and states the positive rule; the emulator serves a generic "does not name units of the ... level" sentence that names neither the evaluator nor the allowed level, and ends with a "retry" instruction AWS does not give.

AWS: Smithy (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore) models Evaluate as POST /evaluations/evaluate/{evaluatorId} (200) with required `evaluatorId` (@httpLabel, @length 1..111, @pattern ^(Builtin\.[a-zA-Z0-9._-]+|ThirdParty\.[a-zA-Z0-9_-]+\.[a-zA-Z0-9_-]+|[a-zA-Z][a-zA-Z0-9-_]{0,99}-[a-zA-Z0-9]{10})$), required `evaluationInput`, and optional `evaluationTarget`; its modeled errors include ValidationException (client, httpError 400). The model does not state the level/target compatibility rule, so for the message this is recorded behavior only: when the named evaluator is defined at level SESSION and the request carries `evaluationTarget.traceIds`, AWS answers 400 ValidationException whose message is

  "Evaluator <evaluatorId> (level: SESSION) cannot be used with traceIds. Only TRACE level evaluators are allowed with traceIds."

In that template the FIXED text is "Evaluator ", " (level: ", ") cannot be used with traceIds. Only TRACE level evaluators are allowed with traceIds." The VARIABLE parts are taken from the request and from the evaluator's own state: <evaluatorId> is the evaluator id the caller passed on the URI label, and the parenthesised level is that evaluator's configured evaluation level (SESSION here). Nothing in the message comes from a single run other than those — the check itself substitutes the id it created back out as `<evaluatorId>` before comparing, so the id's literal value is not part of the requirement.

Emulator: the status and error code match (400 ValidationException) and the call is refused rather than accepted, but the message reads

  "evaluationTarget.traceIds does not name units of the SESSION level the evaluator is defined at. Target the evaluation at that level and retry."

That text (a) leads with the member path instead of naming the evaluator, (b) never names the evaluator id, (c) never states the positive rule that only TRACE-level evaluators accept traceIds, and (d) appends a remediation clause ("Target the evaluation at that level and retry.") AWS does not emit. The neighbouring legs of the same check passed — a TRACE-level evaluator with the same `evaluationTarget` is accepted and invoked with level TRACE, and a SESSION-level evaluator with no target is invoked with level SESSION and target null — so only the refusal's wording diverges.

Why: the error message is part of the API contract. A client that branches on, logs, or surfaces AgentCore's evaluation refusals cannot tell which evaluator was rejected (the id is absent from the emulator's text) and cannot learn the rule it violated; any assertion, log scraper, support runbook or test fixture written against AWS's sentence fails against the emulator even though the refusal itself is correct.

Fix: the message rendering for the evaluator-level/target compatibility check in the Evaluate handler's validation of the bedrock-agentcore data plane (the path that already produces this ValidationException for a SESSION-level evaluator carrying evaluationTarget.traceIds) — it must emit AWS's sentence with the request's evaluatorId and the evaluator's configured level interpolated, and must not append a remediation clause. Neither the status (400) nor the error class (ValidationException) needs to change.

Related open issues that do NOT cover this (the suite reported neither as OWNING this check, so neither carries its replay key): 20261216T200854Z-bedrock-agentcore-lambda-evaluate-accepts-more-target-traces.md covers Evaluate's target-trace CAP and the harness message count, not the level/target message; 20261217T033722Z-bedrock-agentcore-constraint-refusals-return-the-framework-validation-template-instead.md covers refusals that fall back to the generic framework validation template, whereas here an operation-specific sentence is produced and merely worded wrongly.

Traces: bedrock-agentcore__lambda.session-level-code-evaluator-given-trace-ids-rejected.

## Evidence
Failing check: bedrock-agentcore__lambda.session-level-code-evaluator-given-trace-ids-rejected — verdict: mismatch.

Detail, from the replay output:

  File "check_bedrock_agentcore__lambda_session_level_code_evaluator_given_trace_ids_rejected.py", line 368, in run
    assert (code, message) == ("ValidationException", expected_message), (
  AssertionError: a SESSION-level evaluation with traceIds was refused ('ValidationException', 'evaluationTarget.traceIds does not name units of the SESSION level the evaluator is defined at. Target the evaluation at that level and retry.'), expected ('ValidationException', 'Evaluator <evaluatorId> (level: SESSION) cannot be used with traceIds. Only TRACE level evaluators are allowed with traceIds.')

Expected (AWS): HTTP 400, error code ValidationException, message
  "Evaluator <evaluatorId> (level: SESSION) cannot be used with traceIds. Only TRACE level evaluators are allowed with traceIds."
  — fixed text as quoted; <evaluatorId> is the evaluatorId from the request URI label and "SESSION" is the evaluator's own configured level.

Actual (emulator): HTTP 400, error code ValidationException, message
  "evaluationTarget.traceIds does not name units of the SESSION level the evaluator is defined at. Target the evaluation at that level and retry."

The check normalises the generated id out of the message (`message.replace(session_evaluator, "<evaluatorId>")`) before comparing, so the divergence is in the template, not in a per-run value.

Everything else in the check matched up to that assertion:
- a TRACE-level evaluator invoked with evaluationTarget={"traceIds": [<trace>]} returned one result and the function saw {"level": "TRACE", "target": {"traceIds": [<trace>]}}, with the result's context.spanContext.traceId naming the targeted trace;
- a SESSION-level evaluator invoked with no target saw {"level": "SESSION", "target": null}.
So the emulator already distinguishes the levels and already refuses the illegal combination — only the refusal's wording is wrong.

## Steps to Reproduce
1. Create an execution role trusting lambda.amazonaws.com and a python Lambda function (an evaluator that returns {"label": ..., "explanation": ...}); wait for State == 'Active'.
2. Via bedrock-agentcore-control, create two code-based evaluators backed by that function ARN: one with evaluation level TRACE, one with evaluation level SESSION. Note the SESSION evaluator's id as <evaluatorId>.
3. Control (passes today): Evaluate(evaluatorId=<TRACE evaluator>, evaluationInput={"sessionSpans": [...two spans with distinct traceIds...]}, evaluationTarget={"traceIds": [<second trace id>]}) -> 200 with one evaluationResult; the function is invoked with evaluationLevel 'TRACE' and evaluationTarget {"traceIds": [<second trace id>]}.
4. Control (passes today): Evaluate(evaluatorId=<evaluatorId>, evaluationInput={"sessionSpans": [...]}) with NO evaluationTarget -> 200; the function is invoked with evaluationLevel 'SESSION' and evaluationTarget null.
5. The divergence: Evaluate(evaluatorId=<evaluatorId>, evaluationInput={"sessionSpans": [...]}, evaluationTarget={"traceIds": [<second trace id>]}).
   Expected: HTTP 400 ValidationException, message "Evaluator <evaluatorId> (level: SESSION) cannot be used with traceIds. Only TRACE level evaluators are allowed with traceIds."
   Emulator: HTTP 400 ValidationException, message "evaluationTarget.traceIds does not name units of the SESSION level the evaluator is defined at. Target the evaluation at that level and retry."
6. (Also asserted and currently fine) the refused call invokes no function, and the log group's REPORT lines count exactly the two accepted evaluations.
