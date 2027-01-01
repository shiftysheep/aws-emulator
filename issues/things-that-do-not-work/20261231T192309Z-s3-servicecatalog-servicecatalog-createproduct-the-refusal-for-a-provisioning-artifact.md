Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: s3__servicecatalog.create-product-from-missing-template-object-rejected
Issue-Key: s3__servicecatalog.create-product-from-missing-template-object-rejected|run#14|AssertionError|assert got == ("InvalidParametersException",
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.s3#AmazonS3 com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 4bcfaf5f72b85aef249e9888fb3100a380edb7dd

# servicecatalog CreateProduct: the refusal for a provisioning artifact whose S3 template object cannot be read is worded by the emulator instead of AWS's "Invalid templateBody. Please make sure that your template is valid"

> _Note: this issue was identified against the code base at commit `4bcfaf5f72b85aef249e9888fb3100a380edb7dd`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProduct

## Description
Cause 1 of 1: CreateProduct now DOES refuse a provisioning artifact whose LoadTemplateFromURL target does not exist in S3 (the behavior filed as 20261229T145018Z-s3-servicecatalog-service-catalog-createproduct-accepts-a-provisioning-artifact-whose.md, marked fixed), but the refusal carries an emulator-authored message instead of AWS's sentence, so the client sees a message AWS never emits. Failing check id: s3__servicecatalog.create-product-from-missing-template-object-rejected.

AWS: Smithy (com.amazonaws.servicecatalog#AWS242ServiceCatalogService) declares CreateProduct with errors InvalidParametersException (client, HTTP 400), LimitExceededException and TagOptionNotMigratedException, and carries the artifact body in ProvisioningArtifactParameters -> ProvisioningArtifactProperties$Info (whose LoadTemplateFromURL entry names the template object). When the named S3 object cannot be read, AWS refuses with HTTP 400 InvalidParametersException and the message `Invalid templateBody. Please make sure that your template is valid` — recorded behavior only for the message text, and that text is FIXED in full: it contains no request value at all, no bucket, no key and no URL.

Emulator: the call is refused with InvalidParametersException (code and status correct) but with the message `The provisioning artifact names a CloudFormation template that could not be read: https://<bucket>.s3.<region>.amazonaws.com/<key>` — an emulator-authored sentence that additionally interpolates the request's template URL (the bucket, Region and key shown in the replay are per-run values; the defect is the sentence itself, not those values).

Why: a client that branches on, logs or asserts the refusal sentence — and every SDK/CLI user reading it — gets text AWS never produces. Message matching for this refusal class fails, and the interpolated URL makes the message request-dependent where AWS's is constant.

Fix: the CreateProduct handler's provisioning-artifact validation in the servicecatalog service — the InvalidParametersException it raises when the LoadTemplateFromURL object cannot be resolved must carry AWS's constant templateBody sentence rather than a composed description of the unreadable URL.

Traces: s3__servicecatalog.create-product-from-missing-template-object-rejected.

## Evidence
Check s3__servicecatalog.create-product-from-missing-template-object-rejected, verdict mismatch, at check_s3__servicecatalog_create_product_from_missing_template_object_rejected.py line 97:

  assert got == ("InvalidParametersException",
                 "Invalid templateBody. Please make sure that your template is valid"), (
      f"refusal of a missing template object: {got!r}")

  AssertionError: refusal of a missing template object: ('InvalidParametersException', 'The provisioning artifact names a CloudFormation template that could not be read: https://sim2real-xsvc-scmiss-2f0fc75c6324.s3.us-west-2.amazonaws.com/note.json')

Expected (AWS): HTTP 400, Error.Code `InvalidParametersException`, Error.Message exactly `Invalid templateBody. Please make sure that your template is valid` (entirely fixed text).
Actual (emulator): HTTP 400, Error.Code `InvalidParametersException`, Error.Message `The provisioning artifact names a CloudFormation template that could not be read: <the request's LoadTemplateFromURL value>`.

Related: 20261229T145018Z-s3-servicecatalog-service-catalog-createproduct-accepts-a-provisioning-artifact-whose.md (fixed) introduced this refusal; the status and code it added are right, only the sentence diverges.

## Steps to Reproduce
1. Create an S3 bucket (LocationConstraint set outside us-east-1) and do NOT write the template key.
2. Call servicecatalog CreateProduct with Name/Owner/ProductType=CLOUD_FORMATION_TEMPLATE and ProvisioningArtifactParameters={Name: v1, Type: CLOUD_FORMATION_TEMPLATE, Info: {LoadTemplateFromURL: https://<bucket>.s3.<region>.amazonaws.com/note.json}}.
3. Observe the 400 InvalidParametersException: its message is the emulator's "The provisioning artifact names a CloudFormation template that could not be read: <url>" instead of AWS's "Invalid templateBody. Please make sure that your template is valid".
4. Equivalently: replay behavioral check s3__servicecatalog.create-product-from-missing-template-object-rejected.
