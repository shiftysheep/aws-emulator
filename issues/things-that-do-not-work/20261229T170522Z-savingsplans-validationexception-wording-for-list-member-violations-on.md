Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: savingsplans.describe-offering-rates-unlisted-service-code-rejected savingsplans.offering-rates-product-outside-enum-rejected savingsplans.describe-offerings-service-code-over-length-rejected
Issue-Shape-Id: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Key: savingsplans.describe-offering-rates-unlisted-service-code-rejected|_listed_values#9|AssertionError|assert message.startswith(head) and message.endswith("]"), (
Issue-Key: savingsplans.offering-rates-product-outside-enum-rejected|_assert_enum_refusal#3|AssertionError|assert msg[: len(head)] == head and msg[-1:] == "]", (
Issue-Key: savingsplans.describe-offerings-service-code-over-length-rejected|run#9|AssertionError|assert message.startswith(head) and message.endswith("]"), f"refusal text was {message!r}"
Issue-Finder-Service: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Trace-Services: com.amazonaws.savingsplans#AWSSavingsPlan
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# savingsplans ValidationException wording for list-member violations on DescribeSavingsPlansOfferingRates/Offerings (serviceCodes, products)

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeSavingsPlansOfferingRates

## Description
The savingsplans emulator refuses these invalid inputs with the correct HTTP status (400) and the correct error shape (ValidationException), but the `message` member is rendered by a generic per-member constraint serializer instead of the wording AWS returns. Two distinct causes, both a wrong message on a 400 ValidationException; EACH must be closed before this issue is submitted.

NOT covered by the open issue 20261229T112545Z-savingsplans-validationexception-messages-use-generic-constraint-text-instead.md: that issue owns the message wording for DescribeSavingsPlans/DescribeSavingsPlanRates filter and state validation and for the offering `usageTypes`, `currencies`, `paymentOptions` and `descriptions` members. The members below (DescribeSavingsPlansOfferingRates `serviceCodes` and `products`, and DescribeSavingsPlansOfferings `serviceCodes`) are not among its causes, and note that for the enum list members below AWS emits the enum clause DIRECTLY after "failed to satisfy constraint: " with no nested "Member must satisfy constraint: [...]" group, unlike the shape that issue describes.

Cause 1 of 2: enum list-member violations on DescribeSavingsPlansOfferingRates (`serviceCodes`, `products`) are reported against the indexed member instead of the list.
AWS: Smithy (services/service-com-amazonaws-savingsplans-awssavingsplan/smithy-model/com-amazonaws-savingsplans-awssavingsplan.json): DescribeSavingsPlansOfferingRates.serviceCodes -> SavingsPlanRateServiceCodeList whose member is enum SavingsPlanRateServiceCode [AmazonEC2, AmazonECS, AmazonEKS, AWSLambda, AmazonSageMaker, AmazonRDS, AuroraDSQL, AmazonDynamoDB, AmazonElastiCache, AmazonDocDB, AmazonNeptune, AmazonTimestream, AmazonMCS, AWSDatabaseMigrationSvc, AmazonES]; .products -> SavingsPlanProductTypeList whose member is enum SavingsPlanProductType [EC2, Fargate, Lambda, SageMaker, RDS, DSQL, DynamoDB, ElastiCache, DocDB, Neptune, Timestream, Keyspaces, DMS, OpenSearch]; error ValidationException (httpError 400, required member `message`). AWS reports the violation against the LIST member: the quoted value is the whole list rendered in brackets, the path is 'baseRequest.<memberName>', and the clause is the enum value set. Template: "1 validation error detected: Value '[<comma-joined request values>]' at 'baseRequest.<member>' failed to satisfy constraint: Member must satisfy enum value set: [<accepted values>]". Fixed text: "1 validation error detected: Value '", "' at 'baseRequest.", "' failed to satisfy constraint: Member must satisfy enum value set: [", "]". Variable parts: the bracketed list value taken from the request, the input member name (serviceCodes / products), and the accepted value set from the model (the values the emulator already prints are correct; only the frame is wrong). The accepted set must not contain the rejected value and must not repeat a value.
Emulator: for products=["ECS"] it answers "1 validation error detected: Value 'ECS' at 'originalRequest.products.1.member' failed to satisfy constraint: Member must satisfy enum value set: [EC2, Fargate, Lambda, SageMaker, RDS, DSQL, DynamoDB, ElastiCache, DocDB, Neptune, Timestream, Keyspaces, DMS, OpenSearch]", and for serviceCodes=["AmazonS3"] "1 validation error detected: Value 'AmazonS3' at 'originalRequest.serviceCodes.1.member' failed to satisfy constraint: Member must satisfy enum value set: [AmazonEC2, ...]" - i.e. it quotes only the offending element un-bracketed and indexes the path as 'originalRequest.<member>.1.member'.
Why: a client that parses the path to point the caller at the offending field, or that matches AWS's message text, never recognises the emulator's reply: 'originalRequest.products.1.member' is a path AWS never emits, and the value quoted is not the list value AWS quotes.
Fix: the shared restJson1 constraint-violation message formatter used by the savingsplans crate - list-member violations must be collapsed onto the list member, quote the whole bracketed list, and use the `baseRequest.` prefix.
Traces: savingsplans.describe-offering-rates-unlisted-service-code-rejected, savingsplans.offering-rates-product-outside-enum-rejected (the lower-case 'lambda' case in the latter check diverges identically).

