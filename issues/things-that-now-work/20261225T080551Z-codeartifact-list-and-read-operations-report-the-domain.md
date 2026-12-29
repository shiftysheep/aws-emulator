Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-allowed-repositories-domain-and-owner-length-edges
Issue-Step: task#4
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-allowed-repositories-domain-and-owner-length-edges codeartifact-associated-packages-domain-and-owner-length-edges codeartifact-list-package-groups-domain-and-owner-length-edges codeartifact-list-package-version-assets-domain-length-edge codeartifact-list-package-version-dependencies-domain-length-edge codeartifact-list-package-versions-domain-and-owner-length-bounds codeartifact-list-packages-domain-and-owner-length-edge codeartifact-list-repositories-prefix-length-bound codeartifact-sub-package-groups-domain-length-edge
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|ListAllowedRepositoriesForGroup|4xx->4xx|$.message
Issue-Key: codeartifact|ListAssociatedPackages|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackageGroups|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackageVersionAssets|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackageVersionDependencies|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackageVersions|4xx->4xx|$.message
Issue-Key: codeartifact|ListPackages|4xx->4xx|$.message
Issue-Key: codeartifact|ListRepositories|4xx->4xx|$.message
Issue-Key: codeartifact|ListSubPackageGroups|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 7b231beae2b2e9c98f493f19d8a4a070e475f6c2

# codeartifact list and read operations report the domain max-length ValidationException clause after the pattern clause

