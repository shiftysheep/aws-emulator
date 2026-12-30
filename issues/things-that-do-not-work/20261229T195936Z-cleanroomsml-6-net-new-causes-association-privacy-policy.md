Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cleanroomsml.association-max-artifact-size-outside-range-rejected cleanroomsml.association-unknown-metrics-noise-level-rejected cleanroomsml.association-container-log-type-mismatch-rejected cleanroomsml.inference-job-accept-type-with-line-feed-rejected cleanroomsml.inference-job-environment-over-sixteen-entries-rejected cleanroomsml.configured-model-algorithm-missing-image-tag-rejected cleanroomsml.configured-model-algorithm-delete-leaves-association-dangling
Issue-Shape-Id: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Key: cleanroomsml.association-max-artifact-size-outside-range-rejected|run#10|AssertionError|assert got == ("ValidationException", expected), (
Issue-Key: cleanroomsml.association-unknown-metrics-noise-level-rejected|run#9|AssertionError|assert got == ("ValidationException", expected), (
Issue-Key: cleanroomsml.association-container-log-type-mismatch-rejected|_refusal#29|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: cleanroomsml.inference-job-accept-type-with-line-feed-rejected|run#17|AssertionError|assert got == ("ValidationException", (
Issue-Key: cleanroomsml.inference-job-environment-over-sixteen-entries-rejected|run#18|AssertionError|assert got == ("ValidationException", (
Issue-Key: cleanroomsml.configured-model-algorithm-missing-image-tag-rejected|_refusal#13|AssertionError|raise AssertionError(f"expected the request to be refused, but it succeeded: {result!r}")
Issue-Key: cleanroomsml|DeleteConfiguredModelAlgorithm|ConflictException
Issue-Finder-Service: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Trace-Services: com.amazonaws.cleanroomsml#AWSStarkControlService
Issue-Commit: f21a9be4d2bb447d2e3d32d0d8d54d14e106ad85

# cleanroomsml: 6 net-new causes — association privacy-policy validation (constraint-message rendering, enum set order, container-log cross-field rules), inference-job input validation ordering, unverified training image, and a wrong dependency guard on DeleteConfiguredModelAlgorithm

> _Note: this issue was identified against the code base at commit `f21a9be4d2bb447d2e3d32d0d8d54d14e106ad85`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfiguredModelAlgorithmAssociation

## Description
Six independent root causes in the Clean Rooms ML control plane, all grounded in failing behavioral checks. Each is numbered with its own failing check ids; all six must be closed.

Cause 1 of 6: a double @range bound is rendered without its fractional part in the ValidationException message.
AWS: Smithy TrainedModelArtifactMaxSize$value is a double with @range {min: 0.01, max: 100.0}; CreateConfiguredModelAlgorithmAssociation declares ValidationException (400). AWS renders the upper-bound violation as `1 validation error detected: Value at 'privacyConfiguration.policies.trainedModels.maxArtifactSize.value' failed to satisfy constraint: Member must have value less than or equal to 100.0` — fixed text is everything but the member path and the bound; the bound is the double from the model, printed as a double (`100.0`), and the member path comes from the request's shape location.
Emulator: answers ValidationException with `... Member must have value less than or equal to 100` — the bound is formatted as an integer, dropping `.0`. (The lower bound `greater than or equal to 0.01` is rendered correctly, so only bounds whose fractional part is zero diverge.)
Why: a client that asserts on, logs, or parses the validation sentence (and any test or support tool keyed on the exact AWS text) sees a message AWS never emits; the limit itself is also misreported as 100 rather than 100.0.
Fix: the constraint-message renderer for double @range violations in this service's request validation — it must format a double bound as a double, not via an integer path.
Traces: cleanroomsml.association-max-artifact-size-outside-range-rejected.

