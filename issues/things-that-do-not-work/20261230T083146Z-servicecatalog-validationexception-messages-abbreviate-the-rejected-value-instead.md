Issue-Source: trace-sweep-divergence
Issue-Trace: servicecatalog-portfolio-tag-value-length-bounds
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: servicecatalog-portfolio-tag-value-length-bounds servicecatalog-product-artifact-info-entry-bounds servicecatalog-product-description-length-bound servicecatalog-product-support-description-length-bound servicecatalog-product-support-url-length-bound servicecatalog-provisioned-product-output-keys-count-bound servicecatalog-plan-parameter-value-length-bound servicecatalog-plan-path-id-character-set servicecatalog-provisioned-product-plan-parameter-key-length-bound servicecatalog-provisioning-artifact-name-length-bound
Issue-Shape-Id: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Key: servicecatalog|CreatePortfolio|4xx->4xx|$.message
Issue-Key: servicecatalog|CreateProduct|4xx->4xx|$.message
Issue-Key: servicecatalog|GetProvisionedProductOutputs|4xx->4xx|$.message
Issue-Key: servicecatalog|CreateProvisionedProductPlan|4xx->4xx|$.message
Issue-Key: servicecatalog|UpdateProduct|4xx->4xx|$.message
Issue-Key: servicecatalog|UpdateProvisioningArtifact|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Trace-Services: com.amazonaws.servicecatalog#AWS242ServiceCatalogService
Issue-Commit: 1f05377f5f2db1979655f3bdc4ba3efff299d481

# servicecatalog: ValidationException messages abbreviate the rejected value instead of echoing it as AWS does

> _Note: this issue was identified against the code base at commit `1f05377f5f2db1979655f3bdc4ba3efff299d481`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePortfolio

## Description
Six independent root causes, all in how Service Catalog's constraint-violation message renders the REJECTED VALUE. Each answers the right HTTP status (400) and the right error code with the right constraint sentence; what diverges is the "Value '<...>'" segment, which AWS fills with the value the request actually sent and the emulator fills with a summary, a count, or a truncation. The error message is a requirement, so each is a defect. All six are wire clusters the replay did NOT mark stubbed or owned. Each must be closed before this issue is submitted.

GENERAL RULE for all six: AWS's message is "1 validation error detected: Value '<rejected value>' at '<member path>' failed to satisfy constraint: Member must have length <less|greater> than or equal to <limit>". Fixed text: that sentence. Variable parts: the rejected value - rendered IN FULL, a string as itself, a list as '[e1, e2, ...]', a map as '{k1=v1, ...}' ('{}' when empty) - the member path, and the limit (from the member's @length constraint). The emulator never renders the value in full.

Cause 1 of 6: CreatePortfolio truncates an over-long tag value in the message and appends a byte count.
AWS: Smithy: CreatePortfolio.Tags -> Tags (@length 0..20 on AddTags for CreateProduct, 0..50 on Tags); Tag.Value -> TagValue, string @length 1..256, @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$; CreatePortfolio models InvalidParametersException, LimitExceededException, TagOptionNotMigratedException (HTTP 400). A 257-character tag value is refused with HTTP 400 and "1 validation error detected: Value '<the ENTIRE 257-character value>' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256". Fixed text: the sentence and the limit 256; variable parts: the full submitted value and the 1-based index in the tags list.
Emulator: identical status, code and sentence, but the value is cut at 256 characters and a parenthetical byte count is appended: "...Value '<first 256 chars>... [257 bytes]' at 'tags.1.member.value'...". The "... [N bytes]" suffix is emulator-invented text that appears nowhere in AWS's message.
Why: AWS's validation message is the only place the rejected input is echoed back; a client or operator that reads the offending value out of the message to show the user what was wrong gets a mangled value plus a token AWS never emits, and no assertion on AWS's message text can pass.
Fix: the shared constraint-violation message formatter used by Service Catalog request validation (the routine that stringifies the rejected value into "Value '<...>'") - a string must be echoed in full, with no truncation and no byte-count suffix.
Traces: servicecatalog-portfolio-tag-value-length-bounds#task#3.

