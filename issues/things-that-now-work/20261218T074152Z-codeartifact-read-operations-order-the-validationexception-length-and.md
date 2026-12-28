Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-associated-group-domain-length-edges
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-associated-group-domain-length-edges codeartifact-describe-domain-name-and-owner-length-ceilings codeartifact-describe-package-domain-and-owner-length-edges codeartifact-describe-package-group-domain-and-owner-length-edges codeartifact-describe-package-version-domain-and-owner-length-edges describe-package-version-version-hash-pattern-edge codeartifact-get-domain-policy-above-max codeartifact-readme-domain-length-bound describe-repository-domain-and-owner-length-edges get-repository-policy-domain-and-owner-length-edges
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|GetAssociatedPackageGroup|4xx->4xx|$.message
Issue-Key: codeartifact|DescribeDomain|4xx->4xx|$.message
Issue-Key: codeartifact|DescribePackage|4xx->4xx|$.message
Issue-Key: codeartifact|DescribePackageGroup|4xx->4xx|$.message
Issue-Key: codeartifact|DescribePackageVersion|4xx->4xx|$.message
Issue-Key: codeartifact|GetDomainPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|GetPackageVersionReadme|4xx->4xx|$.message
Issue-Key: codeartifact|DescribeRepository|4xx->4xx|$.message
Issue-Key: codeartifact|GetRepositoryPermissionsPolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 37f7a89afeadd8b2e570b01f5eba226a3fcf03d8

# codeartifact read operations order the ValidationException length and pattern clauses backwards

> _Note: this issue was identified against the code base at commit `37f7a89afeadd8b2e570b01f5eba226a3fcf03d8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAssociatedPackageGroup

## Description
On every CodeArtifact READ operation, a request member that violates BOTH its @length and its @pattern constraint is refused 400 ValidationException with the two violation clauses in the wrong order: the emulator reports the pattern clause first and the length clause second, where AWS reports the length clause first and the pattern clause second. Nine causes, one per operation/fixture below; they are the SAME defect reached through nine different operation inputs, and each has to be re-replayed for this issue to close.

Shared rule (applies to every cause): AWS: the service's validation envelope is 'N validation errors detected: ' followed by one clause per failed constraint, clauses joined by '; '. The clause text is fixed - "Value '<value>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>" and "Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" - and its variable parts are taken from the request (the rejected value, the member name) and from the model (the max length, the pattern source). The ORDER is part of the message: the length clause precedes the pattern clause. Emulator: identical status (400) and identical clause texts, but emitted pattern-first/length-second. Fix: the shared input-constraint validator in the centralized request walk (deserialize -> validate -> handle) of the codeartifact crate, which composes the multi-violation message - it must order the clauses length-before-pattern, not in the order it happens to evaluate the traits. The previously resolved issue 20261209T220620Z-codeartifact-validationexception-messages-diverge-from-aws-wording covered other wording; it is closed and does not cover this clause ordering. Open issue 20261209T220620Z-codeartifact-request-validation-is-skipped-or-mis-scoped.md owns different (validation-skipped) steps, not these.

Cause 1 of 9: GetAssociatedPackageGroup, member 'domain'.
AWS: Smithy DomainName @length(min 2, max 50) and @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$; ValidationException httpError 400. For a 51-character domain that also fails the pattern, the body is '2 validation errors detected: <length clause>; <pattern clause>'.
Emulator: '2 validation errors detected: <pattern clause>; <length clause>'.
Why: a client that surfaces, logs or asserts on the first reported violation is told the name has the wrong character set when AWS tells it the name is too long.
Fix: as the shared rule.
Traces: codeartifact-associated-group-domain-length-edges#task#3.

Cause 2 of 9: DescribeDomain, member 'domain'. AWS/Emulator/Why/Fix: as cause 1 (same shape, same clauses, reversed order). Traces: codeartifact-describe-domain-name-and-owner-length-ceilings#task#3.

Cause 3 of 9: DescribePackage, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-describe-package-domain-and-owner-length-edges#task#4.

Cause 4 of 9: DescribePackageGroup, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-describe-package-group-domain-and-owner-length-edges#task#3.

Cause 5 of 9: DescribePackageVersion, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-describe-package-version-domain-and-owner-length-edges#task#1.

Cause 6 of 9: GetDomainPermissionsPolicy, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-get-domain-policy-above-max#task#1.

Cause 7 of 9: GetPackageVersionReadme, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: codeartifact-readme-domain-length-bound#task#1.

Cause 8 of 9: DescribeRepository, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: describe-repository-domain-and-owner-length-edges#task#1.

Cause 9 of 9: GetRepositoryPermissionsPolicy, member 'domain'. AWS/Emulator/Why/Fix: as cause 1. Traces: get-repository-policy-domain-and-owner-length-edges#task#2.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout. Status matches on both sides (400); only $.message diverges, and only in clause order.

Expected (AWS recording, template): "2 validation errors detected: Value '<domain>' at 'domain' failed to satisfy constraint: Member must have length less than or equal to 50; Value '<domain>' at 'domain' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z][a-z0-9\-]{0,48}[a-z0-9]"
Actual (emulator, template): "2 validation errors detected: Value '<domain>' at 'domain' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z][a-z0-9\-]{0,48}[a-z0-9]; Value '<domain>' at 'domain' failed to satisfy constraint: Member must have length less than or equal to 50"

(<domain> is the over-length value from the request; one recorded instance used 'sim2real-probe-ca-13538ee7995ce90f9475205726b1ce75x' - that value fills the template, it is not part of it.)

Per-cause divergence keys reported by the replay:
- service=codeartifact|GetAssociatedPackageGroup|status=400->400|keys=$.message (codeartifact-associated-group-domain-length-edges#task#3, #task#4)
- service=codeartifact|DescribeDomain|status=400->400|keys=$.message (codeartifact-describe-domain-name-and-owner-length-ceilings#task#3, #task#5)
- service=codeartifact|DescribePackage|status=400->400|keys=$.message (codeartifact-describe-package-domain-and-owner-length-edges#task#4, #task#5)
- service=codeartifact|DescribePackageGroup|status=400->400|keys=$.message (codeartifact-describe-package-group-domain-and-owner-length-edges#task#3, #task#5)
- service=codeartifact|DescribePackageVersion|status=400->400|keys=$.message (codeartifact-describe-package-version-domain-and-owner-length-edges#task#1, #task#3; describe-package-version-version-hash-pattern-edge#task#5)
- service=codeartifact|GetDomainPermissionsPolicy|status=400->400|keys=$.message (codeartifact-get-domain-policy-above-max#task#1, #task#3)
- service=codeartifact|GetPackageVersionReadme|status=400->400|keys=$.message (codeartifact-readme-domain-length-bound#task#1)
- service=codeartifact|DescribeRepository|status=400->400|keys=$.message (describe-repository-domain-and-owner-length-edges#task#1, #task#2)
- service=codeartifact|GetRepositoryPermissionsPolicy|status=400->400|keys=$.message (get-repository-policy-domain-and-owner-length-edges#task#2, #task#3)

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Replay codeartifact-associated-group-domain-length-edges step task#3: call GetAssociatedPackageGroup with a 'domain' that is longer than 50 characters AND does not match ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$.
3. Read $.message of the 400 response: the pattern clause is first and the length clause second; the recorded AWS response has them the other way round.
4. Repeat for each cause's fixture/step listed above (DescribeDomain, DescribePackage, DescribePackageGroup, DescribePackageVersion, GetDomainPermissionsPolicy, GetPackageVersionReadme, DescribeRepository, GetRepositoryPermissionsPolicy).