> _Note: this issue was identified against the code base at commit `7b231beae2b2e9c98f493f19d8a4a070e475f6c2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAllowedRepositoriesForGroup

## Description
When ONE request member violates BOTH its @length(max) bound and its @pattern constraint, CodeArtifact answers 400 ValidationException with a two-clause message in which the LENGTH clause comes first and the PATTERN clause second. The emulator emits exactly the same status (400), the same error type (ValidationException) and the same two clause texts, but in the REVERSE order: pattern clause first, length clause second. This bundle carries NINE net-new causes, one per operation/fixture below. They are the same defect reached through nine different read/list operations, and EACH one has to be re-replayed before this issue can close.

Shared rule (applies to every cause):
AWS: the message envelope is 'N validation errors detected: ' followed by one clause per failed constraint, clauses joined by '; '. Each clause's FIXED text is "Value '<value>' at '<member>' failed to satisfy constraint: " plus the constraint phrase - "Member must have length less than or equal to <max>" or "Member must satisfy regular expression pattern: <pattern>". Its VARIABLE parts come from the request (the rejected value, the member path, e.g. 'domain' or 'repositoryPrefix') and from the model (the bound <max>, and the pattern source rendered WITHOUT the ^...$ anchors the Smithy trait carries). For an over-long 'domain' both constraints fail, and the recordings in this corpus put the length clause FIRST for every one of the nine steps below. Smithy: com.amazonaws.codeartifact#DomainName @length(min 2, max 50) @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$; com.amazonaws.codeartifact#RepositoryName @length(min 2, max 100) @pattern ^[A-Za-z0-9][A-Za-z0-9._\-]{1,99}$; ValidationException errorKind=client, httpError 400, required member message. The clause ORDER is part of that required message.
Emulator: identical status, identical error type, identical clause texts, clauses emitted in the opposite order in all nine causes.
Why: a client that surfaces, logs or asserts on the FIRST reported violation (the usual SDK/CLI presentation and the usual test assertion) is told the domain name uses illegal characters when AWS tells it the name is too long. Any consumer that diffs or snapshots the message body differs from AWS on every over-long domain.
Fix: the codeartifact crate's shared input-constraint validator - the centralized request walk (deserialize -> validate -> handle) where a multi-violation message is composed. It must order the clauses the way the service reports them per constraint kind, rather than in the order the traits happen to be evaluated.
Hypothesis: the validator accumulates violations in trait-evaluation order (or renders its accumulator in reverse) and never reorders to the service's reporting order.
Related open issues that do NOT cover these steps: 20261218T074152Z-codeartifact-read-operations-order-the-validationexception-length-and.md, 20261218T074152Z-codeartifact-delete-operations-order-the-validationexception-length-and.md and 20261225T000309Z-codeartifact-validationexception-clause-order-is-inverted-on-create.md carry only their own replay keys; none of the nine steps below is among them, and the replay reports every one of them as unowned. Note for the fixer: the 20261225 issue records that the corpus once expected PATTERN-first for max-length 'domain'; the recordings replayed here expect LENGTH-first for max-length 'domain' and 'repositoryPrefix', so reproduce the per-constraint reporting order the recordings show rather than assuming either blanket rule.

Cause 1 of 9: ListAllowedRepositoriesForGroup, member 'domain', value one character over the 50-char max and therefore also pattern-invalid. AWS: '2 validation errors detected: <length-max 50 clause>; <pattern [a-z][a-z0-9\-]{0,48}[a-z0-9] clause>'. Emulator: the same two clauses, pattern first. Fix: as the shared rule. Traces: codeartifact-allowed-repositories-domain-and-owner-length-edges#task#4 (cluster also covers task#5).

Cause 2 of 9: ListAssociatedPackages, member 'domain', over the 50-char max. AWS: length clause first, pattern clause second. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-associated-packages-domain-and-owner-length-edges#task#3 (cluster also covers task#4).

Cause 3 of 9: ListPackageGroups, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-list-package-groups-domain-and-owner-length-edges#task#3 (cluster also covers task#4).

Cause 4 of 9: ListPackageVersionAssets, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-list-package-version-assets-domain-length-edge#task#1.

Cause 5 of 9: ListPackageVersionDependencies, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-list-package-version-dependencies-domain-length-edge#task#1.

Cause 6 of 9: ListPackageVersions, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-list-package-versions-domain-and-owner-length-bounds#task#5 (cluster also covers task#7).

Cause 7 of 9: ListPackages, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-list-packages-domain-and-owner-length-edge#task#3 (cluster also covers task#4).

Cause 8 of 9: ListRepositories, member 'repositoryPrefix' - the SAME fault on a different member and a different bound, so the fix cannot be special-cased to 'domain'. AWS: '2 validation errors detected: Value '<value>' at 'repositoryPrefix' failed to satisfy constraint: Member must have length less than or equal to 100; Value '<value>' at 'repositoryPrefix' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9][A-Za-z0-9._\-]{1,99}' - length clause FIRST. Emulator: pattern clause first. Fix: as the shared rule. Traces: codeartifact-list-repositories-prefix-length-bound#task#4.

Cause 9 of 9: ListSubPackageGroups, member 'domain', over the 50-char max. AWS: length clause first. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-sub-package-groups-domain-length-edge#task#3.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 1211/1290 steps passed, 44 divergence clusters). For all nine causes the HTTP status matches on both sides (400) and the error type matches (ValidationException); only $.message diverges, and only in the order of its two clauses.

Template form (all nine causes):
  Expected (AWS recording): "2 validation errors detected: Value '<value>' at '<member>' failed to satisfy constraint: Member must have length less than or equal to <max>; Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>"
  Actual (emulator):        the same two clauses with the pattern clause first and the length clause second.
  FIXED text: the envelope '2 validation errors detected: ', the join '; ', "Value '", "' at '", "' failed to satisfy constraint: ", "Member must have length less than or equal to ", "Member must satisfy regular expression pattern: ".
  VARIABLE: <value> and <member> from the request; <max> and <pattern> (unanchored) from the model - 50 and [a-z][a-z0-9\-]{0,48}[a-z0-9] for 'domain', 100 and [A-Za-z0-9][A-Za-z0-9._\-]{1,99} for 'repositoryPrefix'.

Per-cause divergence keys reported by the replay (the quoted probe values are what one recorded run happened to send; they fill the template and are not part of it):
- service=codeartifact|ListAllowedRepositoriesForGroup|status=400->400|keys=$.message (codeartifact-allowed-repositories-domain-and-owner-length-edges#task#4, affected_count 2)
- service=codeartifact|ListAssociatedPackages|status=400->400|keys=$.message (codeartifact-associated-packages-domain-and-owner-length-edges#task#3, affected_count 2)
- service=codeartifact|ListPackageGroups|status=400->400|keys=$.message (codeartifact-list-package-groups-domain-and-owner-length-edges#task#3, affected_count 2)
- service=codeartifact|ListPackageVersionAssets|status=400->400|keys=$.message (codeartifact-list-package-version-assets-domain-length-edge#task#1)
- service=codeartifact|ListPackageVersionDependencies|status=400->400|keys=$.message (codeartifact-list-package-version-dependencies-domain-length-edge#task#1)
- service=codeartifact|ListPackageVersions|status=400->400|keys=$.message (codeartifact-list-package-versions-domain-and-owner-length-bounds#task#5, affected_count 2)
- service=codeartifact|ListPackages|status=400->400|keys=$.message (codeartifact-list-packages-domain-and-owner-length-edge#task#3, affected_count 2)
- service=codeartifact|ListRepositories|status=400->400|keys=$.message (codeartifact-list-repositories-prefix-length-bound#task#4)
- service=codeartifact|ListSubPackageGroups|status=400->400|keys=$.message (codeartifact-sub-package-groups-domain-length-edge#task#3)

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay codeartifact-allowed-repositories-domain-and-owner-length-edges step task#4 - call ListAllowedRepositoriesForGroup with a 'domain' one character longer than the 50-char maximum (so both the length bound and the DomainName pattern fail). Read $.message of the 400: the pattern clause precedes the length clause; the recording has the length clause first.
3. Cause 2: replay codeartifact-associated-packages-domain-and-owner-length-edges step task#3 (ListAssociatedPackages, over-long 'domain'). Same inversion.
4. Cause 3: replay codeartifact-list-package-groups-domain-and-owner-length-edges step task#3 (ListPackageGroups). Same inversion.
5. Cause 4: replay codeartifact-list-package-version-assets-domain-length-edge step task#1 (ListPackageVersionAssets). Same inversion.
6. Cause 5: replay codeartifact-list-package-version-dependencies-domain-length-edge step task#1 (ListPackageVersionDependencies). Same inversion.
7. Cause 6: replay codeartifact-list-package-versions-domain-and-owner-length-bounds step task#5 (ListPackageVersions). Same inversion.
8. Cause 7: replay codeartifact-list-packages-domain-and-owner-length-edge step task#3 (ListPackages). Same inversion.
9. Cause 8: replay codeartifact-list-repositories-prefix-length-bound step task#4 - ListRepositories with a 'repositoryPrefix' longer than 100 characters. Same inversion, on a different member and bound.
10. Cause 9: replay codeartifact-sub-package-groups-domain-length-edge step task#3 (ListSubPackageGroups). Same inversion.
11. All nine steps (and the other members of their clusters) must pass before this issue is closed.