Cause 2 of 6: CreateProduct renders an EMPTY Info map as a count instead of '{}'.
AWS: Smithy: CreateProduct.ProvisioningArtifactParameters -> ProvisioningArtifactProperties; its Info member targets ProvisioningArtifactInfo, a map @length min 1 max 100. An empty Info map is refused with HTTP 400 and "1 validation error detected: Value '{}' at 'provisioningArtifactParameters.info' failed to satisfy constraint: Member must have length greater than or equal to 1". Fixed text: the whole sentence including the limit 1; the only variable part is the rendered map, which for an empty map is literally '{}'.
Emulator: "...Value '0 entries' at 'provisioningArtifactParameters.info' failed to satisfy constraint: Member must have length greater than or equal to 1" - the map is rendered as its entry count.
Why: as Cause 1 - the echoed value is not the value. Note 20261229T171832Z-servicecatalog-five-divergences-createserviceaction-ignores-token-reuse-plan.md reports the MAXIMUM side of this same member ('101 entries' where AWS renders the 101 entries) from the behavioral suite; it does not carry this wire cluster or the empty-map '{}' rendering, so it does not cover this cause, though the two likely share the formatter.
Fix: the same value renderer as Cause 1 - a map must render as '{k=v, ...}', and '{}' when empty.
Traces: servicecatalog-product-artifact-info-entry-bounds#task#3 (cluster also covers servicecatalog-product-description-length-bound#task#3, servicecatalog-product-support-description-length-bound#task#3, servicecatalog-product-support-url-length-bound#task#3).

Cause 3 of 6: GetProvisionedProductOutputs renders an over-long OutputKeys list as an item count instead of the bracketed list.
AWS: Smithy: GetProvisionedProductOutputs.OutputKeys -> OutputKeys, a list @length 0..60; errors InvalidParametersException, ResourceNotFoundException (HTTP 400). A 61-element OutputKeys is refused with HTTP 400 and "1 validation error detected: Value '[<e1>, <e2>, ..., <e61>]' at 'outputKeys' failed to satisfy constraint: Member must have length less than or equal to 60". Fixed text: the sentence and the limit 60; variable part: the bracketed, comma-separated rendering of EVERY element sent, in request order.
Emulator: "...Value '61 items' at 'outputKeys' failed to satisfy constraint: Member must have length less than or equal to 60".
Why: as Cause 1. Note 20261229T120216Z-cloudformation-servicecatalog-sns-sqs-servicecatalog-provisionproduct-s-notificationarns-length-constraint-message-renders.md reports the same "<n> items" list rendering on ProvisionProduct.NotificationArns; it does not carry this operation or this wire cluster, so it does not cover this cause - closing the shared renderer closes both.
Fix: the same value renderer as Cause 1 - a list must render as '[e1, e2, ...]'.
Traces: servicecatalog-provisioned-product-output-keys-count-bound#task#12.

Cause 4 of 6: CreateProvisionedProductPlan's length-constraint message does not echo the over-long provisioning-parameter value AWS echoes.
AWS: Smithy: CreateProvisionedProductPlan.ProvisioningParameters -> UpdateProvisioningParameters (list of UpdateProvisioningParameter with Key/Value); the operation models InvalidParametersException, InvalidStateException, ResourceNotFoundException (HTTP 400). An over-long parameter value (and, in the sibling fixture, an over-long parameter key) is refused with HTTP 400 and the standard sentence, with the FULL submitted value echoed inside "Value '<...>'" and the limit taken from the member's @length.
Emulator: same status and the diverging key is $.message - the emulator's rendering of that value does not match AWS's. Hypothesis: this is the same truncation shown verbatim in Cause 1 (the recorded AWS value in this fixture is far longer than 256 characters), i.e. the value is cut short rather than echoed whole; the replay's diff for this cluster was elided past the echoed value, so only the fact of the $.message divergence is directly observed.
Why: as Cause 1 - the one place the rejected parameter is named back to the caller does not name it.
Fix: the same value renderer as Cause 1, reached from CreateProvisionedProductPlan's provisioning-parameter validation.
Traces: servicecatalog-plan-parameter-value-length-bound#task#9 (cluster also covers servicecatalog-plan-path-id-character-set#task#5, #task#6 and servicecatalog-provisioned-product-plan-parameter-key-length-bound#task#1).

