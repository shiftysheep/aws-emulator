Issue-Source: trace-sweep-divergence
Issue-Trace: codeartifact-delete-domain-policy-parameter-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: codeartifact-delete-domain-policy-parameter-bounds codeartifact-get-package-version-asset-name-length-bounds codeartifact-get-repository-permissions-policy-name-bounds codeartifact-list-repositories-in-domain-administrator-account-length-bound codeartifact-package-group-tag-key-length codeartifact-repository-name-length-ceiling
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|DeleteDomainPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|GetPackageVersionAsset|4xx->4xx|$.message
Issue-Key: codeartifact|GetRepositoryPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|ListRepositoriesInDomain|4xx->4xx|$.message
Issue-Key: codeartifact|CreatePackageGroup|4xx->4xx|$.message
Issue-Key: codeartifact|CreateRepository|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: c643c5adcb2e184c91a0fac42358e5dc06fb7e8f

# codeartifact reverses the two ValidationException clauses on six create, delete and read operations

> _Note: this issue was identified against the code base at commit `c643c5adcb2e184c91a0fac42358e5dc06fb7e8f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteDomainPermissionsPolicy

## Description
When ONE request member violates BOTH its @length bound and its @pattern constraint, CodeArtifact answers 400 ValidationException whose required `message` carries one clause per failed constraint. The emulator returns the same status (400), the same error type (ValidationException) and the same two clause texts, but emits the two clauses in the OPPOSITE order from the service on six different operations. This bundle carries SIX net-new causes; they are the same defect reached through six different operations, and EACH of the six steps below must be re-replayed before this issue can close.

Shared rule (applies to every cause):
AWS: the message envelope is '2 validation errors detected: ' followed by the two clauses joined by '; '. Each clause's FIXED text is "Value '<value>' at '<member>' failed to satisfy constraint: " plus the constraint phrase - "Member must have length greater than or equal to <min>", "Member must have length less than or equal to <max>", or "Member must satisfy regular expression pattern: <pattern>". Its VARIABLE parts come from the request (the rejected value, the member path such as 'domain', 'asset', 'repository', 'administratorAccount' or 'tags.1.member.key') and from the model (the bound, and the pattern source rendered WITHOUT the ^...$ anchors the Smithy trait carries). The CLAUSE ORDER is part of that required message, and in these recordings it depends on which bound failed: when the violated length bound is the MINIMUM (value too short/empty) the LENGTH clause comes first and the pattern clause second (causes 2, 4, 5, 6); when the violated bound is the MAXIMUM (value too long) the PATTERN clause comes first and the length clause second (causes 1, 3). The emulator does exactly the reverse in all six. Smithy (services/service-com-amazonaws-codeartifact-codeartifactcontrolplaneservice/smithy-model): DomainName @length(min 2, max 50) @pattern ^[a-z][a-z0-9\-]{0,48}[a-z0-9]$; RepositoryName @length(min 2, max 100) @pattern ^[A-Za-z0-9][A-Za-z0-9._\-]{1,99}$; AssetName @length(min 1, max 255) @pattern ^\P{C}+$; AccountId @length(min 12, max 12) @pattern ^[0-9]{12}$; TagKey @length(min 1, max 128) @pattern ^\P{C}+$; ValidationException errorKind=client, httpError 400, required member message.
Emulator: identical status, identical error type, identical clause texts, clauses emitted in the opposite order in all six causes.
Why: a client that surfaces, logs or asserts on the FIRST reported violation (the usual SDK/CLI presentation and the usual test assertion) is told a name uses illegal characters when AWS tells it the name is too long, or the other way round. Any consumer that diffs or snapshots the error body differs from AWS on every request that trips both constraints.
Fix: the codeartifact crate's shared input-constraint validator - the centralized request walk (deserialize -> validate -> handle) where a multi-violation message is composed. It must emit the clauses in the order the service reports them for the constraint kind that failed, rather than in trait-evaluation order; the ordering cannot be a single blanket rule, because min-bound and max-bound violations are reported in opposite orders.
Hypothesis: the validator appends violations in a fixed trait order (pattern before length, or length before pattern depending on which length edge it hit first) and never reorders to the service's reporting order.
Related open issues that do NOT cover these steps: 20261225T080551Z-codeartifact-list-and-read-operations-report-the-domain.md covers only nine list/read fixtures and carries only their replay keys; the replay reports every one of the six steps below as unowned, so none of them is covered by it or by any other open issue.

Cause 1 of 6: DeleteDomainPermissionsPolicy, member 'domain', a value one character over the 50-char max and therefore also pattern-invalid. AWS: '2 validation errors detected: <pattern [a-z][a-z0-9\-]{0,48}[a-z0-9] clause>; <length-max 50 clause>' - PATTERN clause first. Emulator: the same two clauses with the length clause first. Fix: as the shared rule. Traces: codeartifact-delete-domain-policy-parameter-bounds#task#1.

Cause 2 of 6: GetPackageVersionAsset, member 'asset', an empty value that fails both @length(min 1) and ^\P{C}+$. AWS: LENGTH clause ('Member must have length greater than or equal to 1') first, pattern clause ('Member must satisfy regular expression pattern: \P{C}+') second. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-get-package-version-asset-name-length-bounds#task#6.

Cause 3 of 6: GetRepositoryPermissionsPolicy, member 'repository', a 101-character value over the 100-char max and therefore also pattern-invalid - the same fault as cause 1 on a different member and bound, so the fix cannot be special-cased to 'domain'. AWS: PATTERN clause ('Member must satisfy regular expression pattern: [A-Za-z0-9][A-Za-z0-9._\-]{1,99}') first, length clause ('Member must have length less than or equal to 100') second. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-get-repository-permissions-policy-name-bounds#task#4 (cluster also covers task#5).

Cause 4 of 6: ListRepositoriesInDomain, member 'administratorAccount', an 11-digit value that fails both @length(min 12) and ^[0-9]{12}$. AWS: LENGTH clause ('Member must have length greater than or equal to 12') first, pattern clause ('Member must satisfy regular expression pattern: [0-9]{12}') second. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-list-repositories-in-domain-administrator-account-length-bound#task#5.

Cause 5 of 6: CreatePackageGroup, member path 'tags.1.member.key' - a MAP/LIST member path rather than a top-level member, so the fix must apply to nested paths too. Empty tag key fails both @length(min 1) and ^\P{C}+$. AWS: LENGTH clause first, pattern clause second. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-package-group-tag-key-length#task#5.

Cause 6 of 6: CreateRepository, member 'repository', a single-character value under the 2-char minimum that also fails the RepositoryName pattern. AWS: LENGTH clause ('Member must have length greater than or equal to 2') first, pattern clause second. Emulator: inverted. Fix: as the shared rule. Traces: codeartifact-repository-name-length-ceiling#task#5.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up=true, 1277/1290 steps passed, 11 divergence clusters). For all six causes the HTTP status matches on both sides (400) and the error type matches (ValidationException: x-amzn-errortype); only $.message diverges, and only in the order of its two clauses.

Template form (all six causes):
  Expected (AWS recording): "2 validation errors detected: <clause A>; <clause B>"
  Actual (emulator):        "2 validation errors detected: <clause B>; <clause A>"
  FIXED text: the envelope '2 validation errors detected: ', the join '; ', "Value '", "' at '", "' failed to satisfy constraint: ", "Member must have length greater than or equal to ", "Member must have length less than or equal to ", "Member must satisfy regular expression pattern: ".
  VARIABLE: the rejected value and the member path from the request; the bound and the unanchored pattern from the model (domain: 2/50 and [a-z][a-z0-9\-]{0,48}[a-z0-9]; repository: 2/100 and [A-Za-z0-9][A-Za-z0-9._\-]{1,99}; asset and tag key: 1/255 resp. 1/128 and \P{C}+; administratorAccount: 12/12 and [0-9]{12}).
  Ordering requirement from the recordings: min-bound violation -> length clause first; max-bound violation -> pattern clause first.

Per-cause divergence keys reported by the replay (the probe values quoted below are what one recorded run happened to send; they fill the template and are not part of it):
- service=codeartifact|DeleteDomainPermissionsPolicy|status=400->400|keys=$.message (codeartifact-delete-domain-policy-parameter-bounds#task#1): expected pattern clause then "Member must have length less than or equal to 50"; got the length clause first.
- service=codeartifact|GetPackageVersionAsset|status=400->400|keys=$.message (codeartifact-get-package-version-asset-name-length-bounds#task#6): expected "Member must have length greater than or equal to 1" then the \P{C}+ clause; got the pattern clause first.
- service=codeartifact|GetRepositoryPermissionsPolicy|status=400->400|keys=$.message (codeartifact-get-repository-permissions-policy-name-bounds#task#4, affected_count 2): expected the [A-Za-z0-9][A-Za-z0-9._\-]{1,99} clause then "Member must have length less than or equal to 100"; got the length clause first.
- service=codeartifact|ListRepositoriesInDomain|status=400->400|keys=$.message (codeartifact-list-repositories-in-domain-administrator-account-length-bound#task#5): expected "Member must have length greater than or equal to 12" then the [0-9]{12} clause; got the pattern clause first.
- service=codeartifact|CreatePackageGroup|status=400->400|keys=$.message (codeartifact-package-group-tag-key-length#task#5): expected "Member must have length greater than or equal to 1" at 'tags.1.member.key' then the \P{C}+ clause; got the pattern clause first.
- service=codeartifact|CreateRepository|status=400->400|keys=$.message (codeartifact-repository-name-length-ceiling#task#5): expected "Member must have length greater than or equal to 2" then the RepositoryName pattern clause; got the pattern clause first.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay codeartifact-delete-domain-policy-parameter-bounds step task#1 - call DeleteDomainPermissionsPolicy with a 'domain' longer than the 50-char maximum (so both the length bound and the DomainName pattern fail). Read $.message of the 400: the length clause precedes the pattern clause; the recording has the pattern clause first.
3. Cause 2: replay codeartifact-get-package-version-asset-name-length-bounds step task#6 - GetPackageVersionAsset with an empty 'asset'. Expected length-min clause first; emulator emits the pattern clause first.
4. Cause 3: replay codeartifact-get-repository-permissions-policy-name-bounds step task#4 (and task#5 in the same cluster) - GetRepositoryPermissionsPolicy with a 'repository' longer than 100 characters. Expected pattern clause first; emulator emits the length clause first.
5. Cause 4: replay codeartifact-list-repositories-in-domain-administrator-account-length-bound step task#5 - ListRepositoriesInDomain with an 11-digit 'administratorAccount'. Expected length-min clause first; emulator emits the pattern clause first.
6. Cause 5: replay codeartifact-package-group-tag-key-length step task#5 - CreatePackageGroup with an empty tag key. Expected length-min clause first at 'tags.1.member.key'; emulator emits the pattern clause first.
7. Cause 6: replay codeartifact-repository-name-length-ceiling step task#5 - CreateRepository with a single-character 'repository'. Expected length-min clause first; emulator emits the pattern clause first.
8. All six steps (and the other members of their clusters) must pass before this issue is closed.
