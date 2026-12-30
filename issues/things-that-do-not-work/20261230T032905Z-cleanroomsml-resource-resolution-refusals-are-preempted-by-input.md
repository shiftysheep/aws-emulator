Issue-Source: trace-sweep-divergence
Issue-Trace: cleanroomsml-audience-generation-seed-role-arn-pattern
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cleanroomsml-audience-generation-seed-role-arn-pattern cleanroomsml-trained-model-missing-association-refused-before-hyperparameter-bound cleanroomsml-training-dataset-column-type-enum
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml|StartAudienceGenerationJob|4xx->4xx|$.message
Issue-Key: cleanroomsml|StartAudienceGenerationJob|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cleanroomsml|StartAudienceGenerationJob|4xx->4xx|status
Issue-Key: cleanroomsml|CreateTrainedModel|4xx->4xx|$.message
Issue-Key: cleanroomsml|CreateTrainedModel|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: cleanroomsml|CreateTrainedModel|4xx->4xx|status
Issue-Key: cleanroomsml|CreateTrainingDataset|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Trace-Services: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Commit: 59dcbdce74ca3b862de9cba3d5b9c0fbc9b85f52

# cleanroomsml resource-resolution refusals are preempted by input validation, and list-of-enum constraint messages are rendered at the wrong member path

> _Note: this issue was identified against the code base at commit `59dcbdce74ca3b862de9cba3d5b9c0fbc9b85f52`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartAudienceGenerationJob

## Description
Three independent root causes in the Clean Rooms ML control plane, all grounded in replayed wire fixture steps. Causes 1 and 2 are the same family: AWS refuses these requests at resource resolution / resource-policy evaluation with AccessDeniedException (403) and never reaches the modelled shape constraint, while the emulator enforces the shape constraint first and answers ValidationException (400). Cause 3 is the rendering of a constraint violation on a list of enums. All three must be closed.

Cause 1 of 3: StartAudienceGenerationJob answers a 400 ValidationException on seedAudience.roleArn's @pattern where AWS answers a 403 AccessDeniedException.
AWS: Smithy StartAudienceGenerationJob declares AccessDeniedException (403) and ValidationException (400); AudienceGenerationJobDataSource$roleArn is required, @length 20..2048, @pattern ^arn:aws[-a-z]*:iam::[0-9]{12}:role/.+$ (recorded behavior for the precedence itself: the model states no ordering). For a seedAudience.roleArn that is not an assumable Clean Rooms ML role — including an ARN that is not a role ARN at all, e.g. an iam user ARN — AWS does not report the pattern violation. It resolves/authorizes the role and refuses with HTTP 403, x-amzn-errortype AccessDeniedException, message `Provided role arn: <roleArn> is Invalid. Please pass a valid role arn. because no resource-based policy allows the cleanrooms-ml:StartAudienceGenerationJob action`. Fixed text: `Provided role arn: `, ` is Invalid. Please pass a valid role arn. because no resource-based policy allows the cleanrooms-ml:StartAudienceGenerationJob action`. The only variable part is <roleArn>, taken verbatim from the request's seedAudience.roleArn; the action name is this operation's fixed cleanrooms-ml action.
Emulator: answers HTTP 400 with x-amzn-errortype ValidationException and message `1 validation error detected: Value at 'seedAudience.roleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[-a-z]*:iam::[0-9]{12}:role/.+` — the modelled @pattern check fires and the role is never resolved.
Why: the caller gets a 400 client-input class where AWS gives a 403 authorization class, so SDK retry/credential-refresh and IAM-remediation paths that key on AccessDeniedException never fire, and error-code branching written against AWS takes the wrong arm. The caller is told its ARN is syntactically malformed when the real problem AWS reports is that no resource-based policy grants the action.
Fix: StartAudienceGenerationJob's handler/validation ordering — resolve and authorize seedAudience.roleArn before the modelled shape validation of that member, and emit the AccessDeniedException above for a roleArn the service cannot assume.
Traces: cleanroomsml-audience-generation-seed-role-arn-pattern#task#1.

