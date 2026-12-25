Issue-Source: trace-sweep-divergence
Issue-Trace: create-domain-encryption-key-whitespace-pattern-edge
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-domain-encryption-key-whitespace-pattern-edge codeartifact-list-domains-token-whitespace-pattern codeartifact-domain-policy-revision-pattern codeartifact-list-repositories-parameter-bounds codeartifact-package-group-pattern-length-ceiling
Issue-Shape-Id: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Key: codeartifact|CreateDomain|4xx->4xx|$.message
Issue-Key: codeartifact|ListDomains|4xx->4xx|$.message
Issue-Key: codeartifact|PutDomainPermissionsPolicy|4xx->4xx|$.message
Issue-Key: codeartifact|ListRepositories|4xx->4xx|$.message
Issue-Key: codeartifact|CreatePackageGroup|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Trace-Services: com.amazonaws.codeartifact#CodeArtifactControlPlaneService
Issue-Commit: 216d0723fd92b1625121c7d35434bf8793d3b472

# codeartifact ValidationException messages diverge: wrong pattern text, clause order and a missing clause

> _Note: this issue was identified against the code base at commit `216d0723fd92b1625121c7d35434bf8793d3b472`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDomain

## Description
The CodeArtifact shared input-constraint validator composes the body of its 400 ValidationException from the wrong material in three distinct ways: (a) for every member whose Smithy @pattern is ^\S+$ it renders some OTHER shape's pattern text in the clause, (b) on ListRepositories it emits the two violation clauses in the opposite order to AWS, and (c) on CreatePackageGroup it emits only one of the two clauses AWS reports. Status (400) and the x-amzn-errortype (ValidationException) match on every cause; only $.message diverges. FIVE causes follow; each must be re-replayed for this issue to close.

Shared message rule (all causes): AWS's envelope is 'N validation errors detected: ' followed by one clause per failed constraint, clauses joined by '; ', and N is the number of clauses. Clause text is fixed - "Value '<value>' at '<member>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>" / "... Member must have length greater than or equal to <min>" / "... Member must have length less than or equal to <max>". Its variable parts come from the request (the rejected value, the member name) and from the model (the bound, the pattern), and the <pattern> rendered is the member's OWN @pattern with the ^...$ anchors stripped. The clause ORDER and the clause COUNT are part of the message.

Cause 1 of 5: CreateDomain, member 'encryptionKey'.
AWS: Smithy CreateDomain.encryptionKey targets Arn, @length(min 1, max 1011), @pattern ^\S+$; error ValidationException httpError 400. A value containing a space fails only the pattern, so the body is "1 validation error detected: Value '<encryptionKey>' at 'encryptionKey' failed to satisfy constraint: Member must satisfy regular expression pattern: \S+" - fixed text as quoted, with the rejected value taken from the request and the pattern taken from that member's own @pattern.
Emulator: same status and same clause skeleton, but the pattern is rendered as '[^\p{C}\p{IsWhitespace}]+' - the PackageGroupPattern character class, not Arn's \S+.
Why: a client that parses, logs or surfaces the reported pattern is told the ARN must exclude all Unicode control and whitespace characters when AWS only requires it to contain no whitespace; any client that re-validates locally against the reported expression, or asserts on the AWS message, disagrees with the service.
Fix: the clause formatter in the codeartifact crate's shared input-constraint validator, where the pattern clause is built - it must render the violated member's own @pattern (anchors stripped), not a hard-coded or default character class.
Traces: create-domain-encryption-key-whitespace-pattern-edge#task#2.

Cause 2 of 5: ListDomains, member 'nextToken'.
AWS: Smithy ListDomains.nextToken targets PaginationToken, @length(min 1, max 2000), @pattern ^\S+$; error ValidationException httpError 400. A token containing a space yields "1 validation error detected: Value '<nextToken>' at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: \S+".
Emulator: pattern rendered as '[^\p{C}\p{IsWhitespace}]+'. Same defect as cause 1, reached through a PaginationToken member.
Why: as cause 1 - a paginating client is told the token alphabet is narrower than the service actually enforces.
Fix: as cause 1.
Traces: codeartifact-list-domains-token-whitespace-pattern#task#1.

Cause 3 of 5: PutDomainPermissionsPolicy, member 'policyRevision'.
AWS: Smithy PutDomainPermissionsPolicy.policyRevision targets PolicyRevision, @length(min 1, max 100), @pattern ^\S+$; error ValidationException httpError 400. A revision containing a space yields "1 validation error detected: Value '<policyRevision>' at 'policyRevision' failed to satisfy constraint: Member must satisfy regular expression pattern: \S+".
Emulator: pattern rendered as '[^\p{C}\p{IsWhitespace}]+'. Same defect as cause 1, reached through a PolicyRevision member. (The sibling DeleteRepositoryPermissionsPolicy/DeleteDomainPermissionsPolicy occurrences of this same wrong pattern text are owned by open issue 20261218T074152Z-codeartifact-delete-operations-order-the-validationexception-length-and.md; this cause is on PutDomainPermissionsPolicy, which no open issue carries.)
Why: as cause 1 - an optimistic-concurrency client that validates or echoes the reported pattern diverges from the service.
Fix: as cause 1.
Traces: codeartifact-domain-policy-revision-pattern#task#3.

