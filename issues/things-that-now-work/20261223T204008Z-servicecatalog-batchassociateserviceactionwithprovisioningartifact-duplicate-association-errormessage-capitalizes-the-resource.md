Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-service-action-batch-association
Issue-Step: task#13
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-service-action-batch-association
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|BatchAssociateServiceActionWithProvisioningArtifact|2xx->2xx|$.FailedServiceActionAssociations[*].ErrorMessage
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 8e47193be8f5f5238e84a329128b67a052192d6e

# servicecatalog: BatchAssociateServiceActionWithProvisioningArtifact duplicate-association ErrorMessage capitalizes the resource nouns

> _Note: this issue was identified against the code base at commit `8e47193be8f5f5238e84a329128b67a052192d6e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchAssociateServiceActionWithProvisioningArtifact

## Description
Cause 1 of 1: the per-association failure text returned for an already-existing service-action/provisioning-artifact association is worded with capitalized resource nouns instead of AWS's lower-camel wording (fixture servicecatalog-service-action-batch-association, step task#13).

AWS: BatchAssociateServiceActionWithProvisioningArtifact does not fail the whole call when one requested association already exists; it returns HTTP 200 with that pair reported in FailedServiceActionAssociations. Smithy: BatchAssociateServiceActionWithProvisioningArtifact output FailedServiceActionAssociations -> FailedServiceActionAssociation{ServiceActionId, ProductId, ProvisioningArtifactId, ErrorCode: ServiceActionAssociationErrorCode (DUPLICATE_RESOURCE|INTERNAL_FAILURE|LIMIT_EXCEEDED|RESOURCE_NOT_FOUND|THROTTLING|INVALID_PARAMETER), ErrorMessage: ServiceActionAssociationErrorMessage @length 1..1024, doc "A text description of the error"}. The model does not pin the message text, so the message itself is recorded behavior only: the recording shows AWS using the template "Service action <serviceActionId> is already associated with product <productId> and provisioningArtifact <provisioningArtifactId>". Fixed text: "Service action ", " is already associated with product ", " and provisioningArtifact " — note the lower-case 'product' and the lower-camel 'provisioningArtifact'. Variable parts: the three identifiers, taken verbatim from the request's ServiceActionAssociation entry (in the recorded run they were act-hay7zyadcw5xr, prod-wdpeovajetgou and pa-rvsemhlntkbh7, which fill the template and are not part of it).

Emulator: status and the rest of the structure match (200, DUPLICATE_RESOURCE entry present with the right ids), but the emulator emits the nouns title-cased: "Service action <serviceActionId> is already associated with Product <productId> and ProvisioningArtifact <provisioningArtifactId>" — i.e. "Product" for "product" and "ProvisioningArtifact" for "provisioningArtifact". Replay detail: $.FailedServiceActionAssociations[0].ErrorMessage value_mismatch.

Why: ErrorMessage is the only human-readable explanation of a partial batch failure, so it is surfaced directly in CLI/console output and is commonly matched by test suites and automation that classify why an association was skipped. A client asserting on, or log-scraping, AWS's wording sees a non-matching string and either reports a spurious failure or fails to recognise a duplicate association, even though the ErrorCode is right. Hypothesis: the emulator formats the message from its internal Rust type/field names (Product, ProvisioningArtifact) rather than from AWS's wire wording.

Fix: the BatchAssociateServiceActionWithProvisioningArtifact handler in the servicecatalog service crate, where the duplicate-association FailedServiceActionAssociation entry is constructed — the message template string used for ErrorCode DUPLICATE_RESOURCE. Only the literal nouns change; the interpolated ids already come from the request. The same template should be used for any sibling path that reports an existing service-action association (e.g. BatchDisassociate...'s RESOURCE_NOT_FOUND counterpart keeps its own wording).

Traces: servicecatalog-service-action-batch-association#task#13 (BatchAssociateServiceActionWithProvisioningArtifact, expected 200 / actual 200, $.FailedServiceActionAssociations[0].ErrorMessage).

## Evidence
Fixture servicecatalog-service-action-batch-association, step task#13, operation BatchAssociateServiceActionWithProvisioningArtifact. Expected status 400? no — expected 200, actual 200; the structure matches but one string diverges.

Expected (AWS recording) $.FailedServiceActionAssociations[0].ErrorMessage:
  "Service action act-hay7zyadcw5xr is already associated with product prod-wdpeovajetgou and provisioningArtifact pa-rvsemhlntkbh7"

Actual (emulator):
  "Service action act-hay7zyadcw5xr is already associated with Product prod-wdpeovajetgou and ProvisioningArtifact pa-rvsemhlntkbh7"

Difference: fixed text "product"/"provisioningArtifact" rendered as "Product"/"ProvisioningArtifact". The three identifiers are request-derived values, not part of the required text. Replay divergence_key: service=servicecatalog|BatchAssociateServiceActionWithProvisioningArtifact|status=200->200|keys=$.FailedServiceActionAssociations[0].ErrorMessage. Smithy citation: FailedServiceActionAssociation.ErrorMessage -> ServiceActionAssociationErrorMessage @length 1..1024; ErrorCode -> ServiceActionAssociationErrorCode includes DUPLICATE_RESOURCE.

Not covered by any open issue: the open servicecatalog issues cover portfolio/product operations (20261029T191224Z-...), DescribeRecord SSM runbook outputs (20261218T051945Z-...) and provisioned-product record flows (20261222T012022Z-...); none names BatchAssociateServiceActionWithProvisioningArtifact or carries this replay key.

## Steps to Reproduce
1. Clone the repo and boot the emulator from the checkout.
2. CreateServiceAction (act-...), CreateProduct with a provisioning artifact (prod-..., pa-...).
3. Call BatchAssociateServiceActionWithProvisioningArtifact with that {ServiceActionId, ProductId, ProvisioningArtifactId} triple so the association is created.
4. Call BatchAssociateServiceActionWithProvisioningArtifact again with the SAME triple.
5. Observe the 200 response's FailedServiceActionAssociations[0]: ErrorCode is DUPLICATE_RESOURCE and ErrorMessage reads "... is already associated with Product <productId> and ProvisioningArtifact <provisioningArtifactId>", where AWS returns "... is already associated with product <productId> and provisioningArtifact <provisioningArtifactId>".
6. Equivalent: replay fixture servicecatalog-service-action-batch-association and inspect step task#13.
