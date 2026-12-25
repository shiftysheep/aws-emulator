Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-create-evaluation-job-application-type-enum
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-create-evaluation-job-application-type-enum bedrock-create-evaluation-job-name-description-pattern bedrock-evaluation-job-batch-delete-identifier-count-bound bedrock-list-custom-model-deployments-length-range-edges bedrock-list-custom-model-deployments-pattern-edges bedrock-list-custom-model-deployments-sort-enum-edges bedrock-evaluation-job-list-filter-enum-edges bedrock-evaluation-job-list-name-and-token-pattern-edges bedrock-list-evaluation-jobs-filter-bounds bedrock-evaluation-job-stop-identifier-length-edge bedrock-get-evaluation-job-identifier-length
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock|CreateEvaluationJob|4xx->4xx|$.message
Issue-Key: bedrock|BatchDeleteEvaluationJob|4xx->4xx|$.message
Issue-Key: bedrock|ListCustomModelDeployments|4xx->4xx|$.message
Issue-Key: bedrock|ListEvaluationJobs|4xx->4xx|$.message
Issue-Key: bedrock|StopEvaluationJob|4xx->4xx|$.message
Issue-Key: bedrock|GetEvaluationJob|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6

# bedrock ValidationException messages omit the rejected value and misrender enum value sets