Cause 2 of 6: an enum @enum value set is listed in model-declaration order instead of AWS's order.
AWS: Smithy NoiseLevelType declares values HIGH, MEDIUM, LOW, NONE; MetricsConfigurationPolicy$noiseLevel is required. For an unknown value AWS answers ValidationException (400) `1 validation error detected: Value at 'privacyConfiguration.policies.trainedModels.containerMetrics.noiseLevel' failed to satisfy constraint: Member must satisfy enum value set: [HIGH, LOW, MEDIUM, NONE]` — the set is rendered sorted, not in declaration order. Fixed text is the sentence frame and the bracketed set; the member path is taken from the request.
Emulator: answers ValidationException with `... Member must satisfy enum value set: [HIGH, MEDIUM, LOW, NONE]` — the model's declaration order.
Why: the enumerated set is part of the error contract a caller reads to learn the accepted values; the emulator's ordering differs from AWS for every enum whose declaration order is not sorted, so any text comparison against AWS fails.
Fix: the enum constraint-message renderer in this service's request validation — sort the value set before rendering it.
Traces: cleanroomsml.association-unknown-metrics-noise-level-rejected.

Cause 3 of 6: the container-logs privacy policy's cross-field rules are not enforced — invalid combinations are accepted with 200.
AWS: recorded behavior only (Smithy LogsConfigurationPolicy models logType, filterPattern and logRedactionConfiguration independently and states no cross-field rule; the operation declares ValidationException 400). AWS refuses a containerLogs entry that pairs logType ERROR_SUMMARY with a filterPattern: ValidationException, message `You provided a filter pattern for an ERROR_SUMMARY log type. Provide a filter pattern with a log type:ALL or provide a log type:ERROR_SUMMARY without a filter pattern and try again.` It likewise refuses logType ALL paired with a logRedactionConfiguration: ValidationException, `You provided a log redaction configuration with a log type: ALL. Provide a log redaction configuration with log type: ERROR_SUMMARY and try again.` Both messages are entirely fixed text — no value from the request appears in them.
Emulator: accepts the ERROR_SUMMARY+filterPattern association, answering HTTP 200 with a configuredModelAlgorithmAssociationArn, and stores the association. (The ALL+redaction case is not reached by the check but shares the missing rule.)
Why: a caller gets an association whose log policy AWS would never have created; against real AWS the same template fails at deploy time, so an estate validated only against the emulator breaks on promotion, and the stored policy is one the service cannot honor.
Fix: CreateConfiguredModelAlgorithmAssociation's request validation for privacyConfiguration.policies.trainedModels.containerLogs — add the two cross-field checks before any state is written.
Traces: cleanroomsml.association-container-log-type-mismatch-rejected.

Cause 4 of 6: StartTrainedModelInferenceJob resolves/authorizes the trained model before validating its own input, so constraint violations come back as AccessDeniedException.
AWS: Smithy StartTrainedModelInferenceJobRequest$environment is a map with @length {min: 0, max: 16}, and InferenceOutputConfiguration$accept has @pattern `^.*$` with @length max 256 (so a value containing a line feed violates the pattern). AWS validates the request shape first and answers ValidationException (400): for the accept value `1 validation error detected: Value at 'outputConfiguration.accept' failed to satisfy constraint: Member must satisfy regular expression pattern: .*`, and for a 17-entry map `1 validation error detected: Value at 'environment' failed to satisfy constraint: Member must have length less than or equal to 16`. In both sentences only the member path and the bound/pattern vary — they are the modelled location, the modelled bound and the modelled pattern. Only a request that passes validation reaches resource resolution.
Emulator: for both malformed requests answers AccessDeniedException (403) `Configured Model Algorithm Association not found for Trained Model <trainedModelArn>. because no resource-based policy allows the cleanrooms-ml:StartTrainedModelInferenceJob action` — i.e. it skips the accept @pattern and the environment @length checks entirely and refuses on the unresolvable trained model instead.
Why: the caller gets a 403 authorization error for what is a 400 client-input error, so retry/credential logic fires instead of the request being corrected, and the member that is actually wrong is never named. It also means neither modelled constraint is enforced at all: a well-authorized caller can submit a 17-entry environment or a multi-line accept type.
Fix: StartTrainedModelInferenceJob's handler/validation ordering — run input-shape validation (environment map length, outputConfiguration.accept pattern and length) before resolving the trained model or evaluating resource policy.
Traces: cleanroomsml.inference-job-accept-type-with-line-feed-rejected, cleanroomsml.inference-job-environment-over-sixteen-entries-rejected.

