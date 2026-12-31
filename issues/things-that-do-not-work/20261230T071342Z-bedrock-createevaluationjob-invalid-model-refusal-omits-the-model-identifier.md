Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-create-evaluation-job-application-type-enum
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-create-evaluation-job-application-type-enum
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|CreateEvaluationJob|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 1e18cfedaabbf3317b8255b8856a4d6925d0f165

# CreateEvaluationJob invalid-model refusal omits the model identifier from the ValidationException message

> _Note: this issue was identified against the code base at commit `1e18cfedaabbf3317b8255b8856a4d6925d0f165`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEvaluationJob

## Description
Cause 1 of 1: CreateEvaluationJob's refusal of an unknown foundation-model identifier serves the wrong ValidationException message text — the offending identifier is dropped from the sentence.

AWS: CreateEvaluationJob (Smithy: bedrock / AmazonBedrockControlPlaneService, POST /evaluation-jobs, success 202; modeled errors include ValidationException @httpError 400) refuses an inferenceConfig model identifier that names no foundation model with HTTP 400 ValidationException. Recorded behavior shows the message template is 'The provided model identifier <modelIdentifier> is invalid.' — the fixed text is 'The provided model identifier ' ... ' is invalid.' and the single variable part is the model identifier taken verbatim from the request (in the recording, the value submitted in inferenceConfig, 'example.not-a-model-v1'). The model itself states no message text, so the wording is recorded behavior only; the status (400) and error class (ValidationException) are from the recorded response.

Emulator: answers the same 400 ValidationException but with 'The provided model identifier is invalid.' — the request's identifier is never interpolated, so the message is a constant sentence with the variable slot missing entirely (replay diff: $.message value_mismatch, expected 'The provided model identifier example.not-a-model-v1 is invalid.', got 'The provided model identifier is invalid.').

Why: a client (or an operator reading logs) that submits several model identifiers — e.g. an evaluation job configured with multiple inference targets, or a batch of submissions — cannot tell from the refusal which identifier AWS rejected, because every bad identifier produces the identical sentence. Tests and tooling that assert on AWS's message, or parse the identifier out of it, see a message that never matches.

Fix: the CreateEvaluationJob handler's model-identifier validation path, where the ValidationException message is constructed — it must format the rejected identifier from the request into the message template rather than emitting the constant string.

Traces: bedrock-create-evaluation-job-application-type-enum#task#2 (1 affected step).

Note: this is NOT covered by the open issue 20261217T070813Z-bedrock-identifier-refusals-return-the-generic-validation-template.md, which is about identifier refusals that return the generic '1 validation error detected: ...' constraint template instead of AWS's identifier sentence. Here the emulator already uses the identifier sentence; the defect is that the identifier value is missing from it. The replay report lists this cluster with an empty owned_by.

## Evidence
Fixture bedrock-create-evaluation-job-application-type-enum, step task#2, operation CreateEvaluationJob, service bedrock.
Expected status 400, actual status 400 (status matches).
Body diff at $.message:
  expected: 'The provided model identifier example.not-a-model-v1 is invalid.'
  actual:   'The provided model identifier is invalid.'
Fixed text of the AWS message: 'The provided model identifier ' + <identifier> + ' is invalid.'; the only variable part is the model identifier echoed from the request (here 'example.not-a-model-v1'). The emulator emits the fixed text with the variable slot elided.
Divergence key: service=bedrock|CreateEvaluationJob|status=400->400|keys=$.message; verdict mismatch; owned_by empty; stub_path empty.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Replay fixture 'bedrock-create-evaluation-job-application-type-enum', step 'task#2': a CreateEvaluationJob request (POST /evaluation-jobs) whose inferenceConfig names a foundation-model identifier that does not exist in the catalog (recording uses 'example.not-a-model-v1').
3. Observe the 400 ValidationException body: $.message is 'The provided model identifier is invalid.' where AWS returns 'The provided model identifier example.not-a-model-v1 is invalid.' — i.e. the submitted identifier is absent from the message.
4. Repeat with a different unknown identifier: the emulator's message is byte-identical, confirming the identifier is never interpolated.
