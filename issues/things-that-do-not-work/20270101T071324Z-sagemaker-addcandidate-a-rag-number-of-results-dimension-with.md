Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sagemaker.add-candidate-rag-dimension-without-its-pair-rejected
Issue-Shape-Id: com.amazonaws.sagemaker#SageMaker
Issue-Key: sagemaker.add-candidate-rag-dimension-without-its-pair-rejected|run#8|AssertionError|assert count_only == ("ValidationException",
Issue-Finder-Service: com.amazonaws.sagemaker#SageMaker
Issue-Trace-Services: com.amazonaws.sagemaker#SageMaker
Issue-Commit: 1fcee48973759a5cce54a89e90ce5e19bfd94371

# AddCandidate: a RAG_NUMBER_OF_RESULTS dimension with no RAG_KNOWLEDGE_BASE_ARN is refused with the mirrored "required when ... is set" sentence instead of AWS's "RAG dimensions require RAG_KNOWLEDGE_BASE_ARN."

> _Note: this issue was identified against the code base at commit `1fcee48973759a5cce54a89e90ce5e19bfd94371`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AddCandidate

## Description
Cause 1 of 1: SageMaker AddCandidate refuses the half-specified RAG dimension pair with the wrong ValidationException message when the missing half is RAG_KNOWLEDGE_BASE_ARN.

AWS: Smithy (com.amazonaws.sagemaker#LeaderboardCustomerModelConfig, member Dimensions) documents the pair rule: "RAG_NUMBER_OF_RESULTS - ... Required when you specify RAG_KNOWLEDGE_BASE_ARN" and "You must specify RAG_KNOWLEDGE_BASE_ARN and RAG_NUMBER_OF_RESULTS together"; an unsupported/ill-formed Dimensions key makes AddCandidate return a ValidationException. The model does not state the message text, so for the messages themselves this is recorded behavior only: AWS refuses the two half-pairs with two DIFFERENT sentences, not one symmetric template.
  - Dimensions = [RAG_KNOWLEDGE_BASE_ARN] alone -> 400 ValidationException, message "Dimension RAG_NUMBER_OF_RESULTS is required when RAG_KNOWLEDGE_BASE_ARN is set." (fixed text; the two dimension key names are the fixed text as well, since the keys are a closed set).
  - Dimensions = [RAG_NUMBER_OF_RESULTS] alone -> 400 ValidationException, message "RAG dimensions require RAG_KNOWLEDGE_BASE_ARN." — entirely fixed text: AWS does not name the offending key or its value here, it names only the key the knowledge base is keyed by. No request or state value appears in either message.

Emulator: the first half-pair is refused correctly. For the second half-pair the emulator answers ValidationException with the mirror image of the first sentence: 'Dimension RAG_KNOWLEDGE_BASE_ARN is required when RAG_NUMBER_OF_RESULTS is set.' The status (400) and the error code (ValidationException) are right; only the message diverges, which shows the handler derives the text from one symmetric "X is required when Y is set" template over the pair rather than serving the two distinct sentences AWS serves.

Why: a client that branches on (or surfaces, or regression-tests) the refusal text — the common pattern for distinguishing "you forgot the result count" from "you gave a result count for no knowledge base" — mis-attributes the missing dimension. Operators reading the message are pointed at the wrong key, and a parity assertion on the refusal wording fails even though the request was correctly rejected.

Fix: in the AddCandidate handler's input validation for LeaderboardCandidateConfig.CustomerModelConfig.Dimensions — the RAG pair-consistency check. It must emit the two refusals asymmetrically: the "Dimension RAG_NUMBER_OF_RESULTS is required when RAG_KNOWLEDGE_BASE_ARN is set." sentence only when the knowledge-base ARN is present without a result count, and the literal "RAG dimensions require RAG_KNOWLEDGE_BASE_ARN." sentence whenever a RAG_* dimension is present without RAG_KNOWLEDGE_BASE_ARN, rather than templating one sentence over whichever key is absent.

Traces: check sagemaker.add-candidate-rag-dimension-without-its-pair-rejected (the kb-only assertion passes; the count-only assertion fails on the message).

## Evidence
Check: sagemaker.add-candidate-rag-dimension-without-its-pair-rejected [mismatch]

AddCandidate(LeaderboardArn=<board>, CandidateConfig.CustomerModelConfig.Dimensions=[{RAG_NUMBER_OF_RESULTS: "12"}] with no RAG_KNOWLEDGE_BASE_ARN)

Expected (AWS): ("ValidationException", "RAG dimensions require RAG_KNOWLEDGE_BASE_ARN.")
Actual (emulator): ("ValidationException", "Dimension RAG_KNOWLEDGE_BASE_ARN is required when RAG_NUMBER_OF_RESULTS is set.")

Replay assertion:
  AssertionError: a result count without a knowledge base was answered ('ValidationException', 'Dimension RAG_KNOWLEDGE_BASE_ARN is required when RAG_NUMBER_OF_RESULTS is set.')

Control in the same check that PASSES (so the divergence is the count-only branch specifically):
  Dimensions=[{RAG_KNOWLEDGE_BASE_ARN: <kb arn>}] -> ("ValidationException", "Dimension RAG_NUMBER_OF_RESULTS is required when RAG_KNOWLEDGE_BASE_ARN is set.") — matches AWS.

Smithy reference: com.amazonaws.sagemaker#LeaderboardCustomerModelConfig doc — "You must specify RAG_KNOWLEDGE_BASE_ARN and RAG_NUMBER_OF_RESULTS together"; AddCandidate errors: ConflictException, ResourceLimitExceeded, ResourceNotFound (ValidationException is a service-common error).

## Steps to Reproduce
1. Import an evaluation-criteria JsonDoc into a private hub and create a leaderboard (as the check does), giving a LeaderboardArn and an EvalCriteriaArn.
2. Call AddCandidate with CandidateConfig.CustomerModelConfig = {ModelRef: <model>, EvalCriteriaArn: <criteria>, Dimensions: [{Key: "RAG_NUMBER_OF_RESULTS", Value: "12"}]} and one EvaluationResults entry.
3. Observe the refusal: code ValidationException (correct), message 'Dimension RAG_KNOWLEDGE_BASE_ARN is required when RAG_NUMBER_OF_RESULTS is set.' AWS answers 'RAG dimensions require RAG_KNOWLEDGE_BASE_ARN.'
4. For contrast, repeat with Dimensions = [{Key: "RAG_KNOWLEDGE_BASE_ARN", Value: <bedrock kb arn>}] only: the emulator's message there matches AWS, confirming the two branches must not share one template.
