Issue-Source: trace-sweep-divergence
Issue-Trace: neptune-create-cluster-global-identifier-length
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: neptune-create-cluster-global-identifier-length neptune-create-cluster-global-identifier-leading-digit neptune-modify-global-cluster-new-identifier-leading-digit neptune-cluster-parameter-group-apply-method-values neptune-npt-traj-cluster-lookup-mistakes
Issue-Shape-Id: com.amazonaws.neptune#AmazonRDSv19
Issue-Key: neptune|CreateDBCluster|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: neptune|CreateDBCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: neptune|CreateDBCluster|4xx->4xx|status
Issue-Key: neptune|ModifyGlobalCluster|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: neptune|ModifyDBClusterParameterGroup|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: neptune|ModifyDBClusterParameterGroup|4xx->4xx|$.ErrorResponse.Error.Code
Issue-Key: neptune|DescribeDBClusters|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.neptune#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.neptune#AmazonRDSv19
Issue-Commit: e47765bd08faae9aa1bd1da2531a9088fc7aeab5

# Neptune parameter validation and not-found refusals diverge from AWS wording, codes and order

> _Note: this issue was identified against the code base at commit `e47765bd08faae9aa1bd1da2531a9088fc7aeab5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBCluster

## Description
The Neptune front door (the shared amazonrdsv19 model) refuses malformed and unresolvable request parameters with its own generic, framework-generated validation text instead of the refusals AWS words for these operations, and in two cases it refuses on the wrong parameter entirely (wrong error code, and one wrong HTTP status). SEVEN net-new causes, all on service `neptune`, all from the wire replay. Every cause below must be closed before this issue is submitted.

Cause 1 of 7: CreateDBCluster — malformed GlobalClusterIdentifier message.
AWS: when GlobalClusterIdentifier does not begin with a letter, CreateDBCluster answers HTTP 400 with error code `InvalidParameterValue` and the message `Invalid global cluster identifier:  <identifier>` — fixed text `Invalid global cluster identifier:` followed by TWO spaces, then the identifier taken verbatim from the request; nothing else in the message varies. (Smithy: CreateDBCluster.GlobalClusterIdentifier targets GlobalClusterIdentifier with @length min 1 max 255 and @pattern ^[A-Za-z][0-9A-Za-z-:._]*$; InvalidParameterValue is a service-common error, so the message itself is recorded behavior only. It is the same message family the already-open issue 20261229T121328Z-docdb-neptune-documentdb-neptune-createdbinstance-refuses-a-digit-led-dbinstanceidentifier documents for DBInstanceIdentifier — that issue covers CreateDBInstance only and does not cover this operation.)
Emulator: status and code are right, the message is the Smithy constraint report: `1 validation error detected: Value '<identifier>' at 'globalClusterIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z][0-9A-Za-z-:._]*`.
Why: a client that matches the refusal text to tell a malformed global-cluster identifier from the other InvalidParameterValue causes never matches, and the text leaks an internal member path (`globalClusterIdentifier`) AWS never emits.
Fix: GlobalClusterIdentifier validation in the CreateDBCluster handler — emit the AWS-worded message with the request's identifier interpolated, rather than letting the generic pattern-constraint reporter answer.
Traces: neptune-create-cluster-global-identifier-leading-digit#task#1.

Cause 2 of 7: ModifyGlobalCluster — malformed NewGlobalClusterIdentifier message (same fault, different operation and member).
AWS: a NewGlobalClusterIdentifier that does not begin with a letter is refused with HTTP 400, code `InvalidParameterValue`, message `Invalid global cluster identifier:  <identifier>` — again the fixed text, two spaces, then the request's identifier. (Smithy: ModifyGlobalCluster.NewGlobalClusterIdentifier targets GlobalClusterIdentifier, @length 1..255, @pattern ^[A-Za-z][0-9A-Za-z-:._]*$; message is recorded behavior only.)
Emulator: `1 validation error detected: Value '<identifier>' at 'newGlobalClusterIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z][0-9A-Za-z-:._]*`.
Why: same as cause 1 — rename-time validation is not distinguishable from any other InvalidParameterValue, so a client cannot report which parameter AWS rejected.
Fix: NewGlobalClusterIdentifier validation in the ModifyGlobalCluster handler; it should share the identifier-validation helper that cause 1 fixes.
Traces: neptune-modify-global-cluster-new-identifier-leading-digit#task#2.

