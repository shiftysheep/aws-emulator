Issue-Source: trace-sweep-divergence
Issue-Trace: cfn-mapping-attribute-count-boundary
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cfn-mapping-attribute-count-boundary cfn-output-name-length-limit cfn-parameter-name-length-boundary cfn-resource-logical-id-length-boundary mapping-name-and-key-length-limits cloudformation-create-stack-policy-url-length-bound create-stack-name-length-limit create-stack-on-failure-enum-is-case-sensitive
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|ValidateTemplate|4xx->2xx|$.ErrorResponse
Issue-Key: cloudformation|ValidateTemplate|4xx->2xx|status
Issue-Key: cloudformation|GetTemplateSummary|4xx->2xx|$.ErrorResponse
Issue-Key: cloudformation|GetTemplateSummary|4xx->2xx|status
Issue-Key: cloudformation|CreateStack|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e44cf815bbfe87374e9078f60f42665f8d71ef77

# cloudformation: 3 causes — ValidateTemplate and GetTemplateSummary accept templates past AWS's template-format limits, and CreateStack constraint messages diverge

> _Note: this issue was identified against the code base at commit `e44cf815bbfe87374e9078f60f42665f8d71ef77`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateTemplate

## Description
Three distinct net-new root causes on CloudFormation's template/request validation path, found by replaying the wire corpus. A fixer must close all three before submitting.

Cause 1 of 3: ValidateTemplate does not enforce CloudFormation's template-format limits, so a template AWS refuses validates clean.
AWS: Smithy ValidateTemplate takes TemplateBody/TemplateURL and models no operation-specific errors, so a structurally invalid template is refused with the service-common 400 ValidationError (Error.Type 'Sender', Error.Code 'ValidationError'). Recorded behavior only for the limit set: AWS refuses a template whose Mappings attribute count exceeds 200, whose Outputs/Parameters name or Resources logical id exceeds its documented length, and whose Mappings name or key exceeds its documented length. The message's fixed text is "Template format error: " followed by the offending rule, e.g. "Template format error: Mappings attribute count <count> is greater than max allowed <limit>" — the count and the limit are values taken from the submitted template and from the service limit, not constants of one recording.
Emulator: every one of those templates is accepted with HTTP 200 and a normal ValidateTemplateResponse; no ErrorResponse is produced at all (replay: "status: expected 400, got 200", "$.ErrorResponse: missing").
Why: a client that uses ValidateTemplate as its pre-deploy gate is told an over-limit template is valid, so the failure surfaces only later (or never), and a tool that asserts the refusal of an over-limit template sees a success.
Fix: the ValidateTemplate handler's template-format validation stage (the limit checks over Mappings/Outputs/Parameters/Resources) and the error serializer that renders the 'Template format error: ...' ValidationError.
Traces: cfn-mapping-attribute-count-boundary#task#2 (representative); same cluster also covers cfn-output-name-length-limit#task#1, cfn-parameter-name-length-boundary#task#2, cfn-resource-logical-id-length-boundary#task#2, mapping-name-and-key-length-limits#task#2/#task#4/#task#6.

Cause 2 of 3: GetTemplateSummary shares the gap — it summarizes a template whose Mappings name exceeds the length limit instead of refusing it.
AWS: Smithy GetTemplateSummary models only StackSetNotFoundException, so a malformed template is refused with the common 400 ValidationError. Recorded behavior only: the message's fixed text is "Template format error: Mappings name '<name>' length is greater than 255." — <name> is the offending mapping name taken from the submitted template; 255 is the service limit.
Emulator: answers HTTP 200 with a template summary ("status: expected 400, got 200", "$.ErrorResponse: missing").
Why: a client that validates a template through GetTemplateSummary before deploying gets a clean summary for a template CloudFormation will not accept.
Fix: GetTemplateSummary's handler must run the same template-format validation as ValidateTemplate (shared validator), not just the parse.
Traces: mapping-name-and-key-length-limits#task#8

Cause 3 of 3: CreateStack's constraint-violation ValidationError message does not match AWS's rendering.
AWS: Smithy CreateStack.StackPolicyURL @length 1..5120, StackName targets StackName, OnFailure is an enum. A request violating one of those is refused 400 ValidationError whose message is AWS's standard constraint-violation rendering: "<N> validation error<s> detected: Value '<submitted value>' at '<memberPath>' failed to satisfy constraint: Member must have length less than or equal to <max>" (and, for an enum, "... failed to satisfy constraint: Member must satisfy enum value set: [<values>]"). The fixed text is that sentence; the submitted value, the lower-camel member path and the limit/enum set are taken from the request and the model.
Emulator: returns the right status (400) and the right Error.Code, but a different Error.Message — the cluster diverges only on $.ErrorResponse.Error.Message for all three requests (over-length StackPolicyURL, over-length StackName, lower-case OnFailure value).
Why: a client that matches on AWS's constraint message — to report which member and which limit was violated — cannot parse the emulator's text, and SDK-level retry/diagnostic code keyed on it never matches.
Fix: the CreateStack input validation layer and the ValidationError message formatter that renders the member path, the submitted value and the violated constraint.
Traces: cloudformation-create-stack-policy-url-length-bound#task#3 (representative); same cluster also covers create-stack-name-length-limit#task#4 and create-stack-on-failure-enum-is-case-sensitive#task#1.

## Evidence
Cause 1 — ValidateTemplate: expected 400 with {'Error': {'Type': 'Sender', 'Code': 'ValidationError', 'Message': 'Template format error: Mappings attribute count 201 is greater than max allowed 200'}}, got 200 and no ErrorResponse (7 steps in the cluster).
Cause 2 — GetTemplateSummary: expected 400 ValidationError "Template format error: Mappings name '<255+ char name>' length is greater than 255.", got 200 with a summary.
Cause 3 — CreateStack: expected Error.Message "1 validation error detected: Value '<policy URL>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>"; the emulator answers 400 with the same Error.Code but a differently worded Message (cluster key keys=$.ErrorResponse.Error.Message, status=400->400).

## Steps to Reproduce
Replay the simparity-wire-aws-v1 corpus against the emulator and re-run the listed fixture steps. 1) POST ValidateTemplate with a template whose Mappings attribute count is one over 200 (and likewise one whose Outputs name / Parameters name / Resources logical id / Mappings name or key is one character over its limit): expect 400 ValidationError 'Template format error: ...', emulator answers 200. 2) POST GetTemplateSummary with a template whose Mappings name is 256 characters: expect 400 ValidationError, emulator answers 200. 3) POST CreateStack with a StackPolicyURL longer than 5120 characters (also an over-length StackName, and OnFailure='delete' in lower case) and compare Error.Message with AWS's '<N> validation error(s) detected: Value ... failed to satisfy constraint: ...' rendering.