> _Note: this issue was identified against the code base at commit `dcc86ac5b4f0f047b5c7f206e5fd34c895da70c6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEvaluationJob

## Description
The mirror image of the echo defect: for these members AWS DOES interpolate the rejected value into the ValidationException message ("Value '<v>' at '<member>' failed to satisfy constraint: ...") and the emulator renders the template without it, and for enum members the emulator renders the value set in the model's declaration order rather than the order AWS serves. Fixed text is the "<n> validation error(s) detected: " prefix and the constraint clause; the variable parts are the member path, the rejected value taken from the request, and the bound/value set. 6 net-new causes.

Cause 1 of 6: CreateEvaluationJob / applicationType — value dropped AND value set short
AWS: 400 ValidationException "1 validation error detected: Value 'ModelEvaluations' at 'applicationType' failed to satisfy constraint: Member must satisfy enum value set: [AgentEvaluation, ModelEvaluation, RagEvaluation]" (recorded response; the on-disk Smithy ApplicationType enum lists only [ModelEvaluation, RagEvaluation], so the recorded set is authoritative here and the model is stale).
Emulator: 400 with "1 validation error detected: Value at 'applicationType' failed to satisfy constraint: Member must satisfy enum value set: [ModelEvaluation, RagEvaluation]" — no rejected value, and AgentEvaluation missing from the advertised set.
Why: a client discovering the accepted application types from the refusal text is told AgentEvaluation does not exist, and loses the echo that tells it which value it sent.
Fix: CreateEvaluationJob's input validation (the applicationType enum set) and the shared ValidationException renderer.
Traces: bedrock-create-evaluation-job-application-type-enum#task#1 (cluster of 3 steps, also bedrock-create-evaluation-job-name-description-pattern#task#2).

Cause 2 of 6: BatchDeleteEvaluationJob / jobIdentifiers (list length)
AWS: 400 ValidationException whose message interpolates the whole rejected list, "1 validation error detected: Value '[<arn>, <arn>, ...]' at 'jobIdentifiers' failed to satisfy constraint: Member must have length less than or equal to 25" (recorded; Smithy: EvaluationJobIdentifiers @length min 1 max 25).
Emulator: "1 validation error detected: Value at 'jobIdentifiers' failed to satisfy constraint: Member must have length less than or equal to 25" — the list is omitted.
Why: the client cannot see which identifiers it over-supplied.
Fix: BatchDeleteEvaluationJob input validation / shared renderer (list members).
Traces: bedrock-evaluation-job-batch-delete-identifier-count-bound#task#1.

Cause 3 of 6: ListCustomModelDeployments / maxResults (range)
AWS: 400 ValidationException "1 validation error detected: Value '1001' at 'maxResults' failed to satisfy constraint: Member must have value less than or equal to 1000" (recorded; Smithy: MaxResults @range min 1 max 1000).
Emulator: the same clause without "Value '1001' ".
Why: as above.
Fix: ListCustomModelDeployments input validation / the range branch of the shared renderer.
Traces: bedrock-list-custom-model-deployments-length-range-edges#task#4 (cluster of 3 steps, also …-pattern-edges and …-sort-enum-edges).

Cause 4 of 6: ListEvaluationJobs / statusEquals — enum value set order
AWS: 400 ValidationException "1 validation error detected: Value 'completed' at 'statusEquals' failed to satisfy constraint: Member must satisfy enum value set: [Deleting, Completed, Stopped, InProgress, Stopping, Failed]" (recorded response).
Emulator: same message except the set is "[InProgress, Completed, Failed, Stopping, Stopped, Deleting]" — the Smithy declaration order of EvaluationJobStatus, not the order AWS serves.
Why: the message is a requirement; a client matching the refusal text exactly, or diffing it, sees a different set.
Fix: the enum-value-set rendering for ListEvaluationJobs' statusEquals.
Traces: bedrock-evaluation-job-list-filter-enum-edges#task#2 (cluster of 4 steps, also bedrock-evaluation-job-list-name-and-token-pattern-edges and bedrock-list-evaluation-jobs-filter-bounds).

Cause 5 of 6: StopEvaluationJob / jobIdentifier (length 1011)
AWS: 400 ValidationException "1 validation error detected: Value '<the full over-long identifier>' at 'jobIdentifier' failed to satisfy constraint: Member must have length less than or equal to 1011" (recorded).
Emulator: 400 with the same clause but a message body that does not match the recorded one over the echoed identifier.
Why: the refusal text for an over-long job identifier is not reproducible by a client.
Fix: StopEvaluationJob input validation / shared renderer.
Traces: bedrock-evaluation-job-stop-identifier-length-edge#task#1.

Cause 6 of 6: GetEvaluationJob / jobIdentifier (length 1011)
AWS: as cause 5, for the GET path.
Emulator: same divergence on $.message.
Why: as above.
Fix: GetEvaluationJob input validation / shared renderer.
Traces: bedrock-get-evaluation-job-identifier-length#task#2.

## Evidence
Replay of simparity-wire-aws-v1, 6 mismatch clusters, all 400 -> 400 on $.message. bedrock-create-evaluation-job-application-type-enum#task#1: expected "1 validation error detected: Value 'ModelEvaluations' at 'applicationType' failed to satisfy constraint: Member must satisfy enum value set: [AgentEvaluation, ModelEvaluation, RagEvaluation]", got "1 validation error detected: Value at 'applicationType' failed to satisfy constraint: Member must satisfy enum value set: [ModelEvaluation, RagEvaluation]". bedrock-evaluation-job-list-filter-enum-edges#task#2: expected set "[Deleting, Completed, Stopped, InProgress, Stopping, Failed]", got "[InProgress, Completed, Failed, Stopping, Stopped, Deleting]". bedrock-list-custom-model-deployments-length-range-edges#task#4: expected "Value '1001' at 'maxResults'", got "Value at 'maxResults'". bedrock-evaluation-job-batch-delete-identifier-count-bound#task#1: expected the rejected ARN list echoed at 'jobIdentifiers', got the bare template. bedrock-evaluation-job-stop-identifier-length-edge#task#1 and bedrock-get-evaluation-job-identifier-length#task#2: $.message value_mismatch on the echoed 1012-byte jobIdentifier.

## Steps to Reproduce
1. Boot the emulator from this checkout. 2. Replay bedrock-create-evaluation-job-application-type-enum (task#1: CreateEvaluationJob with applicationType=ModelEvaluations), bedrock-evaluation-job-list-filter-enum-edges (task#2: ListEvaluationJobs?statusEquals=completed), bedrock-list-custom-model-deployments-length-range-edges (task#4: maxResults=1001), bedrock-evaluation-job-batch-delete-identifier-count-bound (task#1: 26 jobIdentifiers), bedrock-evaluation-job-stop-identifier-length-edge (task#1) and bedrock-get-evaluation-job-identifier-length (task#2). 3. Diff $.message against the recorded bodies.
