Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-copy-package-versions-domain-length-bound
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-copy-package-versions-domain-length-bound codeartifact-copy-version-entry-pattern copy-package-versions-revision-length-bound codeartifact-list-package-version-assets-domain-length-edge codeartifact-list-package-version-dependencies-domain-length-edge codeartifact-sub-package-groups-domain-length-edge
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|CopyPackageVersions|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackageVersionAssets|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackageVersionDependencies|4xx->4xx|$.message
Issue-Key: codeartifact|ListSubPackageGroups|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: ae1018a785e73946426f2b5e67cf1054379ab0a8

# codeartifact CopyPackageVersions and three package-version list reads reverse the ValidationException length and pattern clauses

> _Note: this issue was identified against the code base at commit `ae1018a785e73946426f2b5e67cf1054379ab0a8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CopyPackageVersions

## Description
On four more CodeArtifact operations, a request member that violates BOTH its @length and its @pattern constraint is refused 400 ValidationException with the two violation clauses emitted in the wrong order: the pattern clause first and the length clause second, where AWS emits the length clause first. Four causes, one per operation/fixture below; the same defect reached through four different operation inputs, each needing its own re-replay.

Shared rule (applies to every cause): AWS composes the validation envelope as the fixed text 'N validation errors detected: ' followed by one clause per failed constraint joined by '; ', with the LENGTH clause BEFORE the PATTERN clause. Each clause is fixed text with variable parts filled from the request and the model: "Value '<value>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>" and "Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" - '<value>' and '<member>' come from the request, '<max>' and '<pattern>' from the member's modeled constraints. Fix: the shared input-constraint validator in the codeartifact crate's centralized request walk (deserialize -> validate -> handle) that composes the multi-violation message; it must order the clauses length-then-pattern.

These four operations are NOT covered by any open issue. The open issues 20261218T074152Z-codeartifact-list-operations-order-the-validationexception-length-and.md, 20261218T074152Z-codeartifact-write-operations-order-the-validationexception-length-and.md, 20261218T074152Z-codeartifact-read-operations-order-the-validationexception-length-and.md and 20261218T074152Z-codeartifact-delete-operations-order-the-validationexception-length-and.md each enumerate a disjoint set of operations (ListAllowedRepositoriesForGroup, ListAssociatedPackages, ListPackageGroups, ListPackageVersions, ListPackages, ListRepositoriesInDomain, ListRepositories, CreatePackageGroup, CreateRepository, DisposePackageVersions, the Describe* reads and the Delete* writes) and carry no replay key for the four steps below; open issue 20261218T074152Z-codeartifact-constraint-clauses-render-the-model-s-pattern.md is about the pattern clause's TEXT, not clause ORDER. Same root cause, different unexercised steps - the shared fix is likely one edit, but these steps must be re-replayed to close them.

Cause 1 of 4: CopyPackageVersions, member 'domain'.
AWS: Smithy CopyPackageVersions input member 'domain' -> DomainName, @required, @length(min 2, max 50), @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$; modeled error ValidationException, httpError 400. A value that is both over 50 characters and off-pattern yields two clauses with the length clause first: "2 validation errors detected: Value '<v>' at 'domain' failed to satisfy constraint: Member must have length less than or equal to 50; Value '<v>' at 'domain' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z][a-z0-9\-]{0,48}[a-z0-9]".
Emulator: identical 400 status, identical error type and identical clause texts, but the pattern clause is emitted first and the length clause second.
Why: a client that reads, logs or asserts on the FIRST reported violation - the normal way an SDK surfaces a multi-violation ValidationException - is told the domain has the wrong character set when AWS tells it the domain is too long, so remediation targets the wrong field property.
Fix: as the shared rule - the multi-violation message composer in the shared input-constraint validator.
Traces: codeartifact-copy-package-versions-domain-length-bound#task#1 (cluster also covers codeartifact-copy-version-entry-pattern#task#5, #task#6, #task#7 and copy-package-versions-revision-length-bound#task#6).

Cause 2 of 4: ListPackageVersionAssets, member 'domain'.
AWS: Smithy ListPackageVersionAssets input member 'domain' -> DomainName, @required, @length(min 2, max 50), @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$; ValidationException httpError 400; length clause before pattern clause, exactly as in cause 1.
Emulator: same 400 and same clause texts, clauses reversed.
Why/Fix: as cause 1.
Traces: codeartifact-list-package-version-assets-domain-length-edge#task#1.

Cause 3 of 4: ListPackageVersionDependencies, member 'domain'.
AWS: Smithy ListPackageVersionDependencies input member 'domain' -> DomainName, @required, @length(min 2, max 50), @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$; ValidationException httpError 400; length clause before pattern clause.
Emulator: same 400 and same clause texts, clauses reversed.
Why/Fix: as cause 1.
Traces: codeartifact-list-package-version-dependencies-domain-length-edge#task#1.

Cause 4 of 4: ListSubPackageGroups, member 'domain'.
AWS: Smithy ListSubPackageGroups input member 'domain' -> DomainName, @required, @length(min 2, max 50), @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$; ValidationException httpError 400; length clause before pattern clause.
Emulator: same 400 and same clause texts, clauses reversed.
Why/Fix: as cause 1.
Traces: codeartifact-sub-package-groups-domain-length-edge#task#3.

## Evidence
Replay of the simparity-wire-aws-v1 wire corpus against the emulator built from this checkout. In all four clusters the HTTP status matches (400 expected, 400 actual) and the only diverging key is $.message - and it diverges only in the ORDER of the two constraint clauses.

Expected (AWS recording; template, all four causes share it):
  "2 validation errors detected: Value '<domain>' at 'domain' failed to satisfy constraint: Member must have length less than or equal to 50; Value '<domain>' at 'domain' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z][a-z0-9\\-]{0,48}[a-z0-9]"

Actual (emulator): the same two clauses with the pattern clause first and the length clause second.

Fixed text of the message: "2 validation errors detected: ", "Value '", "' at '", "' failed to satisfy constraint: Member must have length less than or equal to ", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ", and the "; " clause separator. Variable parts: the offending value (from the request), the member name 'domain' (from the request binding), the max 50 and the pattern [a-z][a-z0-9\\-]{0,48}[a-z0-9] (from the model). The over-length domain strings that appear in the recordings (e.g. 'sim2real-probe-ca-e487ef0499b3aa3b0acec8b94d65d62d5', 'sim2real-probe-78a50519fb753aae6d28d8368721645688f9', 'sim2real-probe-52045e384fc633651c77041386a1a646b550', 'sim2real-probe-codeartifact-36ce3e7cbc4410bdc20160z') merely fill the template and are not part of the requirement.

Per-cause divergence keys reported by the replay:
- service=codeartifact|CopyPackageVersions|status=400->400|keys=$.message (codeartifact-copy-package-versions-domain-length-bound#task#1; codeartifact-copy-version-entry-pattern#task#5, #task#6, #task#7; copy-package-versions-revision-length-bound#task#6)
- service=codeartifact|ListPackageVersionAssets|status=400->400|keys=$.message (codeartifact-list-package-version-assets-domain-length-edge#task#1)
- service=codeartifact|ListPackageVersionDependencies|status=400->400|keys=$.message (codeartifact-list-package-version-dependencies-domain-length-edge#task#1)
- service=codeartifact|ListSubPackageGroups|status=400->400|keys=$.message (codeartifact-sub-package-groups-domain-length-edge#task#3)

None of these four clusters was reported as owned by an open issue or blocked by an unimplemented operation (owned_by: [], stub_path: "").

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 wire corpus.
2. Replay fixture codeartifact-copy-package-versions-domain-length-bound step task#1: POST /v1/package/versions/copy (CopyPackageVersions) with a 'domain' query value longer than 50 characters that ALSO fails the DomainName pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$.
3. Read $.message of the 400 ValidationException response: the emulator emits the 'Member must satisfy regular expression pattern: ...' clause first and the 'Member must have length less than or equal to 50' clause second. AWS emits the length clause first.
4. Repeat for cause 2: fixture codeartifact-list-package-version-assets-domain-length-edge step task#1 (ListPackageVersionAssets, member 'domain').
5. Repeat for cause 3: fixture codeartifact-list-package-version-dependencies-domain-length-edge step task#1 (ListPackageVersionDependencies, member 'domain').
6. Repeat for cause 4: fixture codeartifact-sub-package-groups-domain-length-edge step task#3 (ListSubPackageGroups, member 'domain').
7. All four must emit the length clause before the pattern clause before this issue is closed.
