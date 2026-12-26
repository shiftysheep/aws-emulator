Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: servicecatalog.execute-plan-again-rejected-after-plan-executed servicecatalog.execute-plan-already-executed-rejected
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog.execute-plan-again-rejected-after-plan-executed|run#47|AssertionError|assert (first["RecordId"], "PROVISION_PRODUCT") in before, (
Issue-Key: servicecatalog.execute-plan-already-executed-rejected|_wait#19|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: b87b830881de04df88125e30b77aad9a69296323

# servicecatalog: the record a plan execution opens is absent from ListRecordHistory as PROVISION_PRODUCT (listed as UPDATE_PROVISIONED_PRODUCT)

> _Note: this issue was identified against the code base at commit `b87b830881de04df88125e30b77aad9a69296323`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListRecordHistory

## Description
Cause 1 of 1: ExecuteProvisionedProductPlan's record never appears in the provisioned product's record history with RecordType PROVISION_PRODUCT. Failing check ids: servicecatalog.execute-plan-again-rejected-after-plan-executed, servicecatalog.execute-plan-already-executed-rejected.

AWS: ExecuteProvisionedProductPlan returns a RecordDetail whose RecordId identifies the provisioning record the execution opened; Smithy (ExecuteProvisionedProductPlan -> output RecordDetail) documents RecordDetail.RecordType as one of PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT, TERMINATE_PROVISIONED_PRODUCT. Executing a CLOUDFORMATION plan provisions the product for the first time, so that record is a PROVISION_PRODUCT record (this is what the operation itself reports on the emulator too). ListRecordHistory (paginated over RecordDetails, filtered with SearchFilter {Key: 'provisionedproduct', Value: <pp id>}) returns the records of that provisioned product, and the record just returned by ExecuteProvisionedProductPlan is among them, carrying the SAME RecordId and the SAME RecordType the execution reported. Recorded behavior only for the exact set ordering; the identity of RecordId/RecordType between the execution reply and the history entry is what both checks assert.

Emulator: ExecuteProvisionedProductPlan answers a RecordDetail with RecordType 'PROVISION_PRODUCT' for the plan's ProvisionProductId (that assertion passes), the plan reaches EXECUTE_SUCCESS and the provisioned product reaches AVAILABLE — but ListRecordHistory for that provisioned product returns a history that does NOT contain the execution's RecordId with type PROVISION_PRODUCT. In servicecatalog.execute-plan-again-rejected-after-plan-executed the history read back is exactly one row typed UPDATE_PROVISIONED_PRODUCT (AssertionError: "the product's record history [('rec-<13>', 'UPDATE_PROVISIONED_PRODUCT')] lacks the execution's own record"), i.e. the plan's provisioning record is either stored under the wrong RecordType or replaced by an update record, so no PROVISION_PRODUCT row for that product exists. servicecatalog.execute-plan-already-executed-rejected polls _provision_records() (ListRecordHistory, keeping only RecordType == 'PROVISION_PRODUCT') for the execution's RecordId for 60s and never sees it — reported as 'Check timed out after 60.0s' on that same 60s wait; it is the same missing PROVISION_PRODUCT history row.

Why: a client that provisions through a plan and then reconciles or audits via ListRecordHistory cannot find the record the execution handed it. Any code that looks up the provisioning record by id in the history (to poll its status, to prove the product was provisioned once, or to assert a refused second execution opened no new record) either loops forever or concludes the product was updated rather than provisioned. It also makes the record type reported by ExecuteProvisionedProductPlan and the one reported by ListRecordHistory/DescribeRecord mutually inconsistent for the same RecordId, which no AWS client expects.

Fix: the ExecuteProvisionedProductPlan handler and the record store it writes to — the record the plan execution opens must be persisted with the same RecordId and RecordType ('PROVISION_PRODUCT' for a plan that first provisions the product) that the operation returns, and must be indexed against the plan's ProvisionProductId so ListRecordHistory's provisionedproduct SearchFilter returns it. Do not re-type it as UPDATE_PROVISIONED_PRODUCT on completion.

Note: open issue 20261218T051945Z-servicecatalog-describerecord-omits-the-ssm-automation-s-runbook.md concerns DescribeRecord outputs for a self-service action and does not cover this; no open issue carries these two check ids.

Traces: servicecatalog.execute-plan-again-rejected-after-plan-executed (mismatch, assertion at the record-history read after EXECUTE_SUCCESS), servicecatalog.execute-plan-already-executed-rejected (mismatch, 60s timeout on the same history poll).

## Evidence
Expected (AWS): after ExecuteProvisionedProductPlan returns RecordDetail{RecordId: 'rec-<13 lowercase alnum>', RecordType: 'PROVISION_PRODUCT', ProvisionedProductId: <pp-id>} and the plan settles at EXECUTE_SUCCESS, ListRecordHistory(SearchFilter={Key:'provisionedproduct', Value:<pp-id>}) includes a RecordDetails entry with that same RecordId and RecordType 'PROVISION_PRODUCT'. (RecordId/pp-id values are per-run; the requirement is the identity between the two responses and the type being PROVISION_PRODUCT.)

Actual (emulator): ListRecordHistory for that provisioned product returns a single entry typed 'UPDATE_PROVISIONED_PRODUCT' and no entry with the execution's RecordId —
  AssertionError: the product's record history [('rec-nhz75i3mbltez', 'UPDATE_PROVISIONED_PRODUCT')] lacks the execution's own record
(the rec- id shown is this run's value, not part of the requirement). The second check, which filters ListRecordHistory to RecordType == 'PROVISION_PRODUCT' and waits 60s for the execution's RecordId to appear, never sees it and is reported as 'Check timed out after 60.0s'. Both runs reached EXECUTE_SUCCESS / AVAILABLE first, so the provisioning itself succeeded; only the history row diverges.

## Steps to Reproduce
1. Create an S3-hosted CloudFormation template and a CLOUD_FORMATION_TEMPLATE product + provisioning artifact; create a portfolio, associate the product, associate a principal, and read the launch path id from ListLaunchPaths.
2. CreateProvisionedProductPlan(PlanType='CLOUDFORMATION', ProductId, ProvisioningArtifactId, PathId, ProvisionedProductName, IdempotencyToken) and wait for DescribeProvisionedProductPlan to report Status 'CREATE_SUCCESS'. Note PlanId and ProvisionProductId (pp-...).
3. ExecuteProvisionedProductPlan(PlanId, IdempotencyToken) and record the returned RecordDetail.RecordId and RecordDetail.RecordType (observed: 'PROVISION_PRODUCT').
4. Wait until DescribeProvisionedProduct(Id=<pp>) reports AVAILABLE and DescribeProvisionedProductPlan reports EXECUTE_SUCCESS.
5. Call ListRecordHistory(SearchFilter={'Key':'provisionedproduct','Value':<pp>}) (paging on NextPageToken) and look for (RecordId from step 3, 'PROVISION_PRODUCT').
   Observed: the returned RecordDetails contain no such entry — one entry typed 'UPDATE_PROVISIONED_PRODUCT' is returned instead. Polling for the PROVISION_PRODUCT row (as servicecatalog.execute-plan-already-executed-rejected does) never succeeds.
