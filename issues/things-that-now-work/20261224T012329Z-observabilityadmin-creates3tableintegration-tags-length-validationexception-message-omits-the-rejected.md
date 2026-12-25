Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: observabilityadmin.create-s3-table-integration-fifty-one-tags-rejected
Issue-Shape-Id: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Key: observabilityadmin.create-s3-table-integration-fifty-one-tags-rejected|run#17|AssertionError|assert echo, f"51 creation tags answered {(code, message)!r}"
Issue-Finder-Service: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Trace-Services: com.amazonaws.observabilityadmin#ObservabilityAdmin
Issue-Commit: 8c2ac4336f6c30f92ccd73d973c94ea347faecc7

# CreateS3TableIntegration tags @length ValidationException message omits the rejected tag map ('Value at ...' instead of "Value '<map>' at ...")

> _Note: this issue was identified against the code base at commit `8c2ac4336f6c30f92ccd73d973c94ea347faecc7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateS3TableIntegration

## Description
Cause 1 of 1: the ValidationException the emulator raises when CreateS3TableIntegration is called with more than 50 creation tags drops the offending value from the standard AWS validation sentence.

AWS: Smithy (services/service-com-amazonaws-observabilityadmin-observabilityadmin/smithy-model): CreateS3TableIntegration input member `Tags` targets `TagMapInput` with @length {min: 1, max: 50}; modeled error ValidationException (HTTP 400). A map above that bound is refused with the constraint-violation sentence AWS uses for every length-constrained member, which quotes the submitted value:

  1 validation error detected: Value '<submitted value>' at '<member path>' failed to satisfy constraint: Member must have length less than or equal to 50

Fixed text of that template: `1 validation error detected: Value '`, `' at '`, `' failed to satisfy constraint: Member must have length less than or equal to `, plus the limit taken from the model (50 here). Variable parts, all taken from the request and the model: the submitted value rendered as `{k=v, k=v, ...}` (the map's entries in no documented order), the member path (`tags`) and the modeled maximum. The recorded AWS answer for this check is ValidationException / HTTP 400 with the quoted map present; the check parses the echoed map out of the message and then asserts the whole message equals the template filled with exactly the tags it sent, so the echo must reproduce the submitted map, not a placeholder.

Emulator: code and status are right (ValidationException / 400), the member path and the limit are right, but the quoted value and its surrounding `Value '<value>' ` text are missing entirely. The replay recorded the message:

  1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50

Why: the quoted value is how a client, an SDK validation wrapper or an operator log identifies WHICH submitted value was rejected when a request carries several constrained members; a message naming only the member path cannot be parsed for the offending value, and any client or test asserting on AWS's documented validation sentence breaks even though the request was correctly refused. The surrounding behavior (the refused create leaving no integration behind, and the 50-tag create succeeding) is otherwise exercised by the same check and depends on the refusal being graded correctly.

Fix: the ValidationException message builder used by CreateS3TableIntegration's input validation must splice the submitted value into the sentence as `Value '<value>' at '<path>' ...`, rendering a map value as `{k=v, ...}`. Note the already-open issue 20261219T151327Z-observabilityadmin-createtelemetryrule-enum-constraint-validationexception-message-omits-the-rejected.md reports the same omission for the ENUM constraint sentence of CreateTelemetryRule and scopes its fix to the telemetry-rule rejection helper; this cause is a different operation, member and constraint class (map @length on CreateS3TableIntegration.Tags) and is not covered by it — if both paths share one message builder, correct it there so every constraint class quotes the value.

Traces: observabilityadmin.create-s3-table-integration-fifty-one-tags-rejected.

## Evidence
Check observabilityadmin.create-s3-table-integration-fifty-one-tags-rejected, step: CreateS3TableIntegration(RoleArn=<role created by the check>, Encryption={SseAlgorithm: 'AES256'}, Tags=<map of 51 entries>).

Expected (AWS): ValidationException / HTTP 400 with message matching
  1 validation error detected: Value '{<the 51 submitted key=value pairs, comma-space separated, order unspecified>}' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50
and the echoed pairs equal to the tag map that was sent.

Actual (emulator): ValidationException / HTTP 400 with message
  1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50

Difference: the segment "Value '<submitted tag map>' at" is rendered as "Value at" — the quoted submitted value is dropped. Error code, HTTP status, member path ('tags') and the limit (50) all match; only the message text diverges.

Failing assertion from the replay:
  AssertionError: 51 creation tags answered ('ValidationException', "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50")

## Steps to Reproduce
1. Boot the emulator and point an observabilityadmin client (and an iam client) at it.
2. Create an IAM role the integration can assume (trust policy for logs.amazonaws.com with aws:SourceAccount = the account) and note its ARN.
3. Ensure no S3 table integration exists in the account/Region (it is an account singleton): CreateS3TableIntegration with no tags, wait for ACTIVE, then DeleteS3TableIntegration and wait until GetS3TableIntegration answers ResourceNotFoundException.
4. Call CreateS3TableIntegration(RoleArn=<role ARN>, Encryption={'SseAlgorithm': 'AES256'}, Tags=<51 distinct key/value pairs>).
5. Catch the ClientError and inspect Error.Code and Error.Message.
   - Code is ValidationException and status is 400 (correct).
   - Message is "1 validation error detected: Value at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50" instead of "1 validation error detected: Value '{label-01=value-01, ...}' at 'tags' failed to satisfy constraint: Member must have length less than or equal to 50" — i.e. the quoted submitted map is missing.
6. Equivalently: replay check observabilityadmin.create-s3-table-integration-fifty-one-tags-rejected.
