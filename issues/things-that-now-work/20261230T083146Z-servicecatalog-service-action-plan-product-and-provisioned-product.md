Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-delete-service-action-idempotency-token
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-delete-service-action-idempotency-token servicecatalog-execution-parameters-provisioned-product-id-bound servicecatalog-service-action-execution-parameters-provisioned-product-id-pattern servicecatalog-import-stack-as-provisioned-product servicecatalog-plan-path-id-character-set servicecatalog-plan-path-id-length-bounds servicecatalog-product-artifact-info-entry-bounds servicecatalog-provision-token-pattern servicecatalog-provisioned-product-output-keys-count-bound servicecatalog-provisioning-artifact-idempotent-retry
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|DeleteServiceAction|2xx->4xx|$
Issue-Key: servicecatalog|DeleteServiceAction|2xx->4xx|status
Issue-Key: servicecatalog|DeleteServiceAction|4xx->4xx|$.Message
Issue-Key: servicecatalog|DescribeServiceActionExecutionParameters|4xx->4xx|$.Message
Issue-Key: servicecatalog|DescribeRecord|2xx->2xx|$.RecordOutputs[*]
Issue-Key: servicecatalog|CreateProvisionedProductPlan|4xx->4xx|$.Message
Issue-Key: servicecatalog|CreateProvisionedProductPlan|4xx->4xx|$.__type
Issue-Key: servicecatalog|CreateProduct|2xx->4xx|$.ProductViewDetail
Issue-Key: servicecatalog|CreateProduct|2xx->4xx|$.ProvisioningArtifactDetail
Issue-Key: servicecatalog|CreateProduct|2xx->4xx|status
Issue-Key: servicecatalog|ListLaunchPaths|2xx->2xx|$.LaunchPathSummaries[*].Id
Issue-Key: servicecatalog|GetProvisionedProductOutputs|4xx->2xx|$.Message
Issue-Key: servicecatalog|GetProvisionedProductOutputs|4xx->2xx|$.__type
Issue-Key: servicecatalog|GetProvisionedProductOutputs|4xx->2xx|status
Issue-Key: servicecatalog|ListProvisioningArtifacts|2xx->2xx|$.ProvisioningArtifactDetails[Name="second"]
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 1f05377f5f2db1979655f3bdc4ba3efff299d481

# servicecatalog: service-action, plan, product and provisioned-product handlers answer the wrong status, error code and state

> _Note: this issue was identified against the code base at commit `1f05377f5f2db1979655f3bdc4ba3efff299d481`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteServiceAction

## Description
Nine independent root causes on the Service Catalog surface where the emulator answers a different HTTP status, a different error code, or a different resource state than AWS - not merely different message text. All nine are wire clusters the replay did NOT mark stubbed or owned. Each must be closed before this issue is submitted.

Cause 1 of 9: DeleteServiceAction is not idempotent under a repeated idempotency token - the retry is refused instead of succeeding.
AWS: Smithy: DeleteServiceAction.Id -> Id (required) and DeleteServiceAction.IdempotencyToken -> IdempotencyToken (@idempotencyToken, @length 1..128, pattern ^[a-zA-Z0-9][a-zA-Z0-9_-]*$); output is an EMPTY structure; errors InvalidParametersException, ResourceInUseException, ResourceNotFoundException (HTTP 400). Recorded behavior: re-sending DeleteServiceAction for the same action with the SAME IdempotencyToken inside the idempotency window answers HTTP 200 with an empty body {} - the token makes the delete replay-safe even though the action is already gone.
Emulator: the replay answers HTTP 400 with {'__type': 'ResourceNotFoundException', 'Message': 'Service action <id> not found'} - the token is not consulted at all, so the second call is treated as a fresh delete of a missing action.
Why: a client whose first DeleteServiceAction response was lost retries with the same token and relies on getting 200; against the emulator the retry raises ResourceNotFoundException, so cleanup paths and teardown scripts fail on a delete that actually succeeded.
Fix: the DeleteServiceAction handler and its idempotency-token state - record the token with the completed delete and answer 200 with an empty body when the same token is replayed for the same action.
Traces: servicecatalog-delete-service-action-idempotency-token#task#5.

