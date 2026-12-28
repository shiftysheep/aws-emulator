Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-package-group-pattern-length-ceiling
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-package-group-pattern-length-ceiling
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|CreatePackageGroup|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 6bf8c7e4b64cc34720f7577b2080d004a53ae839

# codeartifact CreatePackageGroup orders the packageGroup length clause after the package-format clause

> _Note: this issue was identified against the code base at commit `6bf8c7e4b64cc34720f7577b2080d004a53ae839`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePackageGroup

## Description
One cause. Cause 1 of 1: CreatePackageGroup, member 'packageGroup'. A packageGroup value that violates BOTH the modeled @length minimum AND CodeArtifact's package-group pattern rule is correctly refused 400 ValidationException, but the emulator emits the two violation clauses in the opposite order from AWS: it reports the package-format clause first and the length clause second, where AWS reports the length clause first.

AWS: Smithy: CreatePackageGroup.packageGroup targets PackageGroupPattern, @required, @length(min 2, max 520); error ValidationException httpError 400. The multi-violation envelope is the fixed text 'N validation errors detected: ' followed by one clause per failed constraint joined by '; ', with the @length clause BEFORE the package-group pattern clause. The length clause's fixed text is "Value '<value>' at '<member>' failed to satisfy constraint: Member must have length greater than or equal to <min>" and the pattern clause's fixed text is "Value '<value>' at '<member>' failed to satisfy constraint: Pattern must specify a package format or * to match all package formats." (note the trailing period on that clause, which AWS includes). Fixed text: everything outside the angle brackets, including the clause order and the '; ' joiner. Variable parts taken from the request and the model: <value> is the rejected packageGroup from the request, <member> is the member name 'packageGroup', <min> is 2 from the model, and N is the number of failed constraints. The clause wording 'Pattern must specify a package format or * to match all package formats.' is recorded behavior only (a CodeArtifact-specific semantic rule, not the Smithy @pattern text).

Emulator: same status 400 and the same two clause texts, but ordered pattern-clause first, length-clause second: "2 validation errors detected: Value '/' at 'packageGroup' failed to satisfy constraint: Pattern must specify a package format or * to match all package formats.; Value '/' at 'packageGroup' failed to satisfy constraint: Member must have length greater than or equal to 2" where the recording has the length clause first. ('/' is the recorded request's value filling the template, not part of the requirement.)

Why: a client that reads, logs or asserts on the first reported violation — the common pattern for surfacing a single actionable message to a user — is told the package group pattern is malformed when AWS tells it the value is too short, so remediation guidance and any first-clause assertion disagree with AWS.

Fix: the codeartifact crate's shared input-constraint validator that composes the multi-violation ValidationException message for CreatePackageGroup — the ordering in which length and package-group-pattern violations are appended to the clause list.

Related open issues do NOT cover this step: 20261218T074152Z-codeartifact-delete-operations-order-the-validationexception-length-and.md, 20261218T074152Z-codeartifact-read-operations-order-the-validationexception-length-and.md and 20261225T080551Z-codeartifact-list-and-read-operations-report-the-domain.md all own the 'domain'/'repository'/'repositoryPrefix' @length-vs-@pattern ordering on delete/read/list operations; this cause is a write operation, a different member (packageGroup) and a different second clause (the package-format rule, not a regular-expression clause), and the replay reports it as owned by no issue.

Traces: codeartifact-package-group-pattern-length-ceiling#task#5.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout.

Divergence key: service=codeartifact|CreatePackageGroup|status=400->400|keys=$.message
Status matches (expected 400, got 400); only $.message diverges, and only in clause order.

Expected (AWS recording, as a template): "2 validation errors detected: Value '<packageGroup>' at 'packageGroup' failed to satisfy constraint: Member must have length greater than or equal to 2; Value '<packageGroup>' at 'packageGroup' failed to satisfy constraint: Pattern must specify a package format or * to match all package formats."

Actual (emulator, as a template): the same two clauses with the package-format clause first and the length clause second.

Recorded instance: <packageGroup> = '/' — that value fills the template, it is not part of it.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay fixture codeartifact-package-group-pattern-length-ceiling, step task#5: POST /v1/package-group (CreatePackageGroup) with a packageGroup value shorter than 2 characters that also fails the package-group pattern rule (e.g. a single '/').
3. Read $.message of the 400 ValidationException response: the 'Pattern must specify a package format or * to match all package formats.' clause precedes the 'Member must have length greater than or equal to 2' clause.
4. AWS's recording has the length clause first and the package-format clause second.
