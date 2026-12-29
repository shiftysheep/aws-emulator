Issue-Source: trace-sweep-divergence
Issue-Trace: amplifygen3-app-subresource-refusals
Issue-Step: task#9
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifygen3-app-subresource-refusals amplifygen3-deployment-reads-and-refusals amplifygen3-cache-operations-refused-without-deployment amplifygen3-fork-pr-acceptance-refusals
Issue-Shape-Id: com.amazonaws.amplifygen3#Omega
Issue-Key: amplifygen3|GetDeployment|4xx->4xx|$.message
Issue-Key: amplifygen3|ResetCache|4xx->4xx|$.message
Issue-Key: amplifygen3|AcceptForkPullRequestDeployment|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.amplifygen3#Omega
Issue-Trace-Services: com.amazonaws.amplifygen3#Omega
Issue-Commit: 84dc49e2eb2c2948db3395b7c959c648082e3ae4

# amplifygen3 multi-violation validation messages order pattern after length

> _Note: this issue was identified against the code base at commit `84dc49e2eb2c2948db3395b7c959c648082e3ae4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDeployment

## Description
When one member violates BOTH its @pattern and its @length, AWS reports the two violations in a fixed order inside the single "N validation errors detected: ..." message: the @pattern violation FIRST, the @length violation second, joined by "; ". The emulator emits them in the opposite order (length first, pattern second). The violation count, the status (400), the code (ValidationException), the quoted value and the member path are all correct; the defect is the ORDER of the two clauses (and, in each case, the anchors on the echoed pattern - see the two anchor bundles filed alongside this one).

AWS message template for two violations on one member:
  "2 validation errors detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy regular expression pattern: <pattern>; Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must have length <less|greater> than or equal to <bound>"
Fixed text: "2 validation errors detected: ", "Value '", "' at '", "' failed to satisfy constraint: Member must satisfy regular expression pattern: ", "; ", "Member must have length less than or equal to " / "Member must have length greater than or equal to ". Variable parts: <value> from the request, <memberPath> the lowerCamel input path, <pattern> the member's modeled @pattern without `^`/`$`, <bound> the modeled @length min/max. The literal ids and shas in the recordings only fill <value>.

Cause 1 of 3 - GetDeployment, deploymentId (fixture amplifygen3-app-subresource-refusals, step task#9).
AWS: Smithy services/service-com-amazonaws-amplifygen3-omega/smithy-model/com-amazonaws-amplifygen3-omega.json - shape DeploymentId, @length min 10 max 10, @pattern "^[a-z0-9]{10}$"; operation models ValidationException (400). A too-short, wrong-case value breaks both, and AWS orders pattern-then-length.
Emulator: emits length-then-pattern, and renders the pattern as "^[a-z0-9]{10}$".

Cause 2 of 3 - ResetCache, deploymentId (fixture amplifygen3-cache-operations-refused-without-deployment, step task#5). Same DeploymentId constraints, this time an over-long value violating @length max 10 plus @pattern; AWS orders pattern-then-length, emulator length-then-pattern.

Cause 3 of 3 - AcceptForkPullRequestDeployment, commitSha (fixture amplifygen3-fork-pr-acceptance-refusals, step task#2).
AWS: Smithy shape CommitSha, @length min 40 max 40, @pattern "^[0-9a-f]{40}$". A 41-character value violates both; AWS orders pattern-then-length.
Emulator: length-then-pattern, pattern rendered anchored.

Why: the constraint message is a requirement, and a client that asserts on it, logs it, or parses the clause list to decide which member to correct reads the clauses in an order AWS never produces. A consumer that takes the FIRST clause as the primary cause is told "wrong length" where AWS says "wrong format", which points a caller at the wrong repair.

Fix: the shared request-validation stage that collects and formats constraint violations into the ValidationException message (deserialize -> validate -> handle), not the three operation handlers: emit the per-member violations in AWS's order - @pattern before @length - when more than one constraint on the same member fails.

Traces: amplifygen3-app-subresource-refusals#task#9 (also amplifygen3-deployment-reads-and-refusals#task#7); amplifygen3-cache-operations-refused-without-deployment#task#5 (also #task#6); amplifygen3-fork-pr-acceptance-refusals#task#2 (also #task#3, #task#4).

## Evidence
Replay verdict: mismatch on all 3 clusters; expected_status == actual_status == 400, only $.message diverges.

Cause 1 (GetDeployment, amplifygen3-app-subresource-refusals#task#9):
  expected: "2 validation errors detected: Value 'A1B2C3' at 'deploymentId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-z0-9]{10}; Value 'A1B2C3' at 'deploymentId' failed to satisfy constraint: Member must have length greater than or equal to 10"
  actual:   "2 validation errors detected: Value 'A1B2C3' at 'deploymentId' failed to satisfy constraint: Member must have length greater than or equal to 10; Value 'A1B2C3' at 'deploymentId' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-z0-9]{10}$"

Cause 2 (ResetCache, amplifygen3-cache-operations-refused-without-deployment#task#5):
  expected: "2 validation errors detected: Value 'zze9b86d8e9' at 'deploymentId' ... pattern: [a-z0-9]{10}; Value 'zze9b86d8e9' at 'deploymentId' ... Member must have length less than or equal to 10"
  actual:   length clause first, then "... pattern: ^[a-z0-9]{10}$"

Cause 3 (AcceptForkPullRequestDeployment, amplifygen3-fork-pr-acceptance-refusals#task#2):
  expected: "2 validation errors detected: Value '0123456789abcdef0123456789abcdef012345678' at 'commitSha' ... pattern: [0-9a-f]{40}; Value '...' at 'commitSha' ... Member must have length less than or equal to 40"
  actual:   length clause first, then "... pattern: ^[0-9a-f]{40}$"

Fixed vs variable: the clause separator "; ", the count prefix "2 validation errors detected: " and both constraint phrasings are fixed text and are correct. The quoted values ('A1B2C3', 'zze9b86d8e9', the 41-char sha) and member paths come from the request and are correct. The defects are (a) clause order and (b) the anchors on the pattern token.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Cause 1: GetDeployment with deploymentId='A1B2C3' - 6 chars and upper-case, so it violates DeploymentId's @length min 10 and @pattern '^[a-z0-9]{10}$' at once (fixture amplifygen3-app-subresource-refusals, step task#9). Read $.message and compare clause order.
3. Cause 2: ResetCache with deploymentId='zze9b86d8e9' - 11 chars, violating @length max 10 and the fixed-width @pattern (fixture amplifygen3-cache-operations-refused-without-deployment, step task#5).
4. Cause 3: AcceptForkPullRequestDeployment with commitSha='0123456789abcdef0123456789abcdef012345678' - 41 hex chars, violating @length max 40 and @pattern '^[0-9a-f]{40}$' (fixture amplifygen3-fork-pr-acceptance-refusals, step task#2).
5. In each the emulator prints the length clause before the pattern clause; AWS prints pattern first.
