Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-delete-domain-name-and-owner-length-ceilings
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-delete-domain-name-and-owner-length-ceilings codeartifact-delete-domain-policy-owner-and-name-length-edges codeartifact-delete-package-domain-and-owner-length-edges codeartifact-delete-package-group-domain-and-owner-length-edges codeartifact-delete-package-versions-domain-and-owner-length-edges codeartifact-delete-package-versions-expected-status-enum delete-repository-domain-and-owner-length-edges delete-repository-policy-domain-and-owner-length-edges
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|DeleteDomain|4xx->4xx|$.message
Issue-Key: codeartifact|DeleteDomainPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|DeletePackage|4xx->4xx|$.message
Issue-Key: codeartifact|DeletePackageGroup|4xx->4xx|$.message
Issue-Key: codeartifact|DeletePackageVersions|4xx->4xx|$.message
Issue-Key: codeartifact|DeleteRepository|4xx->4xx|$.message
Issue-Key: codeartifact|DeleteRepositoryPermissionsPolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 37f7a89afeadd8b2e570b01f5eba226a3fcf03d8

# codeartifact delete operations order the ValidationException length and pattern clauses backwards

> _Note: this issue was identified against the code base at commit `37f7a89afeadd8b2e570b01f5eba226a3fcf03d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDomain

## Description
On every CodeArtifact delete operation, a 'domain' that violates BOTH @length and @pattern is refused 400 ValidationException with the two violation clauses reversed: pattern clause first, length clause second, where AWS emits length first. Seven causes, one per operation/fixture below; the same defect reached through seven different operation inputs, each needing its own re-replay.

Shared rule (applies to every cause): AWS: the validation envelope is 'N validation errors detected: ' plus one clause per failed constraint joined by '; ', length clause BEFORE pattern clause. Clause text is fixed - "Value '<value>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>" and "... Member must satisfy regular expression pattern: <pattern>" - with value/member taken from the request and max/pattern from the model (DomainName @length(min 2, max 50), @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$; ValidationException httpError 400). Emulator: same 400 and clause texts, reversed order. Fix: the shared input-constraint validator in the centralized request walk (deserialize -> validate -> handle) of the codeartifact crate that composes the multi-violation message. Resolved issue 20261209T220620Z-codeartifact-validationexception-messages-diverge-from-aws-wording is closed and does not cover clause ordering; open issue 20261209T220620Z-codeartifact-request-validation-is-skipped-or-mis-scoped.md owns different steps.

Cause 1 of 7: DeleteDomain, member 'domain'.
AWS: as the shared rule - '2 validation errors detected: <length clause>; <pattern clause>'.
Emulator: '<pattern clause>; <length clause>'.
Why: a client that reads or asserts on the first reported violation is told the domain has the wrong character set when AWS tells it the domain is too long.
Fix: as the shared rule.
Traces: codeartifact-delete-domain-name-and-owner-length-ceilings#task#2.

Cause 2 of 7: DeleteDomainPermissionsPolicy, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-delete-domain-policy-owner-and-name-length-edges#task#2.

Cause 3 of 7: DeletePackage, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-delete-package-domain-and-owner-length-edges#task#4.

Cause 4 of 7: DeletePackageGroup, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-delete-package-group-domain-and-owner-length-edges#task#3.

Cause 5 of 7: DeletePackageVersions, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-delete-package-versions-domain-and-owner-length-edges#task#1.

Cause 6 of 7: DeleteRepository, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: delete-repository-domain-and-owner-length-edges#task#1.

Cause 7 of 7: DeleteRepositoryPermissionsPolicy, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: delete-repository-policy-domain-and-owner-length-edges#task#2.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Status matches (400); only $.message diverges, and only in clause order.

Expected (AWS recording, template): "2 validation errors detected: Value '<domain>' at 'domain' failed to satisfy constraint: Member must have length less than or equal to 50; Value '<domain>' at 'domain' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z][a-z0-9\-]{0,48}[a-z0-9]"
Actual (emulator, template): the same two clauses with the pattern clause first.

(<domain> is the over-length value from the request; recorded instances include 'sim2real-probe-ca-3bf34fcf44fb66241c7ab05cf839c87dx' and 'unclaimed-domain-name-sized-exactly-at-its-maximumx' - those values fill the template, they are not part of it.)

Per-cause divergence keys reported by the replay:
- service=codeartifact|DeleteDomain|status=400->400|keys=$.message (codeartifact-delete-domain-name-and-owner-length-ceilings#task#2, #task#3)
- service=codeartifact|DeleteDomainPermissionsPolicy|status=400->400|keys=$.message (codeartifact-delete-domain-policy-owner-and-name-length-edges#task#2, #task#4)
- service=codeartifact|DeletePackage|status=400->400|keys=$.message (codeartifact-delete-package-domain-and-owner-length-edges#task#4, #task#5)
- service=codeartifact|DeletePackageGroup|status=400->400|keys=$.message (codeartifact-delete-package-group-domain-and-owner-length-edges#task#3, #task#4)
- service=codeartifact|DeletePackageVersions|status=400->400|keys=$.message (codeartifact-delete-package-versions-domain-and-owner-length-edges#task#1, #task#3; codeartifact-delete-package-versions-expected-status-enum#task#4)
- service=codeartifact|DeleteRepository|status=400->400|keys=$.message (delete-repository-domain-and-owner-length-edges#task#1, #task#2)
- service=codeartifact|DeleteRepositoryPermissionsPolicy|status=400->400|keys=$.message (delete-repository-policy-domain-and-owner-length-edges#task#2, #task#3)

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay codeartifact-delete-domain-name-and-owner-length-ceilings step task#2: call DeleteDomain with a 'domain' longer than 50 characters that also fails the domain pattern.
3. Read $.message of the 400 response: the pattern clause precedes the length clause; the recording has the length clause first.
4. Repeat for each cause's fixture/step above (DeleteDomainPermissionsPolicy, DeletePackage, DeletePackageGroup, DeletePackageVersions, DeleteRepository, DeleteRepositoryPermissionsPolicy).