Cause 2 of 9: DeleteServiceAction's ResourceNotFoundException message is worded differently from AWS's.
AWS: errors as above. Recorded behavior: deleting an action id that does not exist (under a FRESH token) answers HTTP 400, '__type' 'ResourceNotFoundException' and Message exactly "Action <serviceActionId> not found." - fixed text "Action " and " not found." (with the terminating period); variable part: the service action id from the request.
Emulator: HTTP 400 and ResourceNotFoundException are right, but the Message is "Service action <id> not found" - the label is "Service action" instead of "Action" and the terminating period is missing.
Why: a client that matches on AWS's message (or an operator diffing logs) does not recognise the emulator's refusal as the same error.
Fix: the DeleteServiceAction handler's not-found error construction.
Traces: servicecatalog-delete-service-action-idempotency-token#task#7.

Cause 3 of 9: DescribeServiceActionExecutionParameters' ResourceNotFoundException message is worded differently from AWS's.
AWS: Smithy: DescribeServiceActionExecutionParameters models InvalidParametersException and ResourceNotFoundException (HTTP 400). Recorded behavior: a well-formed but unknown ProvisionedProductId answers HTTP 400 with Message "ProvisionedProduct not found: <provisionedProductId>" - fixed text "ProvisionedProduct not found: "; variable part: the id from the request.
Emulator: "Provisioned product not found: <id>" - the label is spelled as two lower-cased words instead of the single CamelCase token AWS uses.
Why: as Cause 2.
Fix: the DescribeServiceActionExecutionParameters handler's not-found error construction.
Traces: servicecatalog-execution-parameters-provisioned-product-id-bound#task#3, servicecatalog-service-action-execution-parameters-provisioned-product-id-pattern#task#3.

Cause 4 of 9: DescribeRecord omits the RecordOutputs entry for a product imported from an existing CloudFormation stack.
AWS: Smithy: DescribeRecord -> RecordDetail plus RecordOutputs (list of RecordOutput with OutputKey/OutputValue/Description). Recorded behavior: after ImportAsProvisionedProduct completes, DescribeRecord for the import record answers HTTP 200 and RecordOutputs carries an entry with OutputKey 'CloudformationStackARN', Description 'The ARN of the launched Cloudformation Stack' and OutputValue the ARN of the imported stack (the ARN value itself is per-run; the key and description are fixed).
Emulator: HTTP 200 with RecordOutputs absent/empty - RecordOutputs[0] is missing entirely.
Why: the stack ARN in the import record is how a client correlates the provisioned product with the CloudFormation stack it adopted; with no outputs at all the caller cannot find the stack and any post-import wiring breaks.
Fix: the ImportAsProvisionedProduct record-writing path in Service Catalog state (the RecordOutputs it persists) and the DescribeRecord serializer that returns them.
Traces: servicecatalog-import-stack-as-provisioned-product#task#11.

Cause 5 of 9: CreateProvisionedProductPlan raises ResourceNotFoundException about launch paths where AWS raises InvalidParametersException about the PathId.
AWS: Smithy: CreateProvisionedProductPlan.PathId -> Id (@length 1..100, pattern ^[a-zA-Z0-9_\-]*$); errors InvalidParametersException, InvalidStateException, ResourceNotFoundException (all HTTP 400). Recorded behavior: a syntactically valid PathId that is not a launch path of the product answers HTTP 400 with '__type' 'InvalidParametersException' and Message "Invalid PathId: <pathId>" - fixed text "Invalid PathId: "; variable part: the PathId from the request.
Emulator: HTTP 400 but '__type' 'ResourceNotFoundException' with Message "No launch paths found for resource: <productId>" - the wrong error CODE and a message naming the product instead of the rejected path.
Why: the error code drives client control flow: a caller that retries or re-resolves on ResourceNotFoundException but surfaces InvalidParametersException to the user takes the wrong branch, and the message does not name the value that was actually wrong.
Fix: the CreateProvisionedProductPlan handler's path resolution - an unknown-but-well-formed PathId must raise InvalidParametersException with AWS's "Invalid PathId: <pathId>" wording rather than falling through to the launch-path lookup's not-found error.
Traces: servicecatalog-plan-path-id-character-set#task#4, servicecatalog-plan-path-id-length-bounds#task#4.