Cause 4 of 5: ListRepositories, member 'repositoryPrefix'.
AWS: Smithy ListRepositories.repositoryPrefix targets RepositoryName, @length(min 2, max 100), @pattern ^[A-Za-z0-9][A-Za-z0-9._\-]{1,99}$; error ValidationException httpError 400. A single-character prefix violates BOTH constraints, and AWS reports the PATTERN clause first and the minimum-length clause second: "2 validation errors detected: Value '<repositoryPrefix>' at 'repositoryPrefix' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z0-9][A-Za-z0-9._\-]{1,99}; Value '<repositoryPrefix>' at 'repositoryPrefix' failed to satisfy constraint: Member must have length greater than or equal to 2".
Emulator: identical status and identical clause texts, but ordered length-first/pattern-second.
Why: a client that surfaces, logs or asserts on the first reported violation is told the prefix is too short where AWS tells it the prefix has the wrong character set; message-equality assertions fail outright.
Fix: the multi-violation message composer in the same shared validator - it must emit the clauses in AWS's order rather than in trait-evaluation order. Open issues 20261218T074152Z-codeartifact-read-operations-order-the-validationexception-length-and.md and ...-delete-operations-order-... own the read and delete operation families; ListRepositories is in neither and is not covered by them.
Traces: codeartifact-list-repositories-parameter-bounds#task#4.

Cause 5 of 5: CreatePackageGroup, member 'packageGroup'.
AWS: Smithy CreatePackageGroup.packageGroup targets PackageGroupPattern, @length(min 2, max 520), @pattern ^[^\p{C}\p{IsWhitespace}]+$; error ValidationException httpError 400. For a group pattern longer than 520 characters AWS reports TWO clauses: the generic maximum-length clause AND a service-specific clause whose fixed text is "Value '<packageGroup>' at 'packageGroup' failed to satisfy constraint: Pattern length must be less than 520 characters." - so the envelope reads '2 validation errors detected: ' (recorded behavior for the second clause; the model states only the @length bound).
Emulator: emits '1 validation error detected: ' with the maximum-length clause only; the 'Pattern length must be less than 520 characters.' clause is absent, so both the count and the clause set are wrong.
Why: a client is told only the generic length bound and never the package-group-pattern-specific rule, and any client comparing the violation count or the clause set to AWS's disagrees.
Fix: CreatePackageGroup's own input validation in the codeartifact crate (the package-group pattern check), which must contribute its clause to the shared validator's violation list in addition to the @length clause.
Traces: codeartifact-package-group-pattern-length-ceiling#task#4.

## Evidence
Replay of simparity-wire-aws-v1 (175 fixtures, 1290 steps, 1268 passed) against the emulator built from this checkout. All five causes match on HTTP status (400) and on x-amzn-errortype (ValidationException); only $.message diverges.

Cause 1 - create-domain-encryption-key-whitespace-pattern-edge#task#2, key service=codeartifact|CreateDomain|status=400->400|keys=$.message
  expected (template): "1 validation error detected: Value '<encryptionKey>' at 'encryptionKey' failed to satisfy constraint: Member must satisfy regular expression pattern: \S+"
  actual   (template): same, with pattern '[^\p{C}\p{IsWhitespace}]+'
  (<encryptionKey> is the whitespace-bearing value from the request; one recorded run used a KMS key ARN followed by ' primary' - that value fills the template, it is not part of it.)

Cause 2 - codeartifact-list-domains-token-whitespace-pattern#task#1 (also #task#2), key service=codeartifact|ListDomains|status=400->400|keys=$.message
  expected: "... at 'nextToken' failed to satisfy constraint: Member must satisfy regular expression pattern: \S+"
  actual:   "... Member must satisfy regular expression pattern: [^\p{C}\p{IsWhitespace}]+"

Cause 3 - codeartifact-domain-policy-revision-pattern#task#3 (also #task#4), key service=codeartifact|PutDomainPermissionsPolicy|status=400->400|keys=$.message
  expected: "... at 'policyRevision' failed to satisfy constraint: Member must satisfy regular expression pattern: \S+"
  actual:   "... Member must satisfy regular expression pattern: [^\p{C}\p{IsWhitespace}]+"

Cause 4 - codeartifact-list-repositories-parameter-bounds#task#4, key service=codeartifact|ListRepositories|status=400->400|keys=$.message
  expected: "2 validation errors detected: <pattern clause>; <min-length clause>"
  actual:   "2 validation errors detected: <min-length clause>; <pattern clause>"
  (clause texts identical on both sides; only the order differs.)

Cause 5 - codeartifact-package-group-pattern-length-ceiling#task#4 (also #task#5), key service=codeartifact|CreatePackageGroup|status=400->400|keys=$.message
  expected: "2 validation errors detected: <max-length clause>; Value '<packageGroup>' at 'packageGroup' failed to satisfy constraint: Pattern length must be less than 520 characters."
  actual:   "1 validation error detected: <max-length clause>"
  (the over-520-character '/generic/...' value in the recording fills the template.)

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Cause 1: replay create-domain-encryption-key-whitespace-pattern-edge step task#2 - CreateDomain with an 'encryptionKey' containing a space. Read $.message of the 400: the reported pattern is '[^\p{C}\p{IsWhitespace}]+' instead of '\S+'.
3. Cause 2: replay codeartifact-list-domains-token-whitespace-pattern step task#1 - ListDomains with a 'nextToken' containing a space; same wrong pattern text.
4. Cause 3: replay codeartifact-domain-policy-revision-pattern step task#3 - PutDomainPermissionsPolicy with a 'policyRevision' containing a space; same wrong pattern text.
5. Cause 4: replay codeartifact-list-repositories-parameter-bounds step task#4 - ListRepositories with a one-character 'repositoryPrefix' (violates both @length min 2 and @pattern). The 400 message lists the length clause before the pattern clause; the recording has pattern first.
6. Cause 5: replay codeartifact-package-group-pattern-length-ceiling step task#4 - CreatePackageGroup with a 'packageGroup' longer than 520 characters. The 400 message reports '1 validation error detected' with the length clause only; the recording reports '2 validation errors detected' and adds the 'Pattern length must be less than 520 characters.' clause.
