Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: glue.catalog-update-rejects-federated-catalog-and-unknown-id
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue.catalog-update-rejects-federated-catalog-and-unknown-id|_error#9|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 0fd31235404bb2997627684d0ce9754d2b271596

# glue UpdateCatalog reads the federated-catalog refusal off the request instead of the stored catalog, so an s3tables-federated catalog is updated with HTTP 200

> _Note: this issue was identified against the code base at commit `0fd31235404bb2997627684d0ce9754d2b271596`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateCatalog

## Description
One net-new root cause in service 'glue'.

Cause 1 of 1: UpdateCatalog on a catalog that is FEDERATED in the store is accepted (HTTP 200, empty body) whenever the request's CatalogInput does not itself restate FederatedCatalog, and the stated properties are written.
  AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): UpdateCatalog takes CatalogId (CatalogIdString, required, @length 1..255) and CatalogInput (required), returns UpdateCatalogResponse (no members => 200 with body {}), and models InvalidInputException (errorKind client, httpError 400) among its errors. The model does not state the federation rule in prose, so for the rule itself this is recorded behavior only: the recording shows that a catalog created with CatalogInput.FederatedCatalog = {ConnectionName: 'aws:s3tables', Identifier: <table-bucket ARN>} refuses EVERY UpdateCatalog against it — including one whose CatalogInput carries only Description and no FederatedCatalog at all — with HTTP 400, error code InvalidInputException and the message 'Update on FederateCatalog is not allowed.'. That whole sentence is FIXED text for this error class, spelled exactly as AWS spells it (including AWS's own 'FederateCatalog'); it interpolates nothing from the request or from state. The refusal is a property of the catalog the id ADDRESSES (its stored federation), not of the members the request restates, and it leaves the stored catalog untouched: a following GetCatalog still reports the Description the create wrote.
  Emulator: the handler decides that verdict from the REQUEST — `if input.catalog_input.federated_catalog.is_some()` (services/service-com-amazonaws-glue-awsglue/src/ops/update_catalog.rs, see Traces) — so an UpdateCatalog that states only Description against the same s3tables-federated catalog never reaches the refusal: it answers HTTP 200 with body {} and applies the input to the stored definition.
  Why: a client is told a write AWS refuses succeeded, and the catalog's description/parameters/property map diverge from what the real Data Catalog holds for a federated catalog. Converge loops (CloudFormation/Terraform-style) silently drift: on AWS they must surface InvalidInputException and stop, on the emulator they report success and continue; code that catches InvalidInputException to fall back to recreating the federation never runs, and a read-back of the catalog differs between the two.
  Note on an existing open issue: 20261215T021730Z-glue-updatecatalog-blanket-refuses-federated-catalogs-so-description.md (open) reports the OPPOSITE direction from a wire fixture — a blanket refusal of federated updates where its recording shows AWS accepting one — and does not cover this check. Do not close this one by re-reverting that fix: the two agree only if the verdict is read off the RESOLVED catalog's federation (the 'aws:s3tables' federation refuses every update) rather than off whether the request restates FederatedCatalog. Reconcile both recordings on the stored catalog, not on the input.
  Fix: the UpdateCatalog handler's federation verdict (its validation step, before the state write) in services/service-com-amazonaws-glue-awsglue/src/ops/update_catalog.rs — resolve the catalog first and decide the refusal from the STORED definition's federation, so the refusal holds for a CatalogInput that restates nothing of the federation, and nothing is written when it fires.
  Traces: failing check glue.catalog-update-rejects-federated-catalog-and-unknown-id. Handler citations: services/service-com-amazonaws-glue-awsglue/src/ops/update_catalog.rs lines 288-298 (the input-keyed federation branch) and line 304 (`definition.apply_input`), with the message constant `crate::state::messages::UPDATE_FEDERATED_CATALOG_NOT_ALLOWED`.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 (744/1018 passed). Check glue.catalog-update-rejects-federated-catalog-and-unknown-id, verdict: mismatch, listed under service heading 'glue'; neither ALREADY FILED nor OWNED by an open issue.

Expected (AWS, as the check asserts from the recording): UpdateCatalog(CatalogId=<catalog created with FederatedCatalog ConnectionName 'aws:s3tables'>, CatalogInput={'Description': 'rejected description'}) is refused with HTTP 400, Error.Code 'InvalidInputException', Error.Message exactly 'Update on FederateCatalog is not allowed.', and the catalog's Description is left at the value the create wrote.

Actual (emulator): HTTP 200 with an empty JSON body — the harness reports
  AssertionError: expected the call to be refused, but it succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', 'content-length': '2', ...}}}
(content-length 2 is the '{}' of UpdateCatalogResponse). No error code, no message, and the handler applied CatalogInput to the stored definition.

Model evidence: UpdateCatalog input {CatalogId required, CatalogInput required}; output UpdateCatalogResponse has no members; errors include InvalidInputException (400), EntityNotFoundException (400), AccessDeniedException (400), ConcurrentModificationException (400), FederationSourceException (400), GlueEncryptionException (400), OperationTimeoutException (400), InternalServiceException (500).

## Steps to Reproduce
1. git clone the repo and let the behavioral suite build and boot the emulator.
2. Run check glue.catalog-update-rejects-federated-catalog-and-unknown-id, or by hand against the emulator:
   a. s3tables.CreateTableBucket(name=<unique>) -> note the returned arn.
   b. glue.CreateCatalog(Name=<unique-catalog>, CatalogInput={'Description': 'original description', 'FederatedCatalog': {'ConnectionName': 'aws:s3tables', 'Identifier': <arn>}}).
   c. glue.UpdateCatalog(CatalogId=<unique-catalog>, CatalogInput={'Description': 'rejected description'}) — note: the input carries NO FederatedCatalog.
3. Observe HTTP 200 with body {} where AWS answers HTTP 400 InvalidInputException with Message 'Update on FederateCatalog is not allowed.'.
4. glue.GetCatalog(CatalogId=<unique-catalog>) — observe Catalog.Description is now 'rejected description' where AWS still reports 'original description'.
5. Re-replay glue.catalog-update-rejects-federated-catalog-and-unknown-id to confirm the fix.