Cause 5 of 6: CreateConfiguredModelAlgorithm does not verify that the training container image exists in the registry.
AWS: Smithy ContainerConfig$imageUri is required, @length 1..255, @pattern `^.*$`; the operation declares ValidationException (400). AWS resolves the image through ecr:BatchGetImage and refuses a URI naming a tag the repository does not hold: ValidationException, message `Failed to call ecr:BatchGetImage with reason : ImageNotFound-Requested image not found, on registry ID: <registryId>, repository name: <repositoryName>. Please provide a valid Image URI.` The fixed text is the frame; `<registryId>` is the account id of the registry in the submitted imageUri and `<repositoryName>` is the repository parsed from it. Nothing is created and the name never appears in ListConfiguredModelAlgorithms; once the tag is pushed the identical request succeeds.
Emulator: accepts the request, answers HTTP 200 and returns a configuredModelAlgorithmArn for an image tag that does not exist in the repository.
Why: a caller believes an algorithm is usable when its training image cannot be pulled; the failure surfaces much later (or never, in the emulator) instead of at create time, and the "push the tag, then create" workflow cannot be exercised because the pre-push create already succeeded.
Fix: CreateConfiguredModelAlgorithm's validation — resolve trainingContainerConfig.imageUri (and inferenceContainerConfig.imageUri) against the registry before creating state, and emit the ValidationException above when the image is absent.
Traces: cleanroomsml.configured-model-algorithm-missing-image-tag-rejected.

Cause 6 of 6: DeleteConfiguredModelAlgorithm refuses with ConflictException when an association references the algorithm; AWS deletes it and leaves the association dangling.
AWS: recorded behavior only (DeleteConfiguredModelAlgorithm declares ConflictException 409, but not for this case). AWS deletes a configured model algorithm that a configured-model-algorithm association still names: the delete returns 200, a subsequent GetConfiguredModelAlgorithm answers ResourceNotFoundException `Configured Model Algorithm: <arn> not found.` (and so does a second delete), while the association survives unchanged — its name, configuredModelAlgorithmArn, createTime and updateTime are untouched and it is still returned by ListConfiguredModelAlgorithmAssociations, pointing at the now-absent algorithm.
Emulator: refuses the delete with ConflictException (409) `Resource <algorithmArn> cannot be deleted because <n> resource(s) depend on it: <associationArn>` — a dependency guard AWS does not apply, with an emulator-authored message.
Why: a legitimate delete is blocked outright, so teardown of an estate in dependency-free order fails and clients see a 409 where AWS returns 200. Conversely, code written against the emulator never handles the dangling association AWS really leaves behind.
Fix: DeleteConfiguredModelAlgorithm's handler/state — drop the association dependency guard; the algorithm's deletion must not cascade to or be blocked by its associations.
Traces: cleanroomsml.configured-model-algorithm-delete-leaves-association-dangling.

Note: the two trained-model checks in this suite are blocked by unimplemented CreateTrainedModel/ListTrainedModels stubs and are already filed; they are not part of this issue.

## Evidence
Cause 1 — association-max-artifact-size-outside-range-rejected: value 100.01 for privacyConfiguration.policies.trainedModels.maxArtifactSize.value.
  expected: ('ValidationException', "1 validation error detected: Value at 'privacyConfiguration.policies.trainedModels.maxArtifactSize.value' failed to satisfy constraint: Member must have value less than or equal to 100.0")
  actual:   ('ValidationException', "1 validation error detected: Value at 'privacyConfiguration.policies.trainedModels.maxArtifactSize.value' failed to satisfy constraint: Member must have value less than or equal to 100")

Cause 2 — association-unknown-metrics-noise-level-rejected: noiseLevel 'EXTREME'.
  expected: ('ValidationException', "... containerMetrics.noiseLevel' failed to satisfy constraint: Member must satisfy enum value set: [HIGH, LOW, MEDIUM, NONE]")
  actual:   ('ValidationException', "... containerMetrics.noiseLevel' failed to satisfy constraint: Member must satisfy enum value set: [HIGH, MEDIUM, LOW, NONE]")

