Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-import-stack-as-provisioned-product
Issue-Step: task#8
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-import-stack-as-provisioned-product servicecatalog-provisioned-product-plan-execute
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|ImportAsProvisionedProduct|4xx->4xx|$.Message
Issue-Key: servicecatalog|DescribeRecord|2xx->2xx|$.RecordDetail.RecordType
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 339e3dd634e8b6e3b926f334c549e57195d50d1f

# servicecatalog provisioned-product record flows diverge from AWS: import refusal message and plan-execute RecordType

> _Note: this issue was identified against the code base at commit `339e3dd634e8b6e3b926f334c549e57195d50d1f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ImportAsProvisionedProduct

## Description
Two independent defects in the Service Catalog provisioned-product record path: the refusal emitted when a CloudFormation stack is imported twice, and the RecordType stamped on the record produced by executing a provisioned-product plan. Both are in servicecatalog and both are net-new (no cluster reported stub_path or owned_by). THERE ARE 2 CAUSES; both must be fixed before this issue is closed.

Cause 1 of 2: ImportAsProvisionedProduct re-import refusal uses the wrong message text (fixture servicecatalog-import-stack-as-provisioned-product, step task#8).
AWS: Smithy: ImportAsProvisionedProduct errors = DuplicateResourceException | InvalidParametersException | InvalidStateException | ResourceNotFoundException, all httpError 400. Recorded behavior: importing a stack whose physical id is already under Service Catalog management is refused with HTTP 400 and the message "Resource with physical id <physicalId> has already been associated with Service Catalog." The fixed text is "Resource with physical id " ... " has already been associated with Service Catalog."; the only variable part is the PhysicalId taken verbatim from the request (in the recording a CloudFormation stack ARN). AWS does NOT name the owning provisioned product in this message.
Emulator: answers the same HTTP 400 but with the message "Resource with physical id <physicalId> has already been associated with provisioned product <pp-id>." — i.e. the trailing fixed text is replaced by "provisioned product " plus the emulator's own provisioned-product id from state (pp-hay7zyadcw5xr in the recording; the id itself is a per-run value and is not the requirement — the wording is).
Why: a client that matches on the documented refusal text (or surfaces it to an operator) sees a message AWS never emits, and the emulator additionally leaks an internal provisioned-product id into an error AWS keeps generic. Retry/idempotency logic keyed on the "already been associated with Service Catalog" phrase does not fire.
Fix: the message template in the ImportAsProvisionedProduct handler's duplicate-physical-id check (the validation branch that detects an already-managed physical id), not the status or error shape — both of those already match.

Cause 2 of 2: DescribeRecord reports RecordType PROVISION_PRODUCT for the record created by ExecuteProvisionedProductPlan on an existing provisioned product (fixture servicecatalog-provisioned-product-plan-execute, step task#12).
AWS: Smithy: RecordDetail.RecordType is documented with the values PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT, TERMINATE_PROVISIONED_PRODUCT; ExecuteProvisionedProductPlan returns a RecordDetail. Recorded behavior: executing a plan whose PlanType updates an already-provisioned product yields a record whose RecordDetail.RecordType is "UPDATE_PROVISIONED_PRODUCT", and DescribeRecord on that record id returns HTTP 200 with that value.
Emulator: returns HTTP 200 but RecordDetail.RecordType = "PROVISION_PRODUCT" — it stamps every record it creates with the provision record type regardless of whether the plan/operation updated an existing provisioned product.
Why: RecordType is the field a client uses to tell a provision from an update when it polls or lists records; with it wrong, change-tracking, audit and "was this an update?" branching all mis-classify the operation, and a client waiting for an UPDATE_PROVISIONED_PRODUCT record never sees one.
Fix: the record-creation path for plan execution / provisioned-product update in the ExecuteProvisionedProductPlan handler and the record state it writes, so RecordType is derived from the operation kind (update of an existing provisioned product -> UPDATE_PROVISIONED_PRODUCT) rather than hard-coded; DescribeRecord then serves it back unchanged.

Related but NOT covering these: open issue 20261029T191224Z-servicecatalog-service-catalog-portfolio-and-product-operations-diverge-from.md (portfolio/product operations) and 20261218T051945Z-servicecatalog-describerecord-omits-the-ssm-automation-s-runbook.md (DescribeRecord RecordOutputs for service-action execution) own other clusters of this replay; neither carries the replay key for either cause above.

## Evidence
Replay of trace set simparity-wire-aws-v1 (27 fixtures, 435 steps, 407 passed).

Cause 1 — fixture servicecatalog-import-stack-as-provisioned-product, step task#8, operation ImportAsProvisionedProduct, verdict mismatch, expected status 400 / actual status 400:
  $.Message: value_mismatch
    expected: 'Resource with physical id arn:aws:cloudformation:us-west-2:000000000000:stack/sim2real-probe-sc-imp-3ce20f1f/687a6b20-6407-4ee1-affc-fc3078040bd1 has already been associated with Service Catalog.'
    actual:   'Resource with physical id arn:aws:cloudformation:us-west-2:000000000000:stack/sim2real-probe-sc-imp-3ce20f1f/687a6b20-6407-4ee1-affc-fc3078040bd1 has already been associated with provisioned product pp-hay7zyadcw5xr.'
  (The stack ARN and pp-id are per-run values; the divergence is the fixed trailing text.)

Cause 2 — fixture servicecatalog-provisioned-product-plan-execute, step task#12, operation DescribeRecord, verdict mismatch, expected status 200 / actual status 200:
  $.RecordDetail.RecordType: value_mismatch (expected 'UPDATE_PROVISIONED_PRODUCT', got 'PROVISION_PRODUCT')

Model evidence: smithy_query operation=ImportAsProvisionedProduct (errors DuplicateResourceException/InvalidParametersException/InvalidStateException/ResourceNotFoundException, httpError 400) and doc shape=RecordDetail member=RecordType (enumerates PROVISION_PRODUCT, UPDATE_PROVISIONED_PRODUCT, TERMINATE_PROVISIONED_PRODUCT).

## Steps to Reproduce
Cause 1:
1. Create a portfolio and a product with a CloudFormation-template provisioning artifact; create a CloudFormation stack from that template.
2. Call ImportAsProvisionedProduct with ProductId/ProvisioningArtifactId, a fresh ProvisionedProductName, PhysicalId = the stack ARN and an IdempotencyToken. It succeeds.
3. Call ImportAsProvisionedProduct again with the SAME PhysicalId (new name/token).
4. Observe HTTP 400; the Message reads "... has already been associated with provisioned product pp-XXXX." instead of AWS's "... has already been associated with Service Catalog.".
Replay: fixture servicecatalog-import-stack-as-provisioned-product, step task#8.

Cause 2:
1. Provision a product (ProvisionProduct) and wait for the provisioned product to become AVAILABLE.
2. CreateProvisionedProductPlan against that existing provisioned product, wait for the plan, then ExecuteProvisionedProductPlan.
3. Call DescribeRecord with the RecordId returned by ExecuteProvisionedProductPlan.
4. Observe RecordDetail.RecordType == "PROVISION_PRODUCT" where AWS reports "UPDATE_PROVISIONED_PRODUCT".
Replay: fixture servicecatalog-provisioned-product-plan-execute, step task#12.