Cause 5 of 6: UpdateProduct's SupportDescription length message does not echo the over-long description AWS echoes.
AWS: Smithy: UpdateProduct.SupportDescription -> SupportDescription, string @length 0..8191; errors InvalidParametersException, ResourceNotFoundException, TagOptionNotMigratedException (HTTP 400). A description over 8191 characters is refused with HTTP 400 and "1 validation error detected: Value '<the ENTIRE submitted description>' at 'supportDescription' failed to satisfy constraint: Member must have length less than or equal to 8191".
Emulator: status matches, $.message diverges. Hypothesis: the same truncation as Cause 1 (the recorded AWS message echoes a multi-kilobyte description in full); the replay diff was elided past the echoed value.
Why: as Cause 1.
Fix: the same value renderer as Cause 1, reached from UpdateProduct validation.
Traces: servicecatalog-product-support-description-length-bound#task#6.

Cause 6 of 6: UpdateProvisioningArtifact's Name length message does not echo the over-long name AWS echoes.
AWS: Smithy: UpdateProvisioningArtifact.Name -> ProvisioningArtifactName, string @length 0..8192; errors InvalidParametersException, ResourceNotFoundException (HTTP 400). A name over 8192 characters is refused with HTTP 400 and "1 validation error detected: Value '<the ENTIRE submitted name>' at 'name' failed to satisfy constraint: Member must have length less than or equal to 8192".
Emulator: status matches, $.message diverges. Hypothesis: the same truncation as Cause 1; the replay diff was elided past the echoed value.
Why: as Cause 1.
Fix: the same value renderer as Cause 1, reached from UpdateProvisioningArtifact validation.
Traces: servicecatalog-provisioning-artifact-name-length-bound#task#4.

## Evidence
Replay of wire corpus simparity-wire-aws-v1 against this checkout: 617/698 steps passed (88.4%), 76 mismatched, 27 divergence clusters. All six clusters below are servicecatalog with an empty stub_path and an empty owned_by, and every one of them diverges ONLY on $.message while status and error code agree.

Cause 1 - fixture servicecatalog-portfolio-tag-value-length-bounds step task#3, CreatePortfolio, expected 400 / actual 400:
  $.message expected: "1 validation error detected: Value 'sim2real-probe-sctagvalue-vvvv...<the full 257-character value>...aa4z' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256"
  $.message got:      "1 validation error detected: Value 'sim2real-probe-sctagvalue-vvvv...aa4... [257 bytes]' at 'tags.1.member.value' failed to satisfy constraint: Member must have length less than or equal to 256"
  The value itself is this fixture's generated tag value, not a requirement; what IS required is that whatever was sent is echoed whole, with no "... [N bytes]" suffix.

Cause 2 - fixture servicecatalog-product-artifact-info-entry-bounds step task#3 (cluster: servicecatalog-product-description-length-bound#task#3, servicecatalog-product-support-description-length-bound#task#3, servicecatalog-product-support-url-length-bound#task#3), CreateProduct, 400/400:
  expected: "1 validation error detected: Value '{}' at 'provisioningArtifactParameters.info' failed to satisfy constraint: Member must have length greater than or equal to 1"
  got:      "1 validation error detected: Value '0 entries' at 'provisioningArtifactParameters.info' failed to satisfy constraint: Member must have length greater than or equal to 1"