Cause 2 of 2: an over-long DescribeSavingsPlansOfferings `serviceCodes` member is refused with a length-constraint message instead of AWS's enum-value-set message.
AWS: Smithy: DescribeSavingsPlansOfferings.serviceCodes -> SavingsPlanServiceCodeList whose member is a string with @length min 0 max 255 and @pattern ^[a-zA-Z]+$ (no enum in the model); error ValidationException 400. Recorded behavior: a 255-character invented service code is ACCEPTED and matches no offering (searchResults == []), while a 256-character one is refused with the enum-value-set form, i.e. "1 validation error detected: Value '[<the request value>]' at 'baseRequest.serviceCodes' failed to satisfy constraint: Member must satisfy enum value set: [<accepted services, including AWSLambda>]". Fixed text: the same frame as cause 1; variable parts: the bracketed value copied from the request and the accepted service list (which never names the rejected value and never repeats one). Hypothesis: AWS validates this member against the server-side service-code set rather than against the modelled length/pattern, and surfaces every rejection of it through that one message.
Emulator: "1 validation error detected: Value 'ZZZ...Z' (256 Z characters) at 'originalRequest.serviceCodes.1.member' failed to satisfy constraint: Member must have length less than or equal to 255" - a different constraint clause, the indexed per-member path, and no accepted-value list at all.
Why: a client shown AWS's message learns which service codes the operation accepts; the emulator's message instead advertises a length rule AWS does not report, so remediation guidance and any message matching both break.
Fix: DescribeSavingsPlansOfferings' input validation in the savingsplans crate - `serviceCodes` must be checked against the accepted service-code set and refused through the same list-member message as cause 1, ahead of the generic length/pattern serializer.
Traces: savingsplans.describe-offerings-service-code-over-length-rejected.

## Evidence
Both causes: HTTP status 400 and the ValidationException shape match AWS; only the error message diverges. The positive halves of all three checks passed (serviceCodes=["AWSLambda"] filters rates to AWSLambda, products=["Lambda"]/["OpenSearch"] filter correctly, and a 255-character serviceCode is accepted with empty searchResults), so only the refusal wording is at fault.