Cause 3 of 7 (representative): CreateDBCluster — an over-long GlobalClusterIdentifier is not validated at all, so the request falls through to a 404 on a different parameter.
AWS: a GlobalClusterIdentifier longer than the modeled maximum is refused with HTTP 400, code `InvalidParameterValue`, message `Invalid global cluster identifier:  <identifier>` (fixed text, two spaces, the request's identifier). (Smithy: GlobalClusterIdentifier @length min 1 max 255; InvalidParameterValue is service-common, message recorded behavior only.) The length rule is checked before any resource in the request is resolved.
Emulator: the length rule is never applied; the request proceeds and is refused with HTTP 404 and code `DBSubnetGroupNotFoundFault`, message `DB subnet group '<name>' does not exist.` — a different status (404 vs 400), a different error code, and a complaint about a parameter the request got right.
Why: a client validating identifier length against the emulator sees a not-found on its subnet group instead of a parameter-validation refusal, so it retries or re-provisions networking rather than fixing the identifier; the 404-vs-400 difference also puts the failure in the wrong retry/handling class.
Fix: GlobalClusterIdentifier validation in the CreateDBCluster handler (length as well as pattern), ordered ahead of DBSubnetGroup resolution.
Traces: neptune-create-cluster-global-identifier-length#task#1 (cluster also covers neptune-create-cluster-global-identifier-length#task#2).

Cause 4 of 7: CreateDBCluster — a well-formed but nonexistent GlobalClusterIdentifier yields the wrong not-found.
AWS: when GlobalClusterIdentifier is well formed but names no global cluster, CreateDBCluster answers HTTP 404 with code `GlobalClusterNotFoundFault` and the message `Global cluster <identifier> not found` — fixed text `Global cluster` and `not found` around the identifier taken from the request. (Smithy: GlobalClusterNotFoundFault is a modeled error of CreateDBCluster with httpError 404 and awsQueryError code GlobalClusterNotFoundFault; the message is recorded behavior only.)
Emulator: HTTP 404 with code `DBSubnetGroupNotFoundFault` and message `DB subnet group '<name>' does not exist.`, naming the DB subnet group the same scenario created, so the global-cluster lookup is never reached and the global-cluster error code is never served. Hypothesis: the CreateDBCluster handler resolves DBSubnetGroupName before it looks up the global cluster, and its subnet-group lookup does not see the subnet group the scenario provisioned.
Why: a client that branches on GlobalClusterNotFoundFault (create the global cluster, then retry) never takes that branch, and instead reports a networking fault that does not exist.
Fix: the CreateDBCluster handler's resource-resolution order and its DBSubnetGroup state lookup — the global-cluster existence check must run and emit GlobalClusterNotFoundFault with the AWS-worded message.
Traces: neptune-create-cluster-global-identifier-leading-digit#task#2 (cluster also covers neptune-create-cluster-global-identifier-length#task#3).

Cause 5 of 7: ModifyDBClusterParameterGroup — an out-of-set ApplyMethod is refused with the generic enum report.
AWS: an ApplyMethod value outside the enum is refused with HTTP 400, code `InvalidParameterValue`, message `ApplyMethod can be either immediate or pending-reboot but not:<value>` — fixed text with the rejected value from the request appended after the colon, no space. (Smithy: Parameter.ApplyMethod targets the ApplyMethod enum with values [immediate, pending-reboot]; the message is recorded behavior only.)
Emulator: right status and code, wrong message — `1 validation error detected: Value '<value>' at 'parameters.1.member.applyMethod' failed to satisfy constraint: Member must satisfy enum value set: [immediate, pending-reboot]`.
Why: the refusal no longer reads like AWS's and exposes an internal member index path; a client matching the documented text to surface a usable hint to its operator never matches.
Fix: ApplyMethod validation in the ModifyDBClusterParameterGroup handler — emit the AWS-worded message instead of the generic enum-constraint report.
Traces: neptune-cluster-parameter-group-apply-method-values#task#2.

Cause 6 of 7: ModifyDBClusterParameterGroup — a case-variant ApplyMethod is rejected as an enum violation instead of being normalized and then refused for the static parameter it targets.
AWS: an ApplyMethod differing from an enum member only in letter case is accepted by the enum check (normalized), and the request is then refused for the real conflict — applying an immediate change to a static parameter — with HTTP 400, code `InvalidParameterCombination` and the message `cannot use immediate apply method for static parameter` (fixed text, no variable parts). (Smithy: ApplyMethod values [immediate, pending-reboot]; InvalidParameterCombination and this message are recorded behavior only.)
Emulator: HTTP 400 with code `InvalidParameterValue` — the wrong code — and message `1 validation error detected: Value '<Value>' at 'parameters.1.member.applyMethod' failed to satisfy constraint: Member must satisfy enum value set: [immediate, pending-reboot]`, so the static-parameter rule is never evaluated.
Why: the emulator never serves InvalidParameterCombination for this combination, so a client cannot distinguish 'you named an unknown apply method' from 'this parameter is static and cannot be applied immediately', and a caller that merely mis-cased a legal value is told the value is illegal.
Fix: ApplyMethod parsing (case-normalization) plus the static-parameter combination check in the ModifyDBClusterParameterGroup handler's validation.
Traces: neptune-cluster-parameter-group-apply-method-values#task#3.

Cause 7 of 7: DescribeDBClusters — the MaxRecords range refusal carries a trailing period AWS does not emit.
AWS: a MaxRecords below the accepted range is refused with HTTP 400, code `InvalidParameterValue`, message `Invalid value <value> for MaxRecords. Must be between 20 and 100` — fixed text with the request's MaxRecords value interpolated and the documented bounds, and NO terminating period. (Smithy: DescribeDBClusters.MaxRecords targets IntegerOptional with no modeled range and is the paginated pageSize; the bounds and message are recorded behavior only.)
Emulator: the same message with a trailing `.` appended: `Invalid value <value> for MaxRecords. Must be between 20 and 100.`
Why: an exact-match assertion on the documented refusal text fails against the emulator even though the status and code are right, so pagination-bound handling cannot be verified.
Fix: the MaxRecords range validation message in the DescribeDBClusters handler — drop the trailing period.
Traces: neptune-npt-traj-cluster-lookup-mistakes#task#5.

## Evidence
Replay of simparity-wire-aws-v1 (214 steps, 199 passed, score 93.0%). Seven net-new clusters, service=neptune (the five Port/catalog clusters are owned by 20261116T010226Z-neptune-dbcluster-projection-publishes-the-emulator-s-listener.md and 20261227T101914Z-neptune-reference-catalogs-diverge-from-the-rds-front.md and are not re-filed here).

Cause 1 — neptune-create-cluster-global-identifier-leading-digit#task#1, CreateDBCluster, 400 vs 400:
  $.ErrorResponse.Error.Message expected 'Invalid global cluster identifier:  1sim2real-probe-neptune-gm-beeee34e'
  actual "1 validation error detected: Value '1sim2real-probe-neptune-gm-beeee34e' at 'globalClusterIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z][0-9A-Za-z-:._]*"

Cause 2 — neptune-modify-global-cluster-new-identifier-leading-digit#task#2, ModifyGlobalCluster, 400 vs 400:
  expected 'Invalid global cluster identifier:  1sim2real-probe-neptune-gcn-2ff1d1b4'
  actual "1 validation error detected: Value '1sim2real-probe-neptune-gcn-2ff1d1b4' at 'newGlobalClusterIdentifier' failed to satisfy constraint: Member must satisfy regular expression pattern: [A-Za-z][0-9A-Za-z-:._]*"

Cause 3 — neptune-create-cluster-global-identifier-length#task#1 (+#task#2), CreateDBCluster:
  status: expected 400, got 404
  $.ErrorResponse.Error.Code expected 'InvalidParameterValue', got 'DBSubnetGroupNotFoundFault'
  $.ErrorResponse.Error.Message expected 'Invalid global cluster identifier:  <255+ char identifier>', got "DB subnet group '<name>' does not exist."

Cause 4 — neptune-create-cluster-global-identifier-leading-digit#task#2 (+ neptune-create-cluster-global-identifier-length#task#3), CreateDBCluster, 404 vs 404:
  $.ErrorResponse.Error.Code expected 'GlobalClusterNotFoundFault', got 'DBSubnetGroupNotFoundFault'
  $.ErrorResponse.Error.Message expected 'Global cluster <identifier> not found', got "DB subnet group '<name>' does not exist."

Cause 5 — neptune-cluster-parameter-group-apply-method-values#task#2, ModifyDBClusterParameterGroup, 400 vs 400:
  expected 'ApplyMethod can be either immediate or pending-reboot but not:deferred'
  actual "1 validation error detected: Value 'deferred' at 'parameters.1.member.applyMethod' failed to satisfy constraint: Member must satisfy enum value set: [immediate, pending-reboot]"

Cause 6 — neptune-cluster-parameter-group-apply-method-values#task#3, ModifyDBClusterParameterGroup, 400 vs 400:
  $.ErrorResponse.Error.Code expected 'InvalidParameterCombination', got 'InvalidParameterValue'
  $.ErrorResponse.Error.Message expected 'cannot use immediate apply method for static parameter', got "1 validation error detected: Value 'Immediate' at 'parameters.1.member.applyMethod' failed to satisfy constraint: Member must satisfy enum value set: [immediate, pending-reboot]"

Cause 7 — neptune-npt-traj-cluster-lookup-mistakes#task#5, DescribeDBClusters, 400 vs 400:
  expected 'Invalid value 10 for MaxRecords. Must be between 20 and 100'
  actual 'Invalid value 10 for MaxRecords. Must be between 20 and 100.'

In every quoted message the fixed text is the requirement; the identifiers, subnet-group names, parameter values and the MaxRecords number are values taken from the request or the emulator's state and are not part of the template.

## Steps to Reproduce
1. Replay neptune-create-cluster-global-identifier-length (step task#1): call neptune CreateDBCluster with Engine=neptune, a valid DBClusterIdentifier and DBSubnetGroupName, and a GlobalClusterIdentifier longer than 255 characters. Expect 400/InvalidParameterValue 'Invalid global cluster identifier:  <identifier>'; the emulator answers 404/DBSubnetGroupNotFoundFault.
2. Replay neptune-create-cluster-global-identifier-leading-digit#task#1: same call with a GlobalClusterIdentifier starting with a digit. Code and status match; compare the message with 'Invalid global cluster identifier:  <identifier>'.
3. Replay neptune-create-cluster-global-identifier-leading-digit#task#2: repeat with the letter-led form of that identifier, naming a global cluster that does not exist. Expect 404/GlobalClusterNotFoundFault 'Global cluster <identifier> not found'; the emulator answers DBSubnetGroupNotFoundFault for the subnet group the scenario created.
4. Replay neptune-modify-global-cluster-new-identifier-leading-digit#task#2: call ModifyGlobalCluster with an existing GlobalClusterIdentifier and a digit-led NewGlobalClusterIdentifier; compare the message.
5. Replay neptune-cluster-parameter-group-apply-method-values#task#2 and #task#3: call ModifyDBClusterParameterGroup on a Neptune cluster parameter group with Parameters[1].ApplyMethod='deferred' (expect the 'ApplyMethod can be either immediate or pending-reboot but not:deferred' message) and then with ApplyMethod='Immediate' on a static parameter (expect 400/InvalidParameterCombination 'cannot use immediate apply method for static parameter').
6. Replay neptune-npt-traj-cluster-lookup-mistakes#task#5: call DescribeDBClusters with MaxRecords=10 and compare the message byte-for-byte — the emulator appends a trailing period.
7. Re-run replay_wire_corpus and confirm all seven clusters pass.