Cause 6 of 9: CreateProduct refuses a VALID provisioning artifact Info map with HTTP 400 instead of creating the product.
AWS: Smithy: CreateProduct -> ProductViewDetail + ProvisioningArtifactDetail; ProvisioningArtifactParameters.Info targets ProvisioningArtifactInfo (map @length 1..100) whose accepted keys are documented as LoadTemplateFromURL or ImportFromPhysicalId. Recorded behavior: a CreateProduct whose Info carries a populated, in-range map answers HTTP 200 with ProductViewDetail (ProductViewSummary with Name/Owner/Type 'CLOUD_FORMATION_TEMPLATE', HasDefaultPath false, Status 'CREATED', ProductARN, CreatedTime) and ProvisioningArtifactDetail (Active true, Guidance 'DEFAULT', Name 'v1', Type 'CLOUD_FORMATION_TEMPLATE').
Emulator: HTTP 400 - both ProductViewDetail and ProvisioningArtifactDetail are missing and no product is created. The preceding step in the same fixture (the EMPTY Info map) is correctly refused, so the validator is rejecting the valid full-set case as well: its Info acceptance is too narrow.
Why: the product is never created, so every later call in the caller's workflow (artifact listing, portfolio association, provisioning) fails on a product that AWS would have created - this is a false refusal of a valid request, the most damaging class.
Fix: the CreateProduct request validation for ProvisioningArtifactParameters.Info - accept a map within @length 1..100 carrying the documented keys and proceed to create the product and its first artifact.
Traces: servicecatalog-product-artifact-info-entry-bounds#task#4.

Cause 7 of 9: ListLaunchPaths mints launch-path ids with a prefix AWS does not issue.
AWS: Smithy: ListLaunchPaths -> LaunchPathSummaries of LaunchPathSummary; LaunchPathSummary.Id -> Id (@length 1..100, pattern ^[a-zA-Z0-9_\-]*$), so the model does not pin the prefix - recorded behavior only: AWS issues launch-path ids of the form 'lpv3-' followed by 13 lowercase alphanumerics, and that value round-trips into ProvisionProduct(PathId=...) and back out as RecordDetail.PathId.
Emulator: the id reads back as 'lpv2-<13 lowercase alphanumerics>' - the right shape under a prefix generation AWS no longer issues, which is why the fixture's shape assertion on LaunchPathSummaries[0].Id fails.
Why: a client that classifies or validates Service Catalog ids by prefix mis-routes or rejects every launch path the emulator hands it, and ids of a retired generation cannot be correlated with anything recorded from AWS.
Fix: the launch-path id minting in Service Catalog state (the prefix constant feeding LaunchPathSummary.Id and RecordDetail.PathId) - mint 'lpv3-'. Two open issues describe this same prefix from other entry points - 20261225T060128Z-cloudformation-servicecatalog-listlaunchpaths-ids-use-the-lpv2-prefix.md (via CloudFormation-deployed resources) and Cause 4 of 20261229T171832Z-servicecatalog-five-divergences-createserviceaction-ignores-token-reuse-plan.md (via behavioral checks) - but neither carries these wire clusters, so they do not cover this cause; one prefix change closes all three.
Traces: servicecatalog-provision-token-pattern#setup#8, servicecatalog-provisioned-product-output-keys-count-bound#setup#8.

Cause 8 of 9: GetProvisionedProductOutputs accepts an OutputKey the provisioned product does not have, answering 200 instead of refusing.
AWS: Smithy: GetProvisionedProductOutputs.OutputKeys -> OutputKeys (list @length 0..60); errors InvalidParametersException, ResourceNotFoundException (HTTP 400). Recorded behavior: requesting an output key that is not among the provisioned product's outputs answers HTTP 400 with '__type' 'InvalidParametersException' and Message "Invalid OutputKeys: <comma-separated unknown keys>" - fixed text "Invalid OutputKeys: "; variable part: the unknown key(s) from the request.
Emulator: HTTP 200 with no error fields at all - the unknown key is silently ignored.
Why: a client that asks for a named output and gets 200 concludes the output exists but is empty, instead of learning its key is wrong; typos in output keys become silent empty results rather than errors.
Fix: the GetProvisionedProductOutputs handler - intersect the requested OutputKeys with the provisioned product's outputs and raise InvalidParametersException naming the keys that are not present.
Traces: servicecatalog-provisioned-product-output-keys-count-bound#task#13.

