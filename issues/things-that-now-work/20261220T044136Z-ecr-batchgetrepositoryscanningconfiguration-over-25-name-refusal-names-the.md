Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ecr.batch-get-repository-scanning-configuration-too-many-names-rejected
Issue-Shape-Id: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Key: ecr.batch-get-repository-scanning-configuration-too-many-names-rejected|run#10|AssertionError|assert message == expected, f"expected message {expected!r}, got {message!r}"
Issue-Finder-Service: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Trace-Services: com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921
Issue-Commit: 4164067afb2d4b8914a00ca1f30f1ee669c19977

# ecr: BatchGetRepositoryScanningConfiguration over-25-name refusal names the internal shape 'RepositoryNameList' and drops 'Member' from the constraint sentence

> _Note: this issue was identified against the code base at commit `4164067afb2d4b8914a00ca1f30f1ee669c19977`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchGetRepositoryScanningConfiguration

## Description
Cause 1 of 1: the InvalidParameterException raised for a repositoryNames list longer than its modeled maximum is worded with the emulator's internal list-shape name instead of the wire member name, and omits the 'Member must have' wording AWS uses for a list-length constraint.

AWS: Smithy (com.amazonaws.ecr) — BatchGetRepositoryScanningConfiguration input member `repositoryNames` targets `ScanningConfigurationRepositoryNameList` with @length min 1 / max 25, and the operation models InvalidParameterException (client, HTTP 400). A request carrying 26 names is refused with code InvalidParameterException and the message "Invalid parameter at 'repositoryNames' failed to satisfy constraint: 'Member must have length less than or equal to 25'". Fixed text of the template: "Invalid parameter at '" … "' failed to satisfy constraint: 'Member must have length less than or equal to " … "'"; the variable parts are the offending INPUT MEMBER name as it appears on the wire (`repositoryNames` for this operation) and the modeled maximum (25 here, taken from that member's @length). A request at exactly the limit (25 names) is accepted and answers 200 with one failure entry per non-existent repository — the emulator does that part correctly.

Emulator: returns the right code and status, but the message is "Invalid parameter at 'RepositoryNameList' failed to satisfy constraint: 'Must have length less than or equal to 25'" — it substitutes the internal/shape-ish name 'RepositoryNameList' (which is not even the model's shape name, `ScanningConfigurationRepositoryNameList`, and is never a wire name) for the member name, and renders the constraint clause as 'Must have length …' instead of 'Member must have length …'.

Why: a client that matches, logs or surfaces the refusal text sees a member name that does not exist in the request it sent, so it cannot point a user (or a retry/trimming routine) at `repositoryNames`; anything keying on AWS's constraint sentence ('Member must have length less than or equal to N') fails to match. Because the code and status are right, the divergence is invisible until the message is parsed or shown.

Fix: the input-constraint validation/message formatter behind BatchGetRepositoryScanningConfiguration (shared list-length validator) — it must interpolate the wire member name of the failing member, not the list shape name, and must emit the 'Member must have length less than or equal to <max>' clause for a list-length violation.

Note: the open issue 20261217T001232Z-ecr-control-plane-refusals-are-emulator-worded-or.md collects other ECR control-plane refusal-wording divergences, but it does not carry this operation or this check's replay key, so this cause is filed separately.

Traces: ecr.batch-get-repository-scanning-configuration-too-many-names-rejected.

## Evidence
Check ecr.batch-get-repository-scanning-configuration-too-many-names-rejected, assertion at check line 46:
AssertionError: expected message "Invalid parameter at 'repositoryNames' failed to satisfy constraint: 'Member must have length less than or equal to 25'", got "Invalid parameter at 'RepositoryNameList' failed to satisfy constraint: 'Must have length less than or equal to 25'"

Error code matched (InvalidParameterException) and the 25-name call succeeded with 25 failure entries; only the message text of the over-limit refusal diverges.

Diverging values, exactly:
- expected member name in the message: 'repositoryNames'  -> emulator emits 'RepositoryNameList'
- expected constraint clause: 'Member must have length less than or equal to 25' -> emulator emits 'Must have length less than or equal to 25'

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite (check ecr.batch-get-repository-scanning-configuration-too-many-names-rejected).
2. Call ecr.batch_get_repository_scanning_configuration(repositoryNames=[<25 distinct names>]) — expect HTTP 200 with 25 entries in `failures` (none of the repositories exist). The emulator already does this.
3. Call ecr.batch_get_repository_scanning_configuration(repositoryNames=[<the same 25 names> + <one more>]) — 26 names.
4. Observe the ClientError: Code is InvalidParameterException (correct), but Message is "Invalid parameter at 'RepositoryNameList' failed to satisfy constraint: 'Must have length less than or equal to 25'" instead of AWS's "Invalid parameter at 'repositoryNames' failed to satisfy constraint: 'Member must have length less than or equal to 25'".
