Issue-Source: trace-sweep-divergence
Issue-Trace: glue-describe-entity-connection-name-and-catalog-id-length-edges
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-describe-entity-connection-name-and-catalog-id-length-edges glue-get-column-statistics-for-table-name-length-edges glue-get-databases-page-size-and-catalog-id-length-edges glue-get-partition-catalog-and-database-length-edges glue-get-table-version-name-length-edges glue-get-table-versions-name-length-edges
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeEntity|4xx->4xx|$.Message
Issue-Key: glue|GetColumnStatisticsForTable|4xx->4xx|$.Message
Issue-Key: glue|GetColumnStatisticsForTable|4xx->4xx|$.__type
Issue-Key: glue|GetDatabases|4xx->4xx|$.Message
Issue-Key: glue|GetDatabases|4xx->4xx|$.__type
Issue-Key: glue|GetPartition|4xx->4xx|$.Message
Issue-Key: glue|GetPartition|4xx->4xx|$.__type
Issue-Key: glue|GetTableVersion|4xx->4xx|$.Message
Issue-Key: glue|GetTableVersion|4xx->4xx|$.__type
Issue-Key: glue|GetTableVersions|4xx->4xx|$.Message
Issue-Key: glue|GetTableVersions|4xx->4xx|$.__type
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: c153ed9d85eeee575bb763b69d4d6f848ac6732f

# Glue read paths misclassify an over-long CatalogId as ValidationException

> _Note: this issue was identified against the code base at commit `c153ed9d85eeee575bb763b69d4d6f848ac6732f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDatabases

## Description
6 causes, one shared fault, the read-side half of the same CatalogId pre-check: an over-long CatalogId must be refused with Glue's own InvalidInputException and fixed message, and the emulator answers an unmodelled ValidationException with no Message, or invents a message of its own.

Cause 1 of 6: DescribeEntity.
AWS: Smithy: DescribeEntity.CatalogId targets com.amazonaws.glue#CatalogIdString, @length min 1 max 255; refusal is HTTP 400 `__type` "InvalidInputException", `Message` = `CatalogId cannot exceed the size limit of 255 bytes` (entirely fixed text).
Emulator: HTTP 400 InvalidInputException but with an emulator-authored message of the form `Custom catalogId <accountId>:<value> not supported for the operation`, which embeds the request value AWS does not quote here.
Why: a client matching on the documented sentence (or a human reading it) is told the catalog is unsupported rather than that the field is too long.
Fix: the CatalogId validation in the DescribeEntity handler; the message is a constant, not a template.
Traces: glue-describe-entity-connection-name-and-catalog-id-length-edges#task#4.

Cause 2 of 6: GetColumnStatisticsForTable. Emulator: ValidationException, no `Message`. Expected InvalidInputException + `CatalogId cannot exceed the size limit of 255 bytes`. Traces: glue-get-column-statistics-for-table-name-length-edges#task#3.

Cause 3 of 6: GetDatabases. Same divergence. Traces: glue-get-databases-page-size-and-catalog-id-length-edges#task#4 (also #task#5, #task#6).

Cause 4 of 6: GetPartition. Same divergence. Traces: glue-get-partition-catalog-and-database-length-edges#task#3.

Cause 5 of 6: GetTableVersion. Same divergence. Traces: glue-get-table-version-name-length-edges#task#1.

Cause 6 of 6: GetTableVersions. Same divergence. Traces: glue-get-table-versions-name-length-edges#task#1.

Why (all): the Glue error code is the thing clients branch on, and ValidationException is not in these operations' modelled error set; the absent `Message` leaves the caller with nothing to report.
Fix: the shared CatalogId pre-check in the catalog read handlers / their validation layer.

## Evidence
Expected: HTTP 400 `{"__type": "InvalidInputException", "Message": "CatalogId cannot exceed the size limit of 255 bytes"}` - fixed text, no variable parts.
Actual: HTTP 400 `__type` "ValidationException" with `Message` missing (GetColumnStatisticsForTable, GetDatabases, GetPartition, GetTableVersion, GetTableVersions); for DescribeEntity, InvalidInputException with `Custom catalogId ... not supported for the operation`.
Smithy: com.amazonaws.glue#CatalogIdString @length {min 1, max 255}.

## Steps to Reproduce
Replay glue-describe-entity-connection-name-and-catalog-id-length-edges step task#4 plus the per-cause steps: issue each read with a CatalogId longer than 255 bytes and compare status, `__type` and `Message`.

## Resolution

The rule the recordings pin: a Data Catalog decides the SIZE it admits for the `CatalogId` it was
addressed by before it decides anything else about that id — ahead of the id's grammar, ahead of
which catalog the id would address, ahead of the catalog's own miss and ahead of the cross-account
authorization decision — and refuses an id whose qualified form is past that size with the
operation's modelled `InvalidInputException` carrying the catalog's own sentence naming the limit in
bytes, which interpolates nothing from the request. The size is measured in bytes over the qualified
id (the account whose Data Catalog holds the catalog, the separator, then the catalog's own path),
while the member's modelled `@length` is measured in characters over the value as the request spelled
it, so the two answer different values: a value past the modelled character count keeps the
centralized constraint walk's own refusal, which the recording confirms for this very fixture
(`glue-describe-entity-connection-name-and-catalog-id-length-edges#task#3`).

Cause 1 (`DescribeEntity`) is closed in the ORDER the two verdicts those reads word are stated in.
The reads of a connection's entities are served only for an account-level Data Catalog, so they
refuse an id naming a catalog held inside one; being no account number, an over-long id is such an id
by form, and that verdict was asked ahead of the shared pre-check that states the size one — so the
caller was told the catalog was unsupported rather than that the id is past the size the catalog
reads. Both verdicts now come from one place, size first
(`crate::state::account_catalog_id_refusal`), and `ListEntities` takes the same path, because it
resolves the same id the same way.

Causes 2 to 6 (`GetColumnStatisticsForTable`, `GetDatabases`, `GetPartition`, `GetTableVersion`,
`GetTableVersions`) were already answered by the shared pre-check in the tree this fix was written
against (`crate::state::catalog_refusal` states the size verdict ahead of the grammar verdict and the
catalog miss): all five replay clean. The one remaining difference in the `GetDatabases` fixture is
at an earlier step and on `glue|GetDatabases|2xx->2xx|$.DatabaseList[*]`, a cause this report does
not carry, closed in
`issues/things-that-now-work/20261217T130719Z-glue-read-paths-omit-recorded-response-fields-and.md`
as content of the recording account's own catalog that this store never created.

Pinned by `tests/all/catalog_id_size_limit.rs`: the entity reads over the id forms the rule
generalises over, the bound where those reads do read the id, the constraint envelope a value past
the modelled character count keeps, and the catalog-level listings (`GetDatabases`, `GetTables`,
`GetConnections`) stating the same sentence.