Cause 9 of 9: a provisioning artifact created on an idempotent retry is not listed by ListProvisioningArtifacts.
AWS: Smithy: CreateProvisioningArtifact -> ProvisioningArtifactDetail (@idempotencyToken on its IdempotencyToken member); ListProvisioningArtifacts -> ProvisioningArtifactDetails. Recorded behavior: after creating a second artifact (and replaying that create under the same idempotency token, which returns the same artifact rather than making a third), ListProvisioningArtifacts for the product returns BOTH artifacts, the second as {Active true, Guidance 'DEFAULT', Type 'CLOUD_FORMATION_TEMPLATE', Name and Description as supplied, Id the one CreateProvisioningArtifact returned}.
Emulator: HTTP 200 but the listing has no entry with that Name at all - the artifact created through the idempotent-retry path is absent from the product's artifact list.
Why: the artifact exists as far as the create response is concerned but cannot be discovered, so a client that lists artifacts to pick a version to provision never sees it, and anything driven by the listing silently operates on the wrong version.
Fix: the CreateProvisioningArtifact handler's state write on the idempotency-token path (the artifact must be attached to the product's artifact collection, not only returned) and/or the ListProvisioningArtifacts read of that collection.
Traces: servicecatalog-provisioning-artifact-idempotent-retry#task#6.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against this checkout: 617/698 steps passed (88.4%), 76 mismatched, 27 divergence clusters. All nine clusters below are servicecatalog with an empty stub_path and an empty owned_by.

