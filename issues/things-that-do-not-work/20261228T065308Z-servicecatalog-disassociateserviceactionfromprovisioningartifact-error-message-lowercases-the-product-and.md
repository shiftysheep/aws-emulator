Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-service-action-artifact-association
Issue-Step: task#13
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-service-action-artifact-association
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|DisassociateServiceActionFromProvisioningArtifact|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 8b01aa5a4e258ebb7d092bce44a59139edd1014e

# servicecatalog: DisassociateServiceActionFromProvisioningArtifact error message lowercases the Product and ProvisioningArtifact labels

> _Note: this issue was identified against the code base at commit `8b01aa5a4e258ebb7d092bce44a59139edd1014e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisassociateServiceActionFromProvisioningArtifact

## Description
Cause 1 of 1: AWS Service Catalog's DisassociateServiceActionFromProvisioningArtifact rejects a disassociation of a service action that is not associated with the given product/provisioning-artifact pair with HTTP 400 and a message whose fixed text capitalises the resource labels as 'Product' and 'ProvisioningArtifact'. The emulator serves the same status and error type but writes those two labels in lower/camel case ('product', 'provisioningArtifact'), so the message text diverges from AWS.

AWS: Smithy (com-amazonaws-servicecatalog-aws242servicecatalogservice): DisassociateServiceActionFromProvisioningArtifact takes required ProductId, ProvisioningArtifactId and ServiceActionId (all target Id, @length 1..100, pattern ^[a-zA-Z0-9_\-]*$) and models errors InvalidParametersException and ResourceNotFoundException, both HTTP 400. The model does not state the message text, so this is recorded behavior only: the recording shows HTTP 400 with message 'Service action <serviceActionId> is not associated with Product <productId> and ProvisioningArtifact <provisioningArtifactId>'. Fixed text: 'Service action ', ' is not associated with Product ', ' and ProvisioningArtifact ' — note the capital 'P' in 'Product' and the capitalised 'ProvisioningArtifact'. Variable parts: the three ids, taken verbatim from the request (in the recording act-hay7zyadcw5xr / prod-wdpeovajetgou / pa-rvsemhlntkbh7 — example values only, not part of the requirement).

Emulator: returns HTTP 400 with $.Message = 'Service action <serviceActionId> is not associated with product <productId> and provisioningArtifact <provisioningArtifactId>' — the same template but with the resource labels rendered 'product' and 'provisioningArtifact'. Status and error type match; only the message's fixed text diverges.

Why: clients and test suites that assert on the Service Catalog error text (log scrapers, retry/branching logic keyed on the message, recorded-response comparisons) see a message that does not match what AWS emits, so a disassociation of an unassociated action is reported with non-AWS wording and string-matching consumers fail against the emulator while passing against AWS.

Fix: belongs in the servicecatalog DisassociateServiceActionFromProvisioningArtifact handler's error construction — the not-associated branch that formats the ResourceNotFoundException/InvalidParametersException message must emit the labels 'Product' and 'ProvisioningArtifact' capitalised exactly as AWS does, with the three ids interpolated from the request.

Related open issues cover other Service Catalog gaps but not this one: 20261029T191224Z-servicecatalog-service-catalog-portfolio-and-product-operations-diverge-from.md (portfolio/product error messages and validation), 20261225T060128Z-cloudformation-servicecatalog-listlaunchpaths-ids-use-the-lpv2-prefix.md (DescribeServiceAction / failed service action) and 20261218T051945Z-servicecatalog-describerecord-omits-the-ssm-automation-s-runbook.md (DescribeRecord outputs). None of them carries this step's replay key.

Traces: servicecatalog-service-action-artifact-association#task#13.

## Evidence
Replay of fixture servicecatalog-service-action-artifact-association, step task#13 (DisassociateServiceActionFromProvisioningArtifact), verdict=mismatch, expected_status=400, actual_status=400.

$.Message value_mismatch:
  expected: 'Service action act-hay7zyadcw5xr is not associated with Product prod-wdpeovajetgou and ProvisioningArtifact pa-rvsemhlntkbh7'
  actual:   'Service action act-hay7zyadcw5xr is not associated with product prod-wdpeovajetgou and provisioningArtifact pa-rvsemhlntkbh7'

The ids are request values; the divergence is in the fixed text 'Product' -> 'product' and 'ProvisioningArtifact' -> 'provisioningArtifact'. HTTP status and error type agree.

## Steps to Reproduce
1. Create a Service Catalog product with a provisioning artifact, and create a self-service action (CreateServiceAction).
2. Do NOT associate the service action with that product/provisioning-artifact pair (or associate and then disassociate it once).
3. Call DisassociateServiceActionFromProvisioningArtifact with that ProductId, ProvisioningArtifactId and ServiceActionId.
4. Observe HTTP 400; compare $.Message against AWS's wording — the emulator lowercases the 'Product' and 'ProvisioningArtifact' labels.

Equivalently: replay fixture servicecatalog-service-action-artifact-association and inspect step task#13.
