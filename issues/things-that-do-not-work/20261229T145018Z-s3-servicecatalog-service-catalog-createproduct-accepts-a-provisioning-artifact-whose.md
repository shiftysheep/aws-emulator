Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__servicecatalog.create-product-from-missing-template-object-rejected
Issue-Key: s3__servicecatalog.create-product-from-missing-template-object-rejected|run#13|AssertionError|raise AssertionError("a product was created from a template object that does not exist")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2

# Service Catalog CreateProduct accepts a provisioning artifact whose S3 template object does not exist

> _Note: this issue was identified against the code base at commit `e6cf1d14cf56983e8e7fe83a4d5502d0ee8296e2`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProduct

## Description
Cause 1 of 1: CreateProduct does not resolve the provisioning artifact's LoadTemplateFromURL target in S3.
AWS: CreateProduct fetches the template named by ProvisioningArtifactParameters.Info.LoadTemplateFromURL and refuses with a 400 InvalidParametersException naming the unreachable template when the S3 object does not exist. Smithy: CreateProduct declares InvalidParametersException/LimitExceededException and carries ProvisioningArtifactParameters.Info; the fetch is recorded behavior only.
Emulator: the product and its provisioning artifact are created from a template object that was never written.
Why: a client gets a product whose artifact has no template; the failure only surfaces at provisioning time, and a typo'd template URL is never reported.
Fix: the CreateProduct handler's provisioning-artifact validation — resolve the template object in S3 state before the product is stored.
Traces: s3__servicecatalog.create-product-from-missing-template-object-rejected.

## Evidence
AssertionError: a product was created from a template object that does not exist. AWS answers a 400 InvalidParametersException naming the template URL.

## Steps to Reproduce
1. Create an S3 bucket but do not write the template key.
2. Call servicecatalog CreateProduct with ProvisioningArtifactParameters.Info.LoadTemplateFromURL pointing at that key.
3. Observe the product is created instead of refused.