Cause 1a (savingsplans.describe-offering-rates-unlisted-service-code-rejected, DescribeSavingsPlansOfferingRates, serviceCodes=["AmazonS3"]):
  expected message head = "1 validation error detected: Value '[AmazonS3]' at 'baseRequest.serviceCodes' failed to satisfy constraint: Member must satisfy enum value set: [" ... "]"
  actual   message      = "1 validation error detected: Value 'AmazonS3' at 'originalRequest.serviceCodes.1.member' failed to satisfy constraint: Member must satisfy enum value set: [AmazonEC2, AmazonECS, AmazonEKS, AWSLambda, AmazonSageMaker, AmazonRDS, AuroraDSQL, AmazonDynamoDB, AmazonElastiCache, AmazonDocDB, AmazonNeptune, AmazonTimestream, AmazonMCS, AWSDatabaseMigrationSvc, AmazonES]"

Cause 1b (savingsplans.offering-rates-product-outside-enum-rejected, DescribeSavingsPlansOfferingRates, products=["ECS"]):
  expected message head = "1 validation error detected: Value '[ECS]' at 'baseRequest.products' failed to satisfy constraint: Member must satisfy enum value set: [" ... "]"
  actual   message      = "1 validation error detected: Value 'ECS' at 'originalRequest.products.1.member' failed to satisfy constraint: Member must satisfy enum value set: [EC2, Fargate, Lambda, SageMaker, RDS, DSQL, DynamoDB, ElastiCache, DocDB, Neptune, Timestream, Keyspaces, DMS, OpenSearch]"
  (the listed value set itself matches the model; the same check also exercises products=["lambda"].)

Cause 2 (savingsplans.describe-offerings-service-code-over-length-rejected, DescribeSavingsPlansOfferings, serviceCodes=[256 'Z' characters]):
  expected message head = "1 validation error detected: Value '[ZZZ...(256)]' at 'baseRequest.serviceCodes' failed to satisfy constraint: Member must satisfy enum value set: [" ... "]" with AWSLambda among the listed services
  actual   message      = "1 validation error detected: Value 'ZZZ...(256)' at 'originalRequest.serviceCodes.1.member' failed to satisfy constraint: Member must have length less than or equal to 255"

Model evidence (services/service-com-amazonaws-savingsplans-awssavingsplan/smithy-model/com-amazonaws-savingsplans-awssavingsplan.json): SavingsPlanRateServiceCode enum = [AmazonEC2, AmazonECS, AmazonEKS, AWSLambda, AmazonSageMaker, AmazonRDS, AuroraDSQL, AmazonDynamoDB, AmazonElastiCache, AmazonDocDB, AmazonNeptune, AmazonTimestream, AmazonMCS, AWSDatabaseMigrationSvc, AmazonES]; SavingsPlanProductType enum = [EC2, Fargate, Lambda, SageMaker, RDS, DSQL, DynamoDB, ElastiCache, DocDB, Neptune, Timestream, Keyspaces, DMS, OpenSearch]; SavingsPlanServiceCodeList member @length 0..255 @pattern ^[a-zA-Z]+$; ValidationException httpError 400 with required `message`.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the savingsplans behavioral checks.
2. Cause 1: POST /DescribeSavingsPlansOfferingRates with serviceCodes=["AmazonS3"], maxResults=5, and separately with products=["ECS"] (and products=["lambda"]), maxResults=1. Inspect the 400 ValidationException message: it quotes the bare element at 'originalRequest.<member>.1.member' instead of the bracketed list at 'baseRequest.<member>'.
3. Cause 2: POST /DescribeSavingsPlansOfferings with serviceCodes=["Z"*255], maxResults=5 - accepted, searchResults empty (correct). Then POST the same with serviceCodes=["Z"*256]: the 400 ValidationException reports "Member must have length less than or equal to 255" at 'originalRequest.serviceCodes.1.member' instead of AWS's "Member must satisfy enum value set: [...]" at 'baseRequest.serviceCodes'.
4. In every case the status (400) and shape (ValidationException) are right; only the message text diverges.