Cause 3 — association-container-log-type-mismatch-rejected: containerLogs entry {'logType': 'ERROR_SUMMARY', 'filterPattern': 'Traceback'}.
  expected: ValidationException "You provided a filter pattern for an ERROR_SUMMARY log type. Provide a filter pattern with a log type:ALL or provide a log type:ERROR_SUMMARY without a filter pattern and try again."
  actual:   HTTP 200 — 'expected the call to be refused, but it succeeded: {... 'configuredModelAlgorithmAssociationArn': 'arn:aws:cleanrooms-ml:<region>:<account>:membership/<uuid>/configured-model-algorithm-association/<id>'}'

Cause 4 — inference-job-accept-type-with-line-feed-rejected: accept 'text/csv\napplication/json'.
  expected: ('ValidationException', "1 validation error detected: Value at 'outputConfiguration.accept' failed to satisfy constraint: Member must satisfy regular expression pattern: .*")
  actual:   ('AccessDeniedException', 'Configured Model Algorithm Association not found for Trained Model arn:aws:cleanrooms-ml:<region>:<account>:membership/<uuid>/trained-model/<name>. because no resource-based policy allows the cleanrooms-ml:StartTrainedModelInferenceJob action')  [HTTP 403 instead of 400]
  inference-job-environment-over-sixteen-entries-rejected: environment with 17 entries.
  expected: ('ValidationException', "1 validation error detected: Value at 'environment' failed to satisfy constraint: Member must have length less than or equal to 16")
  actual:   the same AccessDeniedException 403 as above.

Cause 5 — configured-model-algorithm-missing-image-tag-rejected: trainingContainerConfig.imageUri naming tag ':v2' absent from the repository.
  expected: ('ValidationException', 'Failed to call ecr:BatchGetImage with reason : ImageNotFound-Requested image not found, on registry ID: <account>, repository name: <repo>. Please provide a valid Image URI.')
  actual:   HTTP 200 — 'expected the request to be refused, but it succeeded: <configuredModelAlgorithmArn>'

Cause 6 — configured-model-algorithm-delete-leaves-association-dangling: DeleteConfiguredModelAlgorithm while one association names the algorithm.
  expected: HTTP 200 (no body); the association survives unchanged and still lists.
  actual:   botocore.errorfactory.ConflictException: An error occurred (ConflictException) when calling the DeleteConfiguredModelAlgorithm operation: Resource arn:aws:cleanrooms-ml:<region>:<account>:configured-model-algorithm/<id> cannot be deleted because 1 resource(s) depend on it: arn:aws:cleanrooms-ml:<region>:<account>:membership/<uuid>/configured-model-algorithm-association/<id>  [HTTP 409]

## Steps to Reproduce
Replay the behavioral suite against the emulator and re-run the six checks listed in trace_ids. By hand, against the emulator endpoint:
1. (Causes 1,2,3) Create a configured model algorithm and a single-member collaboration + membership, then call CreateConfiguredModelAlgorithmAssociation with, in turn: privacyConfiguration.policies.trainedModels.maxArtifactSize = {unit: GB, value: 100.01} — observe the bound rendered '100' not '100.0'; containerMetrics.noiseLevel = 'EXTREME' (client-side parameter validation disabled) — observe the enum set in declaration order; containerLogs = [{allowedAccountIds: [<account>], logType: 'ERROR_SUMMARY', filterPattern: 'Traceback'}] — observe HTTP 200 instead of ValidationException.
2. (Cause 4) With that membership and association, call StartTrainedModelInferenceJob (parameter validation disabled) naming a trainedModelArn that does not exist, once with outputConfiguration.accept = 'text/csv\napplication/json' and once with a 17-entry environment map — observe AccessDeniedException 403 in place of the two ValidationExceptions.
3. (Cause 5) Create an ECR repository and push tag v1 only, then call CreateConfiguredModelAlgorithm with trainingContainerConfig.imageUri = '<repositoryUri>:v2' — observe HTTP 200 and an ARN.
4. (Cause 6) Create an algorithm, associate it with a membership, then call DeleteConfiguredModelAlgorithm on the algorithm — observe ConflictException 409 instead of a successful delete that leaves the association dangling.