Cause 2 of 3: CreateTrainedModel enforces the hyperparameters map bound before resolving configuredModelAlgorithmAssociationArn, so a missing association comes back as a 400 ValidationException instead of a 403 AccessDeniedException.
AWS: Smithy CreateTrainedModel declares AccessDeniedException (403), ResourceNotFoundException (404) and ValidationException (400); CreateTrainedModelRequest$hyperparameters targets HyperParameters, a map with @length {min 0, max 100} (recorded behavior for the precedence). When configuredModelAlgorithmAssociationArn names an association that does not exist in the collaboration, AWS refuses before applying the hyperparameters bound: HTTP 403, x-amzn-errortype AccessDeniedException, message `CONFIGURED_MODEL_ALGORITHM_ASSOCIATION: <associationArn> not found in the collaboration: <collaborationId>. Please ensure the arn is correct and that it exists in the collaboration. because no resource-based policy allows the cleanrooms-ml:CreateTrainedModel action`. Fixed text: the `CONFIGURED_MODEL_ALGORITHM_ASSOCIATION: ` prefix, ` not found in the collaboration: `, and ` Please ensure the arn is correct and that it exists in the collaboration. because no resource-based policy allows the cleanrooms-ml:CreateTrainedModel action`. Variable parts: <associationArn> is the request's configuredModelAlgorithmAssociationArn and <collaborationId> is the collaboration UUID of the membership named by the path's membershipIdentifier, both read from the request and the service's state.
Emulator: answers HTTP 400, x-amzn-errortype ValidationException, message `1 validation error detected: Value at 'hyperparameters' failed to satisfy constraint: Member must have length less than or equal to 100` — the map-length check runs first and the unresolvable association is never reported.
Why: same class inversion as Cause 1 — a 400 where AWS gives 403 — and the response names the wrong member entirely, so a client correcting its request trims hyperparameters instead of fixing the association ARN, and the same call keeps failing. Note the open issue 'Implement cleanroomsml CreateTrainedModel: unimplemented scaffold stub' covers the operation being a scaffold; this step is not blocked by that stub (the replay reports no stub_path and the emulator does answer with a rendered validation error), so the ordering defect is net-new and must be closed in addition to it.
Fix: CreateTrainedModel's handler/validation ordering — resolve configuredModelAlgorithmAssociationArn against the membership's collaboration and evaluate the resource policy before enforcing the hyperparameters/environment map bounds.
Traces: cleanroomsml-trained-model-missing-association-refused-before-hyperparameter-bound#task#3.

Cause 3 of 3: a bad enum inside a list is reported against the element path instead of the list member, and without AWS's nested-constraint wrapper.
AWS: Smithy ColumnSchema$columnTypes targets ColumnTypeList, a list of the ColumnType enum (values USER_ID, ITEM_ID, TIMESTAMP, CATEGORICAL_FEATURE, NUMERICAL_FEATURE); CreateTrainingDataset declares ValidationException (400). For an unknown column type AWS answers HTTP 400 ValidationException naming the LIST member and wrapping the element constraint: `1 validation error detected: Value at 'trainingData.<i>.member.inputConfig.schema.<j>.member.columnTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [<values>]]`. Fixed text: the `1 validation error detected: Value at '` frame, `' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [` and the closing `]]` — i.e. the path stops at `columnTypes` and the element's constraint is nested inside `Member must satisfy constraint: [...]`. The variable parts are the indices in the member path, taken from the request's list positions, and the enum value set, taken from the model. (The ORDER of the bracketed set is not treated here as a requirement: the recording lists it as ITEM_ID, NUMERICAL_FEATURE, USER_ID, TIMESTAMP, CATEGORICAL_FEATURE, which is neither the model's declaration order nor sorted, so the set's ordering is unstable; the defect filed is the member path and the missing wrapper.)
Emulator: answers HTTP 400 ValidationException with the element path and no wrapper: `1 validation error detected: Value at 'trainingData.<i>.member.inputConfig.schema.<j>.member.columnTypes.<k>.member' failed to satisfy constraint: Member must satisfy enum value set: [<values>]` — it appends `.<k>.member` for the offending element and drops `Member must satisfy constraint: [ ... ]`.
Why: the validation sentence is the error contract a caller parses or asserts on to learn which member is wrong and which values are accepted; the emulator reports a member path AWS never emits for a list-of-enum violation, so text comparisons, support tooling and tests keyed on AWS's wording fail, and generated client code that maps the path back to a request field resolves a member that does not exist in the AWS rendering. The same rendering gap applies to every list-of-constrained-member violation in this service, not just columnTypes.
Fix: the constraint-message renderer in this service's request validation (shared by CreateTrainingDataset) — for a violation on a list member, stop the path at the list member and nest the element's constraint inside `Member must satisfy constraint: [...]`. Related but distinct: the open behavioral issue 'cleanroomsml: 6 net-new causes — association privacy-policy validation ...' covers enum-set ORDER and double-bound formatting in the same renderer, and its Cause 4 covers the OPPOSITE ordering direction for StartTrainedModelInferenceJob (emulator refuses with 403 where AWS validates); neither covers the list member path, nor Causes 1 and 2 here.
Traces: cleanroomsml-training-dataset-column-type-enum#task#7.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (16 fixtures, 137 steps, 114 passed, 23 mismatched; 3 divergence clusters, all cleanroomsml).