Cause 3 - fixture servicecatalog-provisioned-product-output-keys-count-bound step task#12, GetProvisionedProductOutputs, 400/400:
  expected: "1 validation error detected: Value '[Out01, Out02, ... , Out61]' at 'outputKeys' failed to satisfy constraint: Member must have length less than or equal to 60" (all 61 elements rendered, in request order)
  got:      "1 validation error detected: Value '61 items' at 'outputKeys' failed to satisfy constraint: Member must have length less than or equal to 60"

Cause 4 - fixture servicecatalog-plan-parameter-value-length-bound step task#9 (cluster: servicecatalog-plan-path-id-character-set#task#5 and #task#6, servicecatalog-provisioned-product-plan-parameter-key-length-bound#task#1), CreateProvisionedProductPlan, 400/400: divergence key $.message; the recorded AWS message echoes the full multi-hundred-character 'vvvv...' parameter value, the emulator's does not match it. The replay diff for this cluster is elided past the echoed value, so the exact emulator rendering is not quoted here - the divergence is on $.message only.

Cause 5 - fixture servicecatalog-product-support-description-length-bound step task#6, UpdateProduct, 400/400: divergence key $.message; the recorded AWS message echoes the full repeated "Support is provided by Example Corp. " description, the emulator's does not match it (diff elided past the echoed value).

Cause 6 - fixture servicecatalog-provisioning-artifact-name-length-bound step task#4, UpdateProvisioningArtifact, 400/400: divergence key $.message; the recorded AWS message echoes the full 'nnnn...' name, the emulator's does not match it (diff elided past the echoed value).

Smithy citations (model services/service-com-amazonaws-servicecatalog-aws242servicecatalogservice/smithy-model/com-amazonaws-servicecatalog-aws242servicecatalogservice.json): TagValue = string @length 1..256 @pattern ^([\p{L}\p{Z}\p{N}_.:/=+\-@]*)$; ProvisioningArtifactInfo = map @length 1..100; ProvisioningArtifactProperties.Info -> ProvisioningArtifactInfo; OutputKeys list @length 0..60 on GetProvisionedProductOutputs.OutputKeys; SupportDescription = string @length 0..8191; ProvisioningArtifactName = string @length 0..8192; CreatePortfolio / CreateProduct / CreateProvisionedProductPlan / GetProvisionedProductOutputs all model InvalidParametersException at HTTP 400. The RENDERING of the rejected value is recorded behavior only.

## Steps to Reproduce
Cause 1: CreatePortfolio(DisplayName=<n>, ProviderName=<p>, IdempotencyToken=<uuid>, Tags=[{'Key': <k0>, 'Value': <ok>}, {'Key': <k1>, 'Value': 'x'*257}]). Both answer HTTP 400; read $.message - AWS echoes all 257 characters, the emulator cuts at 256 and appends "... [257 bytes]".

Cause 2: CreateProduct(Name=<n>, Owner=<o>, ProductType='CLOUD_FORMATION_TEMPLATE', IdempotencyToken=<uuid>, ProvisioningArtifactParameters={'Name':'v1','Type':'CLOUD_FORMATION_TEMPLATE','Info':{}}). AWS renders Value '{}'; the emulator renders Value '0 entries'.

Cause 3: provision a product, then GetProvisionedProductOutputs(ProvisionedProductId=<pp>, OutputKeys=['Out01'..'Out61']). AWS renders the bracketed list of all 61 keys; the emulator renders '61 items'.

Cause 4: CreateProvisionedProductPlan(PlanName=<n>, PlanType='CLOUDFORMATION', ProductId=<p>, ProvisioningArtifactId=<pa>, ProvisionedProductName=<n>, IdempotencyToken=<uuid>, ProvisioningParameters=[{'Key':'K','Value':'v'*<over the limit>}]). Compare $.message with AWS's: AWS echoes the whole value.

Cause 5: UpdateProduct(Id=<p>, SupportDescription='<8192+ characters>'). Compare $.message with AWS's: AWS echoes the whole description.

Cause 6: UpdateProvisioningArtifact(ProductId=<p>, ProvisioningArtifactId=<pa>, Name='n'*8193). Compare $.message with AWS's: AWS echoes the whole name.
