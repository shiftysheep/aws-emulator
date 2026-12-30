Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: docdb__neptune.create-instance-digit-led-identifier-rejected-alike-by-docdb-and-neptune
Issue-Key: docdb__neptune.create-instance-digit-led-identifier-rejected-alike-by-docdb-and-neptune|run#9|AssertionError|assert got == ("InvalidParameterValue", f"Invalid database identifier: {d_bad}"), (
Issue-Finder-Service: com.amazonaws.neptune#AmazonRDSv19
Issue-Trace-Services: com.amazonaws.docdb#AmazonRDSv19 com.amazonaws.neptune#AmazonRDSv19
Issue-Commit: 7e776a8faba9a4e477da2d5f2a95e6d7cccd2844

# DocumentDB/Neptune CreateDBInstance refuses a digit-led DBInstanceIdentifier with the wrong InvalidParameterValue message

> _Note: this issue was identified against the code base at commit `7e776a8faba9a4e477da2d5f2a95e6d7cccd2844`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateDBInstance

## Description
Cause 1 of 1: the identifier-validation refusal served by the shared DocumentDB/Neptune front door carries RDS's generic identifier-rule text instead of the message AWS words for a malformed database identifier.

AWS: CreateDBInstance refuses a DBInstanceIdentifier whose first character is a digit with HTTP 400, error code InvalidParameterValue and the message `Invalid database identifier:  <identifier>` — fixed text `Invalid database identifier:` followed by TWO spaces, then the identifier taken verbatim from the request. The same (code, message) pair answers DescribeDBInstances when it is given that malformed identifier, and the same pair comes back through both the DocumentDB and the Neptune front door (both are the amazonrdsv19 model; Smithy: CreateDBInstance.DBInstanceIdentifier is a required String with no modeled pattern, and InvalidParameterValue is a service-common error, so the message is recorded behavior only). The letter-led neighbour passes that rule and is refused later for the cluster it names, with DBClusterNotFoundFault `The source cluster could not be found or cannot be accessed: <cluster-id>`.
Emulator: the digit-led identifier is refused with the right code but the wrong message — InvalidParameterValue, `The parameter DBInstanceIdentifier is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.`
Why: a client (or a cross-service test) that matches on the refusal text to tell a malformed identifier from the other InvalidParameterValue causes never matches, and the DocumentDB/Neptune refusal no longer reads like the one AWS documents for db-instance-add. Because the wrong message is served on the very first refusal, the rest of the shared-identifier contract (the read-back refusal, the letter-led neighbour's DBClusterNotFoundFault, and the cross-API not-found reads) is never exercised against the emulator.
Fix: the DBInstanceIdentifier validation that the CreateDBInstance (and DescribeDBInstances) handler shares in the docdb/neptune/rds front door — it must emit the `Invalid database identifier:  <identifier>` message for a malformed identifier, with the identifier interpolated from the request.
Traces: docdb__neptune.create-instance-digit-led-identifier-rejected-alike-by-docdb-and-neptune (assertion at check line 59).

## Evidence
Expected (recorded AWS): ('InvalidParameterValue', 'Invalid database identifier:  7sim2real-xsvc-docdb-inst-<suffix>') — fixed text plus the request's identifier.
Actual (emulator): ('InvalidParameterValue', 'The parameter DBInstanceIdentifier is not a valid identifier. Identifiers must begin with a letter; must contain only ASCII letters, digits, and hyphens; and must not end with a hyphen or contain two consecutive hyphens.')
AssertionError: "DocumentDB: a digit-led instance identifier answered ('InvalidParameterValue', 'The parameter DBInstanceIdentifier is not a valid identifier. ...')".

## Steps to Reproduce
1. Call docdb CreateDBInstance with DBInstanceIdentifier="7<lower-case-name>", DBInstanceClass="db.t3.medium", Engine="docdb", DBClusterIdentifier=<a cluster that does not exist>.
2. Observe the error message: it is the generic RDS identifier-rule sentence, not `Invalid database identifier:  7<lower-case-name>`.
3. Repeat through the neptune client with Engine="neptune"; the same message comes back.
4. Replay docdb__neptune.create-instance-digit-led-identifier-rejected-alike-by-docdb-and-neptune.
