Issue-Source: trace-sweep-divergence
Issue-Trace: test-connection-broker-scopes-count-bound
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: test-connection-broker-scopes-count-bound
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|TestConnection|4xx->4xx|$.Message
Issue-Key: glue|TestConnection|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 0761abd0a306ff8eae0247060a1dc3157ac6b4a7

# Glue TestConnection refuses a legacy JDBC connection with ValidationException instead of InvalidInputException

> _Note: this issue was identified against the code base at commit `0761abd0a306ff8eae0247060a1dc3157ac6b4a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestConnection

## Description
Cause 1 of 1: TestConnection against a connection whose ConnectionType it does not support answers the wrong error class with the wrong message (fixture test-connection-broker-scopes-count-bound, step task#1; the cluster also covers step task#2).

AWS: Smithy: TestConnection's modeled errors are AccessDeniedException, ConflictException, EntityNotFoundException, FederationSourceException, GlueEncryptionException, InternalServiceException, InvalidInputException, OperationTimeoutException and ResourceNumberLimitExceededException - ValidationException is not among them, and the Glue service model declares no ValidationException at all. Recorded response: HTTP 400 with __type 'InvalidInputException' and Message 'TestConnection is not supported for the ConnectionType: JDBC'. The fixed text is 'TestConnection is not supported for the ConnectionType: '; the trailing token is a value taken from state - the stored connection's ConnectionType.
Emulator: HTTP 400 with __type 'ValidationException' and Message 'TestConnection is only supported for the Unified Connections' - an error class the operation does not model and a sentence that names no connection type.
Why: an SDK deserializes the error by __type, so a client catching Glue's InvalidInputException does not catch the emulator's ValidationException and the refusal surfaces as an unmodeled/unknown error instead of a handled one; the message also drops the one piece of information AWS puts in it (which ConnectionType was refused), so a client cannot report which connection it must migrate.
Fix: the TestConnection handler's unsupported-connection-type refusal path - raise InvalidInputException and build the message from the connection's stored ConnectionType.
Traces: test-connection-broker-scopes-count-bound#task#1 (cluster also covers #task#2).

Related open issues: 20261222T175235Z-ec2-glue-testconnection-on-a-network-connection-placed.md records the inverse wording problem for a NETWORK connection, and 20261209T190429Z-glue-input-validation-refusals-answer-validationexception-instead-of.md records the same class substitution on other Glue input-validation paths; neither carries this replay key, and the replay reports this cluster as unowned.

## Evidence
Replay: divergence_key service=glue|TestConnection|status=400->400|keys=$.Message,$.__type, verdict=mismatch, expected_status 400 / actual_status 400, affected_count 2 (test-connection-broker-scopes-count-bound#task#1 and #task#2), stub_path empty, owned_by empty.

  $.__type: value_mismatch (expected 'InvalidInputException', got 'ValidationException')
  $.Message: value_mismatch (expected 'TestConnection is not supported for the ConnectionType: JDBC', got 'TestConnection is only supported for the Unified Connections')

Smithy: TestConnection errors = AccessDenied / Conflict / EntityNotFound / FederationSource / GlueEncryption / InternalService / InvalidInput / OperationTimeout / ResourceNumberLimitExceeded (all client errors httpError 400 except InternalServiceException 500). ValidationException is not modeled for this operation.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture test-connection-broker-scopes-count-bound steps task#1 and task#2: each calls Glue TestConnection naming a stored connection whose ConnectionType is JDBC.
3. Compare the 400 body's $.__type and $.Message against the recording.
4. Observe ValidationException / 'TestConnection is only supported for the Unified Connections' instead of InvalidInputException / 'TestConnection is not supported for the ConnectionType: JDBC'.
