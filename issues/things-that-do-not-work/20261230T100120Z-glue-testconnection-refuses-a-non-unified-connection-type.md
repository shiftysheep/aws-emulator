Issue-Source: trace-sweep-divergence
Issue-Trace: glue-test-connection-rejections
Issue-Step: task#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-test-connection-rejections
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|TestConnection|4xx->4xx|$.Message
Issue-Key: glue|TestConnection|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: bf92dc84ee211a6b2678c354deb979d100c41c9d

# Glue TestConnection refuses a non-unified connection type with InvalidInputException instead of ValidationException

> _Note: this issue was identified against the code base at commit `bf92dc84ee211a6b2678c354deb979d100c41c9d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestConnection

## Description
Cause 1 of 1 — TestConnection against a stored connection whose type is not a Unified Connection is refused with the wrong error code and an emulator-authored message (fixture glue-test-connection-rejections, step task#2).

AWS: Smithy (com.amazonaws.glue#AWSGlue) models TestConnection with ConnectionName (NameString, @length 1..255), CatalogId and TestConnectionInput, and binds AccessDeniedException, ConflictException, EntityNotFoundException, FederationSourceException, GlueEncryptionException, InternalServiceException, InvalidInputException, OperationTimeoutException and ResourceNumberLimitExceededException — it says nothing about which connection types may be tested, so the refusal itself is recorded behavior only. The recorded response is HTTP 400 with __type 'ValidationException' and the message 'TestConnection is only supported for the Unified Connections'. That message is fixed text in full: it has no variable part, and in particular it does not name the connection or its type.

Emulator: answers HTTP 400 (status matches) but with __type 'InvalidInputException' and the message 'TestConnection is not supported for the ConnectionType: JDBC' — an emulator-authored template 'TestConnection is not supported for the ConnectionType: <ConnectionType>' that interpolates the stored connection's type ('JDBC' is this recording's value filling that slot, not part of any requirement).

Why: a client that catches ValidationException to mean 'this connection predates Unified Connections, skip validation and continue' instead receives InvalidInputException — the code reserved for a malformed request — and so reports its own input as bad and aborts. The error code and the message are both part of the contract, and the emulator diverges on both. Note also that the recorded code, ValidationException, is not among TestConnection's modeled errors, so a handler that only ever returns modeled shapes will not produce it without an explicit mapping.

Fix: the Glue crate's TestConnection handler — the unified-connection gate on the path that resolves a connection by ConnectionName: emit ValidationException with AWS's fixed sentence rather than InvalidInputException with the echoed connection type. The open behavioral issue 'ec2__glue: TestConnection on a NETWORK connection placed in an EC2 subnet is refused InvalidInputException with the connection type echoed, not ValidationException ...' describes the same gate reached with a NETWORK connection, but carries no wire replay key; this cluster is the JDBC witness on the wire corpus and is filed with its own.

Traces: glue-test-connection-rejections step task#2.

## Evidence
glue-test-connection-rejections#task#2: expected status 400, actual status 400. $.__type: value_mismatch (expected 'ValidationException', got 'InvalidInputException'). $.Message: value_mismatch (expected 'TestConnection is only supported for the Unified Connections', got 'TestConnection is not supported for the ConnectionType: JDBC'). Fixed text required: the whole sentence 'TestConnection is only supported for the Unified Connections'; variable parts: none. 'JDBC' in the actual message is the stored connection's ConnectionType being echoed, a value AWS's message does not contain.

## Steps to Reproduce
Boot the emulator and replay fixture glue-test-connection-rejections, step task#2. Minimal repro: glue.create_connection(ConnectionInput={'Name': n, 'ConnectionType': 'JDBC', 'ConnectionProperties': {...}}), then glue.test_connection(ConnectionName=n) and read Error.Code and Error.Message — expect ('ValidationException', 'TestConnection is only supported for the Unified Connections').
