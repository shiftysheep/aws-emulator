Issue-Source: trace-sweep-divergence
Issue-Trace: template-conditions-grammar-refusals
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: template-conditions-grammar-refusals template-intrinsic-placement-probes validate-template-url-length-bound template-intrinsic-arity-refusals template-outputs-export-grammar-refusals
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation|ValidateTemplate|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: cloudformation|ValidateTemplate|4xx->2xx|$.ErrorResponse
Issue-Key: cloudformation|ValidateTemplate|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 0afdaeeb647d89249e1847441652c337744bbdb1

# cloudformation: 2 causes — ValidateTemplate skips condition/intrinsic grammar refusals and rewords Fn::Or arity

> _Note: this issue was identified against the code base at commit `0afdaeeb647d89249e1847441652c337744bbdb1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ValidateTemplate

## Description
ValidateTemplate parses a template and refuses a structurally invalid one with HTTP 400 / Error.Type Sender / Error.Code ValidationError and a template-error message naming the defect. Smithy: ValidateTemplate takes TemplateBody (@length min 1) or TemplateURL (@length 1..5120) and models no operation-specific errors, so template refusals surface as the service-common ValidationError (400, Sender). The exact refusal sentences are recorded behavior only. The emulator diverges in two distinct ways on the same template-grammar checker.

Cause 1 of 2: the Fn::Or arity refusal message is reworded.
AWS: for an Fn::Or whose operand list is outside 2..10 entries, AWS answers 400 ValidationError with the message 'Template error: every Fn::Or object requires a list of at least 2 and at most 10 boolean parameters.' — the entire sentence is fixed text for this error class (the intrinsic name 'Fn::Or' is the only part that varies, with the sibling intrinsics using the same template), including the trailing period, the phrase 'at least 2 and at most 10' and the noun 'boolean parameters'.
Emulator: 400 ValidationError with 'Template error: every Fn::Or object requires a list of 2 to 10 conditions' — the status and code are right, but the fixed text is rewritten ('a list of 2 to 10' for 'a list of at least 2 and at most 10', 'conditions' for 'boolean parameters') and the terminating period is dropped.
Why: template-linting and CI tooling matches CloudFormation's refusal sentences (and users read them verbatim in build logs); a paraphrased message does not match, so a tool that classifies template errors by message silently fails to recognise an arity violation it is written to report.
Fix: the message catalog of CloudFormation's template-grammar validator — the Fn::Or (and sibling Fn::And/Fn::Not) arity diagnostic — not the detection, which already fires.
Traces: template-conditions-grammar-refusals#task#3 (7 steps in cluster: also template-conditions-grammar-refusals task#4/#5/#6/#8, template-intrinsic-placement-probes#task#7, validate-template-url-length-bound#task#3).

Cause 2 of 2: a whole family of grammar violations is not refused at all — 200 instead of 400.
AWS: ValidateTemplate rejects a template whose Conditions block references a resource, whose intrinsic functions are used with the wrong arity, and whose Outputs Export block is malformed. For the representative (a Conditions entry referencing a resource logical id) the refusal is 400 ValidationError with 'Template format error: Unresolved dependencies [<logical ids>]. Cannot reference resources in the Conditions block of the template' — fixed text 'Template format error: Unresolved dependencies [' + ']. Cannot reference resources in the Conditions block of the template', with the bracketed list being the offending logical ids taken from the request's template (recorded example: [Q]).
Emulator: HTTP 200 with a normal ValidateTemplateResponse and no ErrorResponse element at all — the invalid template is accepted as valid. The same 200 is returned for the intrinsic-arity and Outputs-Export grammar probes clustered with it.
Why: ValidateTemplate exists so a client can learn a template is unusable before deploying it; an emulator that validates it clean lets the client proceed, and the defect then surfaces (or does not) much later and differently. A pre-deploy gate that treats 'ValidateTemplate succeeded' as 'this template is well-formed' is actively wrong.
Fix: CloudFormation's template-grammar validator (the ValidateTemplate handler's parse/validate pass) — it needs the Conditions-block resource-reference check, the intrinsic-function arity checks and the Outputs Export grammar checks, each emitting the 400 ValidationError above.
Traces: template-conditions-grammar-refusals#task#7 (14 steps in cluster: template-intrinsic-arity-refusals task#2..task#7, template-intrinsic-placement-probes task#3/#4/#6, template-outputs-export-grammar-refusals task#2..task#5).

Related but NOT covering these: open issue 20261212T093514Z-cloudformation-createstack-accepts-structurally-invalid-templates-instead-of.md owns the same class of acceptance on CreateStack, and 20261109T223435Z-cloudformation-5-net-new-causes-custom-resource-responseurl.md touches ValidateTemplate. The replay report marks both clusters here unowned, and neither of those issues carries these replay keys, so the ValidateTemplate path is unfixed and ungated.

## Evidence
Replay of trace set simparity-wire-aws-v1, 2 unowned ValidateTemplate divergence clusters, service=cloudformation.

Cause 1 — fixture template-conditions-grammar-refusals, step task#3. expected_status 400, actual_status 400.
  divergence_key: service=cloudformation|ValidateTemplate|status=400->400|keys=$.ErrorResponse.Error.Message
  detail: $.ErrorResponse.Error.Message: value_mismatch
    expected 'Template error: every Fn::Or object requires a list of at least 2 and at most 10 boolean parameters.'
    got      'Template error: every Fn::Or object requires a list of 2 to 10 conditions'
  affected_count 7: template-conditions-grammar-refusals#task#3/#4/#5/#6/#8, template-intrinsic-placement-probes#task#7, validate-template-url-length-bound#task#3.

Cause 2 — fixture template-conditions-grammar-refusals, step task#7. expected_status 400, actual_status 200.
  divergence_key: service=cloudformation|ValidateTemplate|status=400->200|keys=$.ErrorResponse,status
  detail: "status: expected 400, got 200" and "$.ErrorResponse: missing (expected {'Error': {'Type': 'Sender', 'Code': 'ValidationError', 'Message': 'Template format error: Unresolved dependencies [Q]. Cannot reference resources in the Conditions block of the template'}, 'RequestId': '<shaped-not-asserted>'}, got None)".
  affected_count 14: template-conditions-grammar-refusals#task#7, template-intrinsic-arity-refusals#task#2..#task#7, template-intrinsic-placement-probes#task#3/#task#4/#task#6, template-outputs-export-grammar-refusals#task#2..#task#5.
  (The logical id 'Q' is the offending id from that recording's template, not part of the message's fixed text; RequestId is per-run and not asserted.)

Smithy (services/service-com-amazonaws-cloudformation-cloudformation): ValidateTemplate input TemplateBody(@length min 1) / TemplateURL(@length 1..5120), no operation-specific errors — template refusals use the service-common ValidationError, 400, Error.Type Sender.

## Steps to Reproduce
1. Boot the emulator and replay trace set simparity-wire-aws-v1.
2. Cause 1: POST Action=ValidateTemplate with a TemplateBody whose Conditions block contains an Fn::Or with fewer than 2 (or more than 10) operands — fixture template-conditions-grammar-refusals, step task#3. The emulator answers 400 ValidationError (correct) but with Message 'Template error: every Fn::Or object requires a list of 2 to 10 conditions'; AWS returns 'Template error: every Fn::Or object requires a list of at least 2 and at most 10 boolean parameters.' Compare the Message byte for byte, including the trailing period.
3. Cause 2: POST Action=ValidateTemplate with a TemplateBody whose Conditions block references a resource logical id — fixture template-conditions-grammar-refusals, step task#7. The emulator answers HTTP 200 with a ValidateTemplateResponse and no ErrorResponse; AWS answers 400 with Error.Code ValidationError, Error.Type Sender and Message 'Template format error: Unresolved dependencies [<the referenced logical ids>]. Cannot reference resources in the Conditions block of the template'.
4. Repeat step 3 for the intrinsic-arity probes (template-intrinsic-arity-refusals task#2..task#7), the intrinsic-placement probes (template-intrinsic-placement-probes task#3/#4/#6) and the Outputs Export grammar probes (template-outputs-export-grammar-refusals task#2..task#5): all are currently validated clean with 200.
