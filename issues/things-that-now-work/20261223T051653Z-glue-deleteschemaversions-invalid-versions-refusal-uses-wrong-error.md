Issue-Source: trace-sweep-divergence
Issue-Trace: glue-schema-version-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-schema-version-lifecycle glue-schema-versions-error-paths
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DeleteSchemaVersions|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 4d3a87cff4c6bf3827b89205b9a0159eea35f720

# Glue DeleteSchemaVersions invalid-Versions refusal uses wrong error message

> _Note: this issue was identified against the code base at commit `4d3a87cff4c6bf3827b89205b9a0159eea35f720`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteSchemaVersions

## Description
Cause 1 of 1: DeleteSchemaVersions rejects a malformed Versions range with the right status and error code but the wrong error message.
AWS: Smithy - Glue DeleteSchemaVersions.Versions targets VersionsString, is @required, @length 1..100000 and @pattern '^[1-9][0-9]*|[1-9][0-9]*-[1-9][0-9]*$'; the operation's modeled client errors are AccessDeniedException, ConcurrentModificationException, EntityNotFoundException and InvalidInputException (httpError 400). The recording shows a 400 whose message is Glue's generic invalid-parameter-characters text: fixed text 'The parameter value contains one or more characters that are not valid. Parameter Name: ' followed by the offending input member's name - here 'Versions' - as its only variable part.
Emulator: HTTP 400 with the same error code but the message 'Invalid Number. Parameter Name: Versions' - the fixed text is the emulator's own wording, not AWS's.
Why: the message is part of the contract clients assert on. SDK retry/classification layers and user-facing tooling that match on Glue's standard parameter-validation text (and any test suite that pins it) see a message AWS never emits, so a pattern violation is reported as a numeric-parse failure and the diagnostic sent to the operator is misleading.
Fix: the DeleteSchemaVersions input validation for the Versions member - it must raise the standard invalid-parameter-characters InvalidInputException message when the value does not match the VersionsString pattern, with the member name interpolated, rather than a bespoke 'Invalid Number' message from the integer parse.
Traces: glue-schema-version-lifecycle#task#7 (representative) and glue-schema-versions-error-paths#task#2, both in the same cluster.

## Evidence
Fixture glue-schema-version-lifecycle, step task#7 (cluster also covers glue-schema-versions-error-paths#task#2): expected_status 400, actual_status 400, verdict mismatch. Detail: "$.Message: value_mismatch (expected 'The parameter value contains one or more characters that are not valid. Parameter Name: Versions', got 'Invalid Number. Parameter Name: Versions')". Fixed text required: 'The parameter value contains one or more characters that are not valid. Parameter Name: '; variable part: the rejected input member's name, taken from the request ('Versions' in these steps). HTTP status (400) and error code match; only $.Message diverges.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-schema-version-lifecycle step task#7 - DeleteSchemaVersions with a Versions value that does not match '^[1-9][0-9]*|[1-9][0-9]*-[1-9][0-9]*$'.
3. Inspect the 400 body: Message reads 'Invalid Number. Parameter Name: Versions' instead of 'The parameter value contains one or more characters that are not valid. Parameter Name: Versions'.
4. The same divergence reproduces at glue-schema-versions-error-paths step task#2.
