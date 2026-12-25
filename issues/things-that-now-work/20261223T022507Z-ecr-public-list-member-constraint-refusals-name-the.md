Issue-Source: trace-sweep-divergence
Issue-Trace: create-premium-repository-name-namespace-separators
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: create-premium-repository-name-namespace-separators ecr-public-create-premium-repository-tag-count-bound ecr-public-create-premium-repository-tag-value-length-bound ecr-public-premium-repository-product-count-bounds ecr-public-create-repository-tag-count-bounds ecr-public-entitled-images-image-id-list-count-bound ecr-public-premium-repository-products-put-refused
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|CreatePremiumRepository|4xx->4xx|$.message
Issue-Key: ecr-public|CreateRepository|4xx->4xx|$.message
Issue-Key: ecr-public|DescribeEntitledImages|4xx->4xx|$.message
Issue-Key: ecr-public|PutPremiumRepositoryProducts|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 36778dbba30cfce6841bbf5af1a07c74c5567ac9

# ECR Public list-member constraint refusals name the list shape instead of the input member and drop the Member qualifier

> _Note: this issue was identified against the code base at commit `36778dbba30cfce6841bbf5af1a07c74c5567ac9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePremiumRepository

## Description
Wire replay of simparity-wire-aws-v1 against this checkout (73 fixtures, 425 steps, 331 passed, score 77.9%; emulator_up=true, bootstrap_signal=false; ecr-public IS bootstrapped as service-com-amazonaws-ecrpublic-spencerfrontendservice, so this is NOT a bootstrap gap). This issue bundles FOUR net-new causes that share ONE fault: when a LIST-typed input member violates its modelled @length (list-size) constraint, the emulator returns the correct HTTP status (400) and the correct error code (InvalidParameterException) but renders the message with (a) the list's SHAPE name in place of the input member's wire name and (b) a rule clause that drops AWS's leading "Member " qualifier and capitalises "Must". A fixer MUST close all FOUR causes below before submitting.

The general shape of AWS's message is "Invalid parameter at '<member>' failed to satisfy constraint: 'Member must have length <greater|less> than or equal to <bound>'". FIXED text: "Invalid parameter at '", "' failed to satisfy constraint: 'Member must have length greater than or equal to " / "...less than or equal to ", and the closing "'". VARIABLE parts: <member> is the WIRE member name of the list as it appears in the request's JSON body (the lowerCamel input member, e.g. marketplaceProducts / tags / imageIds), and <bound> is the modelled min or max of the list shape. Repository names, registry ids and product ids in the recordings merely fill the surrounding fixture and are not part of the template. The emulator gets status, code and envelope right; the member name and the clause prefix are what diverge.

This is DISTINCT from, and not covered by, open issue 20261216T233842Z-ecr-public-invalidparameterexception-rule-clauses-use-non-aws.md: that one covers SCALAR members (@length/@pattern on repositoryName/registryId/registryAlias/reportId), where the emulator already names the right member and the defect is the opposite (a spurious "Member " prefix). Here the member name itself is wrong and the "Member " qualifier is MISSING. None of the four fixtures/steps below is carried by that issue, so each must be closed and re-replayed on its own key.

=== Cause 1 of 4: CreatePremiumRepository.marketplaceProducts list floor (fixture create-premium-repository-name-namespace-separators, step task#2) ===
AWS: Smithy CreatePremiumRepository input member marketplaceProducts -> com.amazonaws.ecrpublic#MarketplaceProductIdList, required, @length min 1 max 5; the operation models InvalidParameterException (client, httpError 400 defaulted, "The specified parameter is invalid. Review the available parameters for the API request."). An empty marketplaceProducts list is refused 400 InvalidParameterException with message "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'Member must have length greater than or equal to 1'".
Emulator: status 400 and code InvalidParameterException are correct; the message is "Invalid parameter at 'MarketplaceProductIdList' failed to satisfy constraint: 'Must have length greater than or equal to 1'" — the member path is the list SHAPE name, and the clause reads "Must" instead of "Member must".
Why: the message is the only statement of WHICH request parameter was refused. A client or conformance suite keyed on AWS's member attribution sees a member name that does not exist in the request body and cannot map the refusal back to a field, so it cannot tell a bad marketplaceProducts list from any other 400.
Fix: the list-@length branch of the shared ecr-public input-validation renderer (the validation layer in front of the operation handlers) must report the input member's wire name, not the target list shape's name, and must emit AWS's "Member must have length ..." clause.
Traces: create-premium-repository-name-namespace-separators#task#2, create-premium-repository-name-namespace-separators#task#3, ecr-public-create-premium-repository-tag-count-bound#task#1..#3, ecr-public-create-premium-repository-tag-value-length-bound#task#1..#2, ecr-public-premium-repository-product-count-bounds#task#1..#2 (9 steps in this cluster).

=== Cause 2 of 4: CreateRepository.tags list ceiling (fixture ecr-public-create-repository-tag-count-bounds, step task#1) ===
AWS: Smithy CreateRepository input member tags -> com.amazonaws.ecrpublic#TagList, @length min 0 max 200; errors include InvalidParameterException (client, 400). More than 200 tags is refused 400 InvalidParameterException with "Invalid parameter at 'tags' failed to satisfy constraint: 'Member must have length less than or equal to 200'" — fixed text as above, variable parts the member name 'tags' and the modelled maximum 200.
Emulator: "Invalid parameter at 'TagList' failed to satisfy constraint: 'Must have length less than or equal to 200'".
Why / Fix: same as cause 1 — the ceiling branch of the same renderer, reached from CreateRepository's tags validation.
Traces: ecr-public-create-repository-tag-count-bounds#task#1.

=== Cause 3 of 4: DescribeEntitledImages.imageIds list ceiling (fixture ecr-public-entitled-images-image-id-list-count-bound, step task#2) ===
AWS: Smithy DescribeEntitledImages input member imageIds -> com.amazonaws.ecrpublic#ImageIdentifierList, @length min 1 max 100; errors include InvalidParameterException (client, 400). More than 100 image ids is refused 400 InvalidParameterException with "Invalid parameter at 'imageIds' failed to satisfy constraint: 'Member must have length less than or equal to 100'".
Emulator: "Invalid parameter at 'ImageIdentifierList' failed to satisfy constraint: 'Must have length less than or equal to 100'".
Why / Fix: same as cause 1. Note ImageIdentifierList is shared with DescribeImages and BatchDeleteImage, so attributing by shape name is structurally wrong here — the same shape must report a different member name per operation.
Traces: ecr-public-entitled-images-image-id-list-count-bound#task#2.

=== Cause 4 of 4: PutPremiumRepositoryProducts.marketplaceProducts list floor (fixture ecr-public-premium-repository-products-put-refused, step task#4) ===
AWS: Smithy PutPremiumRepositoryProducts input member marketplaceProducts -> MarketplaceProductIdList, required, @length min 1 max 5; errors include InvalidParameterException (client, 400). An empty list is refused 400 InvalidParameterException with "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'Member must have length greater than or equal to 1'".
Emulator: "Invalid parameter at 'MarketplaceProductIdList' failed to satisfy constraint: 'Must have length greater than or equal to 1'".
Why / Fix: same as cause 1.
Traces: ecr-public-premium-repository-products-put-refused#task#4.

## Evidence
Replay simparity-wire-aws-v1: steps_total 425, steps_passed 331, steps_mismatched 94, steps_errored 0, steps_blocked 0, score_pct 77.9, divergence_count 18, emulator_up true (/__admin/health 200, :39201 data listener accepts), bootstrap_signal false. All 18 clusters are service=ecr-public; 12 are marked owned_by an open issue and excluded. Every cause below is verdict=mismatch with expected_status 400 and actual_status 400 — only $.message diverges (the error code matched).

Cause 1 [mismatch] create-premium-repository-name-namespace-separators#task#2 (CreatePremiumRepository), 9 steps in cluster, divergence_key service=ecr-public|CreatePremiumRepository|status=400->400|keys=$.message:
  expected $.message "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'Member must have length greater than or equal to 1'"
  actual   $.message "Invalid parameter at 'MarketplaceProductIdList' failed to satisfy constraint: 'Must have length greater than or equal to 1'"
Cause 2 [mismatch] ecr-public-create-repository-tag-count-bounds#task#1 (CreateRepository):
  expected "Invalid parameter at 'tags' failed to satisfy constraint: 'Member must have length less than or equal to 200'"
  actual   "Invalid parameter at 'TagList' failed to satisfy constraint: 'Must have length less than or equal to 200'"
Cause 3 [mismatch] ecr-public-entitled-images-image-id-list-count-bound#task#2 (DescribeEntitledImages):
  expected "Invalid parameter at 'imageIds' failed to satisfy constraint: 'Member must have length less than or equal to 100'"
  actual   "Invalid parameter at 'ImageIdentifierList' failed to satisfy constraint: 'Must have length less than or equal to 100'"
Cause 4 [mismatch] ecr-public-premium-repository-products-put-refused#task#4 (PutPremiumRepositoryProducts):
  expected "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'Member must have length greater than or equal to 1'"
  actual   "Invalid parameter at 'MarketplaceProductIdList' failed to satisfy constraint: 'Must have length greater than or equal to 1'"

Model corroboration (smithy_query query=operation on services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): CreatePremiumRepository.marketplaceProducts -> MarketplaceProductIdList, required, @length 1..5; PutPremiumRepositoryProducts.marketplaceProducts -> MarketplaceProductIdList, required, @length 1..5; CreateRepository.tags -> TagList @length 0..200; DescribeEntitledImages.imageIds -> ImageIdentifierList @length 1..100. All four operations model InvalidParameterException (errorKind client, httpError 400 defaulted, doc "The specified parameter is invalid. Review the available parameters for the API request.").

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture create-premium-repository-name-namespace-separators step task#2 — CreatePremiumRepository with an empty marketplaceProducts list. Assert 400 / InvalidParameterException and message "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'Member must have length greater than or equal to 1'" (member is the wire member name; clause begins "Member must").
3. Cause 2: replay ecr-public-create-repository-tag-count-bounds step task#1 — CreateRepository with more than 200 tags. Assert "Invalid parameter at 'tags' failed to satisfy constraint: 'Member must have length less than or equal to 200'".
4. Cause 3: replay ecr-public-entitled-images-image-id-list-count-bound step task#2 — DescribeEntitledImages with more than 100 imageIds. Assert "Invalid parameter at 'imageIds' failed to satisfy constraint: 'Member must have length less than or equal to 100'".
5. Cause 4: replay ecr-public-premium-repository-products-put-refused step task#4 — PutPremiumRepositoryProducts with an empty marketplaceProducts list. Assert the cause-1 message.
6. Regression guard: the 331 currently passing steps must still pass — in particular the successful CreateRepository / CreatePremiumRepository / DescribeEntitledImages legs, so the attribution change must not start refusing valid input. Do NOT fix this by adding a "Member " prefix globally: open issue 20261216T233842Z-... requires the SCALAR-member clause to have NO such prefix.
