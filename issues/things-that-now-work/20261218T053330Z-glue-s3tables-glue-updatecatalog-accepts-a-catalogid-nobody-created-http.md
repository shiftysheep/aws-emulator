Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue__s3tables.update-catalog-unknown-catalog-id-rejected
Issue-Key: glue__s3tables.update-catalog-unknown-catalog-id-rejected|_error#18|AssertionError|raise AssertionError(f"expected the call to be rejected, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue com.amazonaws.s3tables#S3TableBuckets
Issue-Commit: 0fd31235404bb2997627684d0ce9754d2b271596

# glue UpdateCatalog accepts a CatalogId nobody created: HTTP 200 instead of 400 EntityNotFoundException 'Catalog not found.'

> _Note: this issue was identified against the code base at commit `0fd31235404bb2997627684d0ce9754d2b271596`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCatalog

## Description
One net-new root cause under the suite's 'glue__s3tables' heading.

Cause 1 of 1: UpdateCatalog against a CatalogId this account holds no catalog under is served as a success (HTTP 200, body {}) instead of being refused as a miss.
  AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): UpdateCatalog takes CatalogId (CatalogIdString, required, @length 1..255, @pattern) and CatalogInput (required) and models EntityNotFoundException — 'A specified entity does not exist' — errorKind client, httpError 400. The exact message is recorded behavior: the recording shows HTTP 400 with error code EntityNotFoundException and Error.Message exactly 'Catalog not found.' — the whole sentence is FIXED text for this error class and interpolates nothing from the request (it does not echo the id), which is the same text a GetCatalog of a never-created id answers with. The refusal is decided before anything is written, so the id still holds no catalog afterwards.
  Emulator: HTTP 200 with an empty JSON body for an UpdateCatalog whose CatalogId was never created in this account (CatalogInput carried only Description). No error code and no message are produced, although the handler's own miss branch and the message constant exist (`crate::state::messages::CATALOG_NOT_FOUND`), so the entity lookup is resolving an id nobody created. Hypothesis (neither the model nor the recording states this): the catalog key the lookup builds for an unknown name collides with a catalog that does exist in the account, so `catalog_definition_mut` answers Some where a read must miss — the behavior above is what the replay shows; this explanation is not established by it.
  Why: a client gets 'updated' for a catalog that does not exist. Code that uses UpdateCatalog's EntityNotFoundException to decide whether to create a catalog (create-or-update converge loops, CloudFormation-style drift checks, cleanup paths that tolerate a miss) takes the wrong branch and never creates it; a typo'd or stale CatalogId is reported as a successful write instead of a 400, so the error is discovered only much later, on a read that serves nothing.
  Fix: the UpdateCatalog handler's entity lookup and the catalog addressing it rests on — services/service-com-amazonaws-glue-awsglue/src/ops/update_catalog.rs (the `store.catalog_definition_mut(&reference)` step) and the catalog-key resolution behind it in services/service-com-amazonaws-glue-awsglue/src/state.rs (`catalog_definition_mut`, keyed by `child_catalog_id` over the folded catalog name) — an id this account registered no catalog under must resolve to None and refuse with EntityNotFoundException / 'Catalog not found.', exactly as GetCatalog and DeleteCatalog of the same id do, with nothing written.
  Related, NOT bundled here: this same check's positive control then asserts that the identical call against a real s3tables-federated catalog is refused with InvalidInputException / 'Update on FederateCatalog is not allowed.' — that is the separate cause filed in this same sweep under service 'glue' ('glue UpdateCatalog reads the federated-catalog refusal off the request instead of the stored catalog', check glue.catalog-update-rejects-federated-catalog-and-unknown-id). Both must be closed for this check to pass; it is counted once, there, and not as a second cause of this issue.
  Traces: failing check glue__s3tables.update-catalog-unknown-catalog-id-rejected. Code citations: services/service-com-amazonaws-glue-awsglue/src/ops/update_catalog.rs lines 241-249 (the miss branch) and services/service-com-amazonaws-glue-awsglue/src/state.rs lines 2403-2417 (`catalog_definition_mut`).

## Evidence
Behavioral suite simparity-behavioral-aws-v1 (744/1018 passed). Check glue__s3tables.update-catalog-unknown-catalog-id-rejected, verdict: mismatch, listed under service heading 'glue__s3tables'; neither ALREADY FILED nor OWNED by an open issue.

Expected (AWS, as the check asserts from the recording): UpdateCatalog(CatalogId=<id never created>, CatalogInput={'Description': ...}) -> HTTP 400, Error.Code 'EntityNotFoundException', Error.Message exactly 'Catalog not found.'; and a following GetCatalog(CatalogId=<same id>) -> the same 400 / 'Catalog not found.', proving nothing was created under it.

Actual (emulator): HTTP 200 with an empty body — the harness reports
  AssertionError: expected the call to be rejected, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}}
(content-length 2 is the '{}' of UpdateCatalogResponse.) The run stops at that first assertion, so the later assertions of the same check (GetCatalog of the missing id, and the federated positive control) were never reached.

Model evidence: UpdateCatalog errors include EntityNotFoundException ('A specified entity does not exist', client, httpError 400); GetCatalog models the same error, and the emulator already answers it for a read of a missing catalog, so the two paths disagree on the same id.

## Steps to Reproduce
1. git clone the repo and let the behavioral suite build and boot the emulator.
2. Run check glue__s3tables.update-catalog-unknown-catalog-id-rejected, or by hand against the emulator:
   a. s3tables.CreateTableBucket(name=<unique>) -> arn.
   b. glue.CreateCatalog(Name=<unique-catalog>, CatalogInput={'Description': 'a catalog created for this check', 'FederatedCatalog': {'ConnectionName': 'aws:s3tables', 'Identifier': <arn>}}).
   c. glue.UpdateCatalog(CatalogId=<a different, never-created id, e.g. <unique-catalog>-missing>, CatalogInput={'Description': 'a description nobody should ever see applied'}).
3. Observe HTTP 200 with body {} where AWS answers HTTP 400 with Error.Code EntityNotFoundException and Error.Message 'Catalog not found.'.
4. glue.GetCatalog(CatalogId=<that never-created id>) — AWS answers the same 400 / 'Catalog not found.', confirming the update created nothing.
5. Re-replay glue__s3tables.update-catalog-unknown-catalog-id-rejected to confirm the fix (it also needs the federated-refusal cause filed under service 'glue' in this sweep).