Cause 1 — fixture cleanroomsml-audience-generation-seed-role-arn-pattern, step task#1, StartAudienceGenerationJob:
  expected: HTTP 403, $.message = 'Provided role arn: arn:aws:iam::<account>:user/<name> is Invalid. Please pass a valid role arn. because no resource-based policy allows the cleanrooms-ml:StartAudienceGenerationJob action' (x-amzn-errortype AccessDeniedException)
  actual:   HTTP 400, x-amzn-errortype: ValidationException, $.message = "1 validation error detected: Value at 'seedAudience.roleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:aws[-a-z]*:iam::[0-9]{12}:role/.+"
  divergence keys: status, $.message, $headers.x-amzn-errortype

Cause 2 — fixture cleanroomsml-trained-model-missing-association-refused-before-hyperparameter-bound, step task#3, CreateTrainedModel:
  expected: HTTP 403, $.message = 'CONFIGURED_MODEL_ALGORITHM_ASSOCIATION: arn:aws:cleanrooms-ml:<region>:<account>:membership/<uuid>/configured-model-algorithm-association/<id> not found in the collaboration: <collaborationId>. Please ensure the arn is correct and that it exists in the collaboration. because no resource-based policy allows the cleanrooms-ml:CreateTrainedModel action' (x-amzn-errortype AccessDeniedException)
  actual:   HTTP 400, x-amzn-errortype: ValidationException, $.message = "1 validation error detected: Value at 'hyperparameters' failed to satisfy constraint: Member must have length less than or equal to 100"
  divergence keys: status, $.message, $headers.x-amzn-errortype

Cause 3 — fixture cleanroomsml-training-dataset-column-type-enum, step task#7, CreateTrainingDataset (status matches, 400 vs 400; message diverges):
  expected: "1 validation error detected: Value at 'trainingData.1.member.inputConfig.schema.3.member.columnTypes' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [ITEM_ID, NUMERICAL_FEATURE, USER_ID, TIMESTAMP, CATEGORICAL_FEATURE]]"
  actual:   "1 validation error detected: Value at 'trainingData.1.member.inputConfig.schema.3.member.columnTypes.1.member' failed to satisfy constraint: Member must satisfy enum value set: [USER_ID, ITEM_ID, TIMESTAMP, CATEGORICAL_FEATURE, NUMERICAL_FEATURE]"
  divergence key: $.message (path suffix '.1.member' added; 'Member must satisfy constraint: [...]' wrapper omitted; bracketed set order also differs, treated as unstable and not a requirement)

## Steps to Reproduce
Replay the wire corpus (replay_wire_corpus) and re-run the three fixture steps named in Issue-Trace/Issue-Step and Issue-Trace-Ids. By hand against the emulator endpoint, with client-side parameter validation disabled:
1. (Cause 1) Create a configured audience model, then call StartAudienceGenerationJob with seedAudience.roleArn set to an IAM *user* ARN (arn:aws:iam::<account>:user/<name>) instead of a role ARN — observe HTTP 400 ValidationException on the roleArn @pattern instead of HTTP 403 AccessDeniedException 'Provided role arn: ... is Invalid. Please pass a valid role arn. because no resource-based policy allows the cleanrooms-ml:StartAudienceGenerationJob action'.
2. (Cause 2) Create a collaboration and membership, then call CreateTrainedModel on that membership with configuredModelAlgorithmAssociationArn naming an association that does not exist in the collaboration AND a hyperparameters map of more than 100 entries — observe HTTP 400 ValidationException on 'hyperparameters' instead of HTTP 403 AccessDeniedException naming CONFIGURED_MODEL_ALGORITHM_ASSOCIATION.
3. (Cause 3) Call CreateTrainingDataset with trainingData[0].inputConfig.schema[2].columnTypes = ['<not a ColumnType>'] — observe the message path ending in '.1.member' and the missing 'Member must satisfy constraint: [...]' wrapper.
