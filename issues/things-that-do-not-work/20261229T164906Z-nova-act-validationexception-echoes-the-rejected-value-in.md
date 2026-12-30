Issue-Source: trace-sweep-divergence
Issue-Trace: nova-act-create-act-tool-name-length
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: nova-act-create-act-tool-name-length nova-act-invoke-act-step-call-id-length-bound nova-act-invoke-act-step-call-results-count-bound
Issue-Shape-Id: com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Key: nova-act|CreateAct|4xx->4xx|$.message
Issue-Key: nova-act|InvokeActStep|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Trace-Services: com.amazonaws.novaact#AmazonNovaAgentsDataPlane
Issue-Commit: 045551c497210c2ed01f2e8456755b1948582a8e

# nova-act ValidationException echoes the rejected value in list-member length violations

> _Note: this issue was identified against the code base at commit `045551c497210c2ed01f2e8456755b1948582a8e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAct

## Description
The nova-act emulator detects @length violations on members nested inside request lists and answers with the right HTTP status (400) and the right error type (ValidationException), but it renders the constraint-violation message differently from AWS: it interpolates the rejected VALUE into the sentence. AWS's nova-act length-violation message is the fixed text "1 validation error detected: Value at '<path>' failed to satisfy constraint: Member must have length less than or equal to <max>" - the only variable parts are the member PATH (built from the request: list member name, the 0-based index of the offending element, the literal segment 'member', and the struct member name, e.g. toolSpecs.1.member.name) and the limit <max> (taken from that member's modeled @length max). The rejected string itself is NOT echoed. The emulator emits "Value '<rejected string>' at '<path>' ..." instead of "Value at '<path>' ..."; everything else in the message, the status and x-amzn-errortype already match. Two concrete causes follow; both are the same message formatter reached through two different operations and both must be closed before this issue is submitted.

Cause 1 of 2: CreateAct, nested member toolSpecs[*].name exceeding its length bound. Fixture nova-act-create-act-tool-name-length, step task#1.
AWS: Smithy model services/service-com-amazonaws-novaact-amazonnovaagentsdataplane - CreateAct.toolSpecs targets ToolSpecs (list, @length max 100) of ToolSpec; ToolSpec.name targets ToolName, required, @length min 1 max 64, @pattern "^[a-zA-Z0-9_-]+$"; modeled error ValidationException (errorKind client, httpError 400). The recorded AWS response is HTTP 400 with $.message exactly "1 validation error detected: Value at 'toolSpecs.1.member.name' failed to satisfy constraint: Member must have length less than or equal to 64". Fixed text: "1 validation error detected: Value at '", "' failed to satisfy constraint: Member must have length less than or equal to ". Variable parts: the member path (from the request's offending list element) and the limit 64 (from the modeled @length max on ToolName).
Emulator: returns HTTP 400 ValidationException with $.message "1 validation error detected: Value 'sim2real-tool-81aa06edc99300c5ee2931f6d8b8df2c4b3ee879031b978762c' at 'toolSpecs.1.member.name' failed to satisfy constraint: Member must have length less than or equal to 64" - identical except that "Value " has become "Value '<the submitted tool name>' ".
Why: a client, SDK test or CLI that asserts on nova-act's error text sees a message AWS never emits, and the echo leaks submitted request content (tool names, and by the same formatter any other validated string) into error text AWS deliberately omits, so log redaction and golden-message assertions both break.
Fix: the shared ValidationException constraint-violation message formatter used by nova-act input validation, on the @length branch for list-nested members - drop the rejected-value interpolation so the sentence starts "Value at '<path>'".
Traces: nova-act-create-act-tool-name-length#task#1 (and #task#2 in the same cluster).

Cause 2 of 2: InvokeActStep, nested member callResults[*].callId exceeding its length bound - same formatter, different operation and member, confirming it is not specific to CreateAct. Fixture nova-act-invoke-act-step-call-id-length-bound, step task#1.
AWS: Smithy model - InvokeActStep.callResults targets CallResults, required, list of CallResult with @length min 1 max 100; CallResult.callId targets CallId with @length min 1 max 100; modeled error ValidationException (httpError 400). The recorded AWS response is HTTP 400 with $.message exactly "1 validation error detected: Value at 'callResults.1.member.callId' failed to satisfy constraint: Member must have length less than or equal to 100" - same fixed text, with the path and the limit 100 as the only variable parts.
Emulator: returns HTTP 400 ValidationException with $.message "1 validation error detected: Value 'kkkk...k' at 'callResults.1.member.callId' failed to satisfy constraint: Member must have length less than or equal to 100" (the 101-character submitted callId interpolated after "Value ").
Why: same as cause 1; it additionally shows that fixing only the CreateAct path would leave InvokeActStep - and the list-count bound fixture that shares this cluster - still diverging.
Fix: same formatter/validation layer, exercised from InvokeActStep's input validation.
Traces: nova-act-invoke-act-step-call-id-length-bound#task#1, #task#2; nova-act-invoke-act-step-call-results-count-bound#task#1, #task#2.

Related but NOT covering this: the open issue 20261029T174545Z-nova-act-validationexception-message-text-diverges-from-aws.md reports the same value-echoing habit plus un-stripped regex anchors on the @pattern branch for CreateWorkflowDefinition.name and GetWorkflowRun.workflowRunId. It is scoped to pattern violations on those two top-level/httpLabel members and does not carry the replay keys for the two length-violation causes above, so those two remain open until the @length branch for list-nested members is fixed and these fixtures replay clean.

## Evidence
Cause 1 - fixture nova-act-create-act-tool-name-length, step task#1, operation CreateAct. Expected status 400, actual status 400 (status and x-amzn-errortype match; body diverges on $.message only).
  Expected $.message: "1 validation error detected: Value at 'toolSpecs.1.member.name' failed to satisfy constraint: Member must have length less than or equal to 64"
  Actual   $.message: "1 validation error detected: Value 'sim2real-tool-81aa06edc99300c5ee2931f6d8b8df2c4b3ee879031b978762c' at 'toolSpecs.1.member.name' failed to satisfy constraint: Member must have length less than or equal to 64"
  Divergence key: service=nova-act|CreateAct|status=400->400|keys=$.message (affected_count 2: task#1, task#2)

Cause 2 - fixture nova-act-invoke-act-step-call-id-length-bound, step task#1, operation InvokeActStep. Expected status 400, actual status 400.
  Expected $.message: "1 validation error detected: Value at 'callResults.1.member.callId' failed to satisfy constraint: Member must have length less than or equal to 100"
  Actual   $.message: "1 validation error detected: Value 'kkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkkk' at 'callResults.1.member.callId' failed to satisfy constraint: Member must have length less than or equal to 100"
  Divergence key: service=nova-act|InvokeActStep|status=400->400|keys=$.message (affected_count 4: nova-act-invoke-act-step-call-id-length-bound#task#1/#task#2, nova-act-invoke-act-step-call-results-count-bound#task#1/#task#2)

Common shape of the defect in both causes: actual = expected with the literal "Value " replaced by "Value '<the request's rejected string>' ". The quoted strings above are one recording's values filling the template; the requirement is that no value appears there at all. Status code, error type header and all other body members match.

## Steps to Reproduce
1. Clone this checkout, boot the emulator and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture nova-act-create-act-tool-name-length step task#1 - PUT /workflow-definitions/{workflowDefinitionName}/workflow-runs/{workflowRunId}/sessions/{sessionId}/acts with a toolSpecs list whose second element (index 1) has a `name` longer than 64 characters. Observe HTTP 400 ValidationException and compare $.message with the recorded AWS text: the emulator inserts "Value '<name>' at" where AWS writes "Value at".
3. Cause 2: replay fixture nova-act-invoke-act-step-call-id-length-bound step task#1 - PUT .../acts/{actId}/invoke-step/ with a callResults list whose second element has a `callId` of 101 characters. Observe HTTP 400 and the same single deviation; fixture nova-act-invoke-act-step-call-results-count-bound shows it again on the list-count bound.
4. Each step passes only when $.message equals "1 validation error detected: Value at '<member path>' failed to satisfy constraint: Member must have length less than or equal to <modeled @length max>", with no rejected value interpolated.
