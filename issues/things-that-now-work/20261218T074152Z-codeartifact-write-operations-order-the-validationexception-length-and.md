Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-create-package-group-domain-and-owner-length-edge
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-create-package-group-domain-and-owner-length-edge codeartifact-package-group-pattern-length-ceiling codeartifact-package-group-tag-key-length codeartifact-create-repository-domain-and-owner-length-edge codeartifact-repository-name-length-ceiling codeartifact-put-domain-policy-above-max codeartifact-put-package-origin-configuration-domain-length-bound codeartifact-repository-policy-domain-length-edge codeartifact-update-repository-domain-and-owner-length-bounds codeartifact-version-status-update-domain-length-bound update-package-versions-status-target-enum codeartifact-dispose-versions-domain-length-edges codeartifact-dispose-versions-revision-value-length-bound
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|CreatePackageGroup|4xx->4xx|$.message
Issue-Key: codeartifact|CreateRepository|4xx->4xx|$.message
Issue-Key: codeartifact|PutDomainPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|PutPackageOriginConfiguration|4xx->4xx|$.message
Issue-Key: codeartifact|PutRepositoryPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|UpdateRepository|4xx->4xx|$.message
Issue-Key: codeartifact|UpdatePackageVersionsStatus|4xx->4xx|$.message
Issue-Key: codeartifact|DisposePackageVersions|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 37f7a89afeadd8b2e570b01f5eba226a3fcf03d8

# codeartifact write operations order the ValidationException length and pattern clauses backwards

> _Note: this issue was identified against the code base at commit `37f7a89afeadd8b2e570b01f5eba226a3fcf03d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePackageGroup

## Description
On every CodeArtifact create/put/update/dispose operation, a 'domain' that violates BOTH @length and @pattern is refused 400 ValidationException with the two violation clauses reversed: the emulator emits the pattern clause first and the length clause second, where AWS emits length first. Eight causes, one per operation/fixture below; the same defect reached through eight different operation inputs, each needing its own re-replay.

Shared rule (applies to every cause): AWS: the validation envelope is 'N validation errors detected: ' plus one clause per failed constraint joined by '; ', length clause BEFORE pattern clause. Clause text is fixed - "Value '<value>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>" and "... Member must satisfy regular expression pattern: <pattern>" - with value/member taken from the request and max/pattern from the model (DomainName @length(min 2, max 50), @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$; ValidationException httpError 400). Emulator: same 400 and same clause texts, reversed order. Fix: the shared input-constraint validator in the centralized request walk (deserialize -> validate -> handle) of the codeartifact crate that composes the multi-violation message. Resolved issue 20261209T220620Z-codeartifact-validationexception-messages-diverge-from-aws-wording is closed and does not cover clause ordering; open issue 20261209T220620Z-codeartifact-request-validation-is-skipped-or-mis-scoped.md owns different steps.

Cause 1 of 8: CreatePackageGroup, member 'domain'.
AWS: as the shared rule - '2 validation errors detected: <length clause>; <pattern clause>'.
Emulator: '<pattern clause>; <length clause>'.
Why: a client that reads or asserts on the first reported violation is told the domain has the wrong character set when AWS tells it the domain is too long.
Fix: as the shared rule.
Traces: codeartifact-create-package-group-domain-and-owner-length-edge#task#2.

Cause 2 of 8: CreateRepository, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-create-repository-domain-and-owner-length-edge#task#3.

Cause 3 of 8: PutDomainPermissionsPolicy, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-put-domain-policy-above-max#task#3.

Cause 4 of 8: PutPackageOriginConfiguration, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-put-package-origin-configuration-domain-length-bound#task#1.

Cause 5 of 8: PutRepositoryPermissionsPolicy, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-repository-policy-domain-length-edge#task#3.

Cause 6 of 8: UpdateRepository, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-update-repository-domain-and-owner-length-bounds#task#4.

Cause 7 of 8: UpdatePackageVersionsStatus, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-version-status-update-domain-length-bound#task#1.

Cause 8 of 8: DisposePackageVersions, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-dispose-versions-domain-length-edges#task#4.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Status matches (400); only $.message diverges, and only in clause order.

Expected (AWS recording, template): "2 validation errors detected: Value '<domain>' at 'domain' failed to satisfy constraint: Member must have length less than or equal to 50; Value '<domain>' at 'domain' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z][a-z0-9\-]{0,48}[a-z0-9]"
Actual (emulator, template): the same two clauses with the pattern clause first and the length clause second.

(<domain> is the over-length value from the request; recorded instances include 'sim2real-probe-ca-f4e66528f704b5a408354c88fd772ea7x' and 'sim2real-probe-ca-011804794240985ca024f1d91793b5283' - those values fill the template, they are not part of it.)

Per-cause divergence keys reported by the replay:
- service=codeartifact|CreatePackageGroup|status=400->400|keys=$.message (codeartifact-create-package-group-domain-and-owner-length-edge#task#2, #task#3; codeartifact-package-group-pattern-length-ceiling#task#4, #task#5; codeartifact-package-group-tag-key-length#task#5)
- service=codeartifact|CreateRepository|status=400->400|keys=$.message (codeartifact-create-repository-domain-and-owner-length-edge#task#3, #task#4; codeartifact-repository-name-length-ceiling#task#4, #task#5)
- service=codeartifact|PutDomainPermissionsPolicy|status=400->400|keys=$.message (codeartifact-put-domain-policy-above-max#task#3, #task#4)
- service=codeartifact|PutPackageOriginConfiguration|status=400->400|keys=$.message (codeartifact-put-package-origin-configuration-domain-length-bound#task#1)
- service=codeartifact|PutRepositoryPermissionsPolicy|status=400->400|keys=$.message (codeartifact-repository-policy-domain-length-edge#task#3)
- service=codeartifact|UpdateRepository|status=400->400|keys=$.message (codeartifact-update-repository-domain-and-owner-length-bounds#task#4, #task#5)
- service=codeartifact|UpdatePackageVersionsStatus|status=400->400|keys=$.message (codeartifact-version-status-update-domain-length-bound#task#1; update-package-versions-status-target-enum#task#4, #task#5)
- service=codeartifact|DisposePackageVersions|status=400->400|keys=$.message (codeartifact-dispose-versions-domain-length-edges#task#4, #task#5; codeartifact-dispose-versions-revision-value-length-bound#task#4, #task#5)

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay codeartifact-create-package-group-domain-and-owner-length-edge step task#2: call CreatePackageGroup with a 'domain' longer than 50 characters that also fails the domain pattern.
3. Read $.message of the 400 response: the pattern clause precedes the length clause; the recording has the length clause first.
4. Repeat for each cause's fixture/step above (CreateRepository, PutDomainPermissionsPolicy, PutPackageOriginConfiguration, PutRepositoryPermissionsPolicy, UpdateRepository, UpdatePackageVersionsStatus, DisposePackageVersions).
