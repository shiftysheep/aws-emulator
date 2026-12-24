Issue-Source: trace-sweep-divergence
Issue-Trace: glue-batch-create-partition-name-length-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-batch-create-partition-name-length-bounds glue-batch-delete-connection-list-and-catalog-id-edges glue-batch-get-partition-name-length-edges glue-batch-update-partition-rejects-database-and-catalog-id-past-255 glue-create-partition-catalog-and-database-length-edges glue-delete-partition-catalog-and-database-length-edges glue-delete-table-version-name-length-edge
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|BatchCreatePartition|4xx->4xx|$.Message
Issue-Key: glue|BatchCreatePartition|4xx->4xx|$.__type
Issue-Key: glue|BatchDeleteConnection|4xx->4xx|$.Message
Issue-Key: glue|BatchDeleteConnection|4xx->4xx|$.__type
Issue-Key: glue|BatchGetPartition|4xx->4xx|$.Message
Issue-Key: glue|BatchGetPartition|4xx->4xx|$.__type
Issue-Key: glue|BatchUpdatePartition|4xx->4xx|$.Message
Issue-Key: glue|BatchUpdatePartition|4xx->4xx|$.__type
Issue-Key: glue|CreatePartition|4xx->4xx|$.Message
Issue-Key: glue|CreatePartition|4xx->4xx|$.__type
Issue-Key: glue|DeletePartition|4xx->4xx|$.__type
Issue-Key: glue|DeleteTableVersion|4xx->4xx|$.Message
Issue-Key: glue|DeleteTableVersion|4xx->4xx|$.__type
Issue-Related: 20261030T000205Z-glue-delete-path-refusals-carry-emulator-authored-messages.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue partition and batch catalog writes misclassify an over-long CatalogId

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchCreatePartition

## Description
7 causes, one shared fault: when `CatalogId` is longer than the modelled 255-byte limit, Glue's write/batch paths must answer its own InvalidInputException with a fixed sentence, and the emulator instead answers an unmodelled ValidationException (or AccessDeniedException) with no `Message` member at all.

Cause 1 of 7: BatchCreatePartition.
AWS: Smithy: BatchCreatePartition.CatalogId targets com.amazonaws.glue#CatalogIdString, @length min 1 max 255. A CatalogId past that limit is refused HTTP 400 with `__type` "InvalidInputException" and the fixed message `CatalogId cannot exceed the size limit of 255 bytes` (fixed text only - no request-derived parts).
Emulator: HTTP 400 with `__type` "ValidationException" and no `Message` member (recorded as missing).
Why: a client that switches on the Glue error code sees an error class Glue does not model for this operation, and a client that reads `Message` to explain the failure gets nothing.
Fix: the CatalogId pre-check shared by the catalog operation handlers - it must raise InvalidInputException carrying that message rather than falling through to the generic constraint validator.
Traces: glue-batch-create-partition-name-length-bounds#task#4 (also #task#5).

Cause 2 of 7: BatchDeleteConnection. Same AWS behaviour and same modelled constraint. Emulator answers HTTP 400 `__type` "AccessDeniedException" with an authorization narrative naming the over-long id as an ARN account field, instead of InvalidInputException `CatalogId cannot exceed the size limit of 255 bytes`. Why: the caller is told it lacks permission for a request that is simply malformed, so retry/credential logic is driven down the wrong branch. Fix: same CatalogId pre-check, which must run before the authorization step. Traces: glue-batch-delete-connection-list-and-catalog-id-edges#task#4.

Cause 3 of 7: BatchGetPartition. Emulator answers ValidationException with no `Message`; AWS answers InvalidInputException `CatalogId cannot exceed the size limit of 255 bytes`. Traces: glue-batch-get-partition-name-length-edges#task#1 (also #task#2, #task#3).

Cause 4 of 7: BatchUpdatePartition. Same divergence. Traces: glue-batch-update-partition-rejects-database-and-catalog-id-past-255#task#6 (also #task#7, #task#8).

Cause 5 of 7: CreatePartition. Same divergence. Traces: glue-create-partition-catalog-and-database-length-edges#task#3.

Cause 6 of 7: DeletePartition. Same divergence. Traces: glue-delete-partition-catalog-and-database-length-edges#task#3.

Cause 7 of 7: DeleteTableVersion. Same divergence. Traces: glue-delete-table-version-name-length-edge#task#3 (also #task#4, #task#5).

The open issue 20261209T190429Z-glue-input-validation-refusals-answer-validationexception-instead-of.md describes the same error-class substitution for other operations and does not carry these replay keys.

## Evidence
Expected (AWS, all seven): HTTP 400, body `{"__type": "InvalidInputException", "Message": "CatalogId cannot exceed the size limit of 255 bytes"}`. The message is wholly fixed text.
Actual (emulator): HTTP 400 with `__type` "ValidationException" and `Message` absent for BatchCreatePartition, BatchGetPartition, BatchUpdatePartition, CreatePartition, DeletePartition, DeleteTableVersion; HTTP 400 with `__type` "AccessDeniedException" and an authorization message for BatchDeleteConnection.
Smithy: com.amazonaws.glue#CatalogIdString @length {min 1, max 255}.

## Steps to Reproduce
Replay fixture glue-batch-create-partition-name-length-bounds step task#4 (and the steps listed per cause): call the operation with CatalogId set to a 256+ byte string and compare the response `__type`/`Message` and status.