Cause 1 - servicecatalog-delete-service-action-idempotency-token#task#5, DeleteServiceAction, expected 200 / actual 400:
  $: expected {} , got {'__type': 'ResourceNotFoundException', 'Message': 'Service action act-wdpeovajetgou not found'}
  (the action id is this run's generated value; the requirement is 200 with an empty body on a same-token replay.)

Cause 2 - servicecatalog-delete-service-action-idempotency-token#task#7, DeleteServiceAction, 400/400:
  $.Message: expected 'Action act-wdpeovajetgou not found.' , got 'Service action act-wdpeovajetgou not found'

Cause 3 - servicecatalog-execution-parameters-provisioned-product-id-bound#task#3 (cluster also covers servicecatalog-service-action-execution-parameters-provisioned-product-id-pattern#task#3), DescribeServiceActionExecutionParameters, 400/400:
  $.Message: expected 'ProvisionedProduct not found: <pp id>' , got 'Provisioned product not found: <pp id>'

Cause 4 - servicecatalog-import-stack-as-provisioned-product#task#11, DescribeRecord, 200/200:
  $.RecordOutputs[0]: expected {'OutputKey': 'CloudformationStackARN', 'Description': 'The ARN of the launched Cloudformation Stack', 'OutputValue': '<arn of the imported stack>'} , got None

Cause 5 - servicecatalog-plan-path-id-character-set#task#4 (cluster also covers servicecatalog-plan-path-id-length-bounds#task#4), CreateProvisionedProductPlan, 400/400:
  $.__type:  expected 'InvalidParametersException' , got 'ResourceNotFoundException'
  $.Message: expected 'Invalid PathId: <pathId>' , got 'No launch paths found for resource: <productId>'

Cause 6 - servicecatalog-product-artifact-info-entry-bounds#task#4, CreateProduct, expected 200 / actual 400:
  $.ProductViewDetail: expected {ProductViewSummary {HasDefaultPath False, Name <n>, Owner 'Catalog Admin', Type 'CLOUD_FORMATION_TEMPLATE', Id/ProductId shaped}, Status 'CREATED', ProductARN/CreatedTime shaped} , got None
  $.ProvisioningArtifactDetail: expected {Active True, Guidance 'DEFAULT', Name 'v1', Type 'CLOUD_FORMATION_TEMPLATE', Id/CreatedTime shaped} , got None
  The immediately preceding step (empty Info map) is refused by both, so only the VALID full-set case diverges.

Cause 7 - servicecatalog-provision-token-pattern#setup#8 (cluster also covers servicecatalog-provisioned-product-output-keys-count-bound#setup#8), ListLaunchPaths, 200/200:
  $.LaunchPathSummaries[0].Id: the recorded AWS value is an 'lpv3-<13 lowercase alphanumerics>' id (asserted by shape); got 'lpv2-vlfbju5wpk3ee'.

Cause 8 - servicecatalog-provisioned-product-output-keys-count-bound#task#13, GetProvisionedProductOutputs, expected 400 / actual 200:
  $.__type:  expected 'InvalidParametersException' , got None
  $.Message: expected 'Invalid OutputKeys: <unknown key>' , got None

Cause 9 - servicecatalog-provisioning-artifact-idempotent-retry#task#6, ListProvisioningArtifacts, 200/200:
  $.ProvisioningArtifactDetails[Name="second"]: expected {Active True, Description 'Added once', Guidance 'DEFAULT', Name 'second', Type 'CLOUD_FORMATION_TEMPLATE', Id = the id CreateProvisioningArtifact returned, CreatedTime shaped} , got None

Smithy citations (model services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): DeleteServiceAction(Id required -> Id, IdempotencyToken @idempotencyToken) -> empty output, errors InvalidParametersException/ResourceInUseException/ResourceNotFoundException (400); DescribeServiceActionExecutionParameters errors InvalidParametersException/ResourceNotFoundException (400); CreateProvisionedProductPlan.PathId -> Id @length 1..100 @pattern ^[a-zA-Z0-9_\-]*$, errors InvalidParametersException/InvalidStateException/ResourceNotFoundException (400); CreateProduct -> ProductViewDetail + ProvisioningArtifactDetail with ProvisioningArtifactProperties.Info -> ProvisioningArtifactInfo map @length 1..100 (documented keys LoadTemplateFromURL / ImportFromPhysicalId); GetProvisionedProductOutputs.OutputKeys list @length 0..60, errors InvalidParametersException/ResourceNotFoundException (400); LaunchPathSummary.Id -> Id (prefix is recorded behavior only); DescribeRecord returns RecordOutputs.

## Steps to Reproduce
Cause 1: CreateServiceAction(...) and keep the Id. DeleteServiceAction(Id=<act>, IdempotencyToken=<T>) -> 200 {}. Re-send DeleteServiceAction(Id=<act>, IdempotencyToken=<T>): AWS answers 200 with an empty body; the emulator answers 400 ResourceNotFoundException.

Cause 2: DeleteServiceAction(Id=<an id that was never created>, IdempotencyToken=<fresh>): both answer 400 ResourceNotFoundException; AWS's Message is "Action <id> not found." and the emulator's is "Service action <id> not found".

Cause 3: DescribeServiceActionExecutionParameters(ProvisionedProductId='pp-<well-formed but unknown>', ServiceActionId=<act>): both answer 400; AWS says "ProvisionedProduct not found: <id>", the emulator says "Provisioned product not found: <id>".

Cause 4: create a CloudFormation stack, then ImportAsProvisionedProduct(ProductId=<p>, ProvisioningArtifactId=<pa>, ProvisionedProductName=<n>, PhysicalId=<stack name>, IdempotencyToken=<uuid>); poll until the record succeeds and call DescribeRecord(Id=<record>): AWS returns RecordOutputs with OutputKey 'CloudformationStackARN' and the stack ARN; the emulator returns no RecordOutputs.

Cause 5: CreateProvisionedProductPlan(..., PathId='lp-7bf255c3_b' - well-formed, not a launch path of the product): AWS answers 400 InvalidParametersException 'Invalid PathId: lp-7bf255c3_b'; the emulator answers 400 ResourceNotFoundException 'No launch paths found for resource: <productId>'.

Cause 6: CreateProduct(Name=<n>, Owner='Catalog Admin', ProductType='CLOUD_FORMATION_TEMPLATE', IdempotencyToken=<uuid>, ProvisioningArtifactParameters={'Name':'v1','Type':'CLOUD_FORMATION_TEMPLATE','Info':{'LoadTemplateFromURL': <url>}}) - a populated, in-range Info map. AWS answers 200 with ProductViewDetail(Status 'CREATED') and ProvisioningArtifactDetail(Active true, Guidance 'DEFAULT'); the emulator answers 400 and creates nothing.

Cause 7: create a product and a portfolio, AssociateProductWithPortfolio, AssociatePrincipalWithPortfolio, then ListLaunchPaths(ProductId=<p>) and read LaunchPathSummaries[0].Id - it begins 'lpv2-' where AWS mints 'lpv3-'.

Cause 8: provision a product whose template declares outputs Out01..Out60, then GetProvisionedProductOutputs(ProvisionedProductId=<pp>, OutputKeys=['Out61']): AWS answers 400 InvalidParametersException 'Invalid OutputKeys: Out61'; the emulator answers 200.

Cause 9: CreateProvisioningArtifact(ProductId=<p>, Parameters={'Name':'second','Description':'Added once','Type':'CLOUD_FORMATION_TEMPLATE','Info':{...}}, IdempotencyToken=<T>), then replay the identical call under <T> (must return the same artifact Id, not a third artifact), then ListProvisioningArtifacts(ProductId=<p>): AWS lists both artifacts including 'second'; the emulator's listing has no 'second' entry.
