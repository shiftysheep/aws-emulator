Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock__kms.automated-reasoning-policy-cmk-without-caller-kms-permission-rejected bedrock__kms.automated-reasoning-policy-key-pending-deletion-rejected bedrock__kms.guardrail-key-denying-bedrock-grants-rejected bedrock__kms.guardrail-key-change-moves-bedrock-grants bedrock__kms.model-evaluation-job-customer-key-by-bare-id-rejected bedrock__kms.knowledge-base-evaluation-job-cmk-caller-without-key-grant-rejected
Issue-Key: bedrock__kms.automated-reasoning-policy-cmk-without-caller-kms-permission-rejected|_refusal#20|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: bedrock__kms.automated-reasoning-policy-key-pending-deletion-rejected|_refused#15|AssertionError|raise AssertionError(f"the request was accepted: {got!r}")
Issue-Key: bedrock__kms.guardrail-key-denying-bedrock-grants-rejected|run#8|AssertionError|raise AssertionError("a guardrail was created with a key that denies grants through Bedrock")
Issue-Key: bedrock__kms.guardrail-key-change-moves-bedrock-grants|_until#9|Timeout|time.sleep(2.0)
Issue-Key: bedrock__kms.model-evaluation-job-customer-key-by-bare-id-rejected|run#15|AssertionError|raise AssertionError(f"the job naming the bare key id was accepted: {stray!r}")
Issue-Key: bedrock__kms.knowledge-base-evaluation-job-cmk-caller-without-key-grant-rejected|run#42|AssertionError|assert got == _REFUSED, f"refusal was {got!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService com.amazonaws.kms#TrentService
Issue-Commit: 4a63deb1fc76bf3d9e0906361eeec93923b61a06

# Bedrock customer-managed-key handling: no key permission/state checks, no grants, bare key ids accepted, RAG taskType over-validated (4 causes)

> _Note: this issue was identified against the code base at commit `4a63deb1fc76bf3d9e0906361eeec93923b61a06`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGuardrail

## Description
Four net-new root causes where Bedrock resources take a customer-managed KMS key. All four must be closed before submitting.

Cause 1 of 4: Bedrock never checks that the caller and the key allow the encryption.
AWS: creating a Bedrock resource with a customer-managed key validates the key before the resource exists - CreateAutomatedReasoningPolicy with a kmsKeyArn the caller has no KMS permission for is refused; the same call naming a key in PendingDeletion is refused; CreateGuardrail with a key whose policy denies grant creation through Bedrock is refused with AccessDeniedException "You don't have sufficient permissions for this KMS key." (fixed text, no variable parts).
Emulator: all three are accepted - HTTP 200 with a policyArn/definitionHash (e.g. the policy is created with version DRAFT), and the guardrail is created with the grant-denying key.
Why: a client believes its key policy and key state protect Bedrock resources; the emulator creates resources that AWS refuses, so encryption-authorization regressions are invisible and the negative path cannot be tested.
Fix: the CMK validation step of the CreateAutomatedReasoningPolicy and CreateGuardrail handlers (caller kms permission, key state, grant creation).
Traces: bedrock__kms.automated-reasoning-policy-cmk-without-caller-kms-permission-rejected, bedrock__kms.automated-reasoning-policy-key-pending-deletion-rejected, bedrock__kms.guardrail-key-denying-bedrock-grants-rejected

Cause 2 of 4: a CMK-encrypted guardrail creates no KMS grant.
AWS: creating a guardrail with a customer-managed key creates a grant on that key whose EncryptionContextSubset constraint names aws:bedrock:guardrail-id = <guardrailId>; pointing the guardrail at another key moves the grant (the new key gains it, the old key loses it).
Emulator: ListGrants on the key never shows a grant for the guardrail, so the check exhausted its budget waiting for one.
Why: a client auditing which principals can use its key (ListGrants, key-policy review, grant retirement on delete) sees nothing, and cannot verify that rotating the guardrail's key moves access.
Fix: guardrail create/update must create and retire KMS grants on the configured key (CreateGuardrail/UpdateGuardrail KMS integration).
Traces: bedrock__kms.guardrail-key-change-moves-bedrock-grants

Cause 3 of 4: customerEncryptionKeyId accepts a bare key id.
AWS: CreateEvaluationJob's customerEncryptionKeyId must match the KMS ARN/alias pattern; a bare key id is refused with ValidationException "1 validation error detected: Value '<keyId>' at 'customerEncryptionKeyId' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws(-[^:]+)?:kms:[a-zA-Z0-9-]*:[0-9]{12}:((key/[a-zA-Z0-9-]{36})|(alias/[a-zA-Z0-9-_/]+))" - fixed text with the supplied value and the modelled pattern - and no job is listed under that name.
Emulator: the job is created and an evaluation-job ARN is returned.
Why: a client that passes a key id where AWS demands an ARN passes here and fails in production, and a job is left behind that AWS would never have.
Fix: CreateEvaluationJob input validation for customerEncryptionKeyId.
Traces: bedrock__kms.model-evaluation-job-customer-key-by-bare-id-rejected

Cause 4 of 4: knowledge-base evaluation task types are validated against the model-evaluation enum.
AWS: a knowledge-base (RAG) evaluation job may carry taskType "General" in evaluationConfig.automated.datasetMetricConfigs; the recorded call is admitted past shape validation and refused only by the key check with ValidationException "Session does not have permission to describe KMS keyArn." until the caller is granted KMS access, after which the identical request succeeds. (Smithy: EvaluationTaskType is a constrained string - @length 1-63, @pattern ^[A-Za-z0-9]+$ - whose value list is [Summarization, Classification, QuestionAndAnswer, Generation, Custom]; Hypothesis: the service validates the RAG task type against the knowledge-base task set rather than that list.)
Emulator: the request is refused with "1 validation error detected: Value at 'evaluationConfig.automated.datasetMetricConfigs.1.member.taskType' failed to satisfy constraint: Member must satisfy enum value set: [Summarization, Classification, QuestionAndAnswer, Generation, Custom]", so no knowledge-base evaluation job can be created and the KMS-permission behaviour behind it is unreachable.
Why: a legitimate RAG evaluation job is rejected outright, and the caller is told its task type is invalid rather than that its KMS access is missing.
Fix: CreateEvaluationJob validation of datasetMetricConfigs.taskType for knowledge-base/RAG applications, and the KMS describe-permission check it should reach.
Traces: bedrock__kms.knowledge-base-evaluation-job-cmk-caller-without-key-grant-rejected

## Evidence
Cause 1: automated-reasoning-policy-cmk-without-caller-kms-permission-rejected - "expected the call to be refused, but it succeeded" HTTP 200 policyArn .../000002b698kl version DRAFT; automated-reasoning-policy-key-pending-deletion-rejected - "the request was accepted: 'arn:...:automated-reasoning-policy/0000029rcrh5'"; guardrail-key-denying-bedrock-grants-rejected - "a guardrail was created with a key that denies grants through Bedrock", expected ('AccessDeniedException', "You don't have sufficient permissions for this KMS key.").
Cause 2: check timed out after 60.0s while polling kms ListGrants for a grant whose EncryptionContextSubset['aws:bedrock:guardrail-id'] equals the guardrail id.
Cause 3: "the job naming the bare key id was accepted: 'arn:aws:bedrock:us-west-2:<account>:evaluation-job/000002ahxigb'", expected the customerEncryptionKeyId pattern ValidationException.
Cause 4: refusal was ('ValidationException', "1 validation error detected: Value at 'evaluationConfig.automated.datasetMetricConfigs.1.member.taskType' failed to satisfy constraint: Member must satisfy enum value set: [Summarization, Classification, QuestionAndAnswer, Generation, Custom]"), expected ('ValidationException', 'Session does not have permission to describe KMS keyArn.') for a taskType of 'General'.

## Steps to Reproduce
Cause 1: (a) CreateAutomatedReasoningPolicy naming a CMK the calling role has no kms permissions for; (b) ScheduleKeyDeletion on a key then CreateAutomatedReasoningPolicy naming it; (c) CreateGuardrail with a key whose policy denies kms:CreateGrant via bedrock.amazonaws.com.
Cause 2: CreateGuardrail with kmsKeyId=<cmk A>, then kms ListGrants on A; UpdateGuardrail to <cmk B> and ListGrants on both.
Cause 3: CreateEvaluationJob with customerEncryptionKeyId=<bare 36-char key id>.
Cause 4: CreateEvaluationJob for a knowledge-base evaluation with datasetMetricConfigs[0].taskType='General' and a customerEncryptionKeyId the caller cannot yet describe.
