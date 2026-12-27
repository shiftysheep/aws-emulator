Issue-Source: trace-sweep-divergence
Issue-Trace: ecr-public-premium-repository-product-id-pattern
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ecr-public-premium-repository-product-id-pattern
Issue-Shape-Id: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Key: ecr-public|CreatePremiumRepository|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Trace-Services: com.amazonaws.ecrpublic#SpencerFrontendService
Issue-Commit: 17e8f7ca475d3f02dc2be8f5e9136b692dd81587

# ECR Public CreatePremiumRepository duplicate-product-id refusal uses non-AWS constraint clause

> _Note: this issue was identified against the code base at commit `17e8f7ca475d3f02dc2be8f5e9136b692dd81587`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreatePremiumRepository

## Description
Wire replay of simparity-wire-aws-v1 against this checkout (73 fixtures, 425 steps, 364 passed, score 85.6%; emulator_up=true, bootstrap_signal=false). ecr-public IS stood up (bootstrap pending list is empty; the service answers on the data listener and returns a modelled 400 InvalidParameterException), so this is a fidelity defect, not a bootstrap gap. This issue carries ONE net-new cause; the other six ecr-public clusters in this replay are marked owned_by open issue 20261216T233842Z-ecr-public-invalidparameterexception-rule-clauses-use-non-aws.md and are excluded.

=== Cause 1 of 1: CreatePremiumRepository duplicate marketplaceProducts entries are refused with a rule clause AWS does not use (fixture ecr-public-premium-repository-product-id-pattern, step task#2) ===
AWS: Smithy CreatePremiumRepository input member marketplaceProducts -> com.amazonaws.ecrpublic#MarketplaceProductIdList, required, @length min 1 max 5, member target MarketplaceProductId (@length 1..255, @pattern ^[A-Za-z0-9_-]+$); the operation models InvalidParameterException (client, httpError 400 defaulted, "The specified parameter is invalid. Review the available parameters for the API request."). The list carries NO @uniqueItems trait, so the duplicate-entry rule is recorded behavior only: the recording shows AWS refusing a CreatePremiumRepository whose marketplaceProducts list repeats a product id with HTTP 400, error code InvalidParameterException and message "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'must not contain duplicates. Remove the duplicate product IDs and retry.'". In that message the FIXED text is "Invalid parameter at '", "' failed to satisfy constraint: '" and the whole rule clause "must not contain duplicates. Remove the duplicate product IDs and retry." including its terminating period and the remediation sentence; the only VARIABLE part is the member name, taken from the request's offending input member (here marketplaceProducts). The recorded product-id values themselves merely fill the request and are not part of the message.
Emulator: status 400 and error code InvalidParameterException are correct, and the member attribution 'marketplaceProducts' is correct, but the rule clause is rendered as "Member must not contain duplicate product IDs" — it prefixes a spurious "Member " qualifier, rephrases AWS's "must not contain duplicates" as "must not contain duplicate product IDs", and drops the remediation sentence "Remove the duplicate product IDs and retry." entirely.
Why: the message body is the only statement of WHY the request was refused; a client or conformance suite that matches AWS's clause to distinguish a duplicate-entry refusal from the other 400-class refusals this operation models (InvalidTagParameterException, LimitExceededException, RepositoryAlreadyExistsException, ValidationException, or a plain malformed-member InvalidParameterException) extracts nothing and cannot surface AWS's remediation instruction to the caller.
Fix: the duplicate-entry branch of the ecr-public input-validation layer that renders InvalidParameterException for CreatePremiumRepository.marketplaceProducts (the validation layer in front of the operation handler, the same renderer the related open issue faults for @length/@pattern clauses) must emit AWS's clause verbatim, with no "Member " qualifier and including the trailing remediation sentence. Related but DISTINCT: 20261216T233842Z-ecr-public-invalidparameterexception-rule-clauses-use-non-aws.md reports the "Member " qualifier and quoted-pattern wording for scalar @length/@pattern clauses on other operations; it does not carry this fixture/step nor the duplicate-list clause, so this cause must be closed and re-replayed on its own key.
Traces: ecr-public-premium-repository-product-id-pattern#task#2.

## Evidence
Replay simparity-wire-aws-v1 against this checkout: steps_total 425, steps_passed 364, steps_mismatched 61, steps_errored 0, steps_blocked 0, score_pct 85.6, divergence_count 7, emulator_up true (/__admin/health 200, data listener accepts), bootstrap_signal false. All 7 clusters are service=ecr-public; 6 are marked owned_by 20261216T233842Z-ecr-public-invalidparameterexception-rule-clauses-use-non-aws.md and excluded, leaving this one net-new cluster. No cluster carries a stub_path.

Cause 1 [verdict=mismatch] ecr-public-premium-repository-product-id-pattern#task#2 (CreatePremiumRepository), affected_count 1, expected_status 400 -> actual_status 400, diverging key $.message only:
  expected $.message "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'must not contain duplicates. Remove the duplicate product IDs and retry.'"
  actual   $.message "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'Member must not contain duplicate product IDs'"
  divergence_key: service=ecr-public|CreatePremiumRepository|status=400->400|keys=$.message

Model corroboration (smithy_query on services/service-com-amazonaws-ecrpublic-spencerfrontendservice/smithy-model/com-amazonaws-ecrpublic-spencerfrontendservice.json): CreatePremiumRepository input marketplaceProducts -> MarketplaceProductIdList, required, @length 1..5, member MarketplaceProductId @length 1..255 @pattern ^[A-Za-z0-9_-]+$, NO @uniqueItems trait; errors InvalidParameterException / InvalidTagParameterException / LimitExceededException / RepositoryAlreadyExistsException / TooManyTagsException / UnsupportedCommandException / ValidationException (all client, httpError 400 defaulted) and ServerException (server, 500). InvalidParameterException doc: "The specified parameter is invalid. Review the available parameters for the API request."

## Steps to Reproduce
1. Clone this checkout, build and boot the emulator, then replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
2. Replay fixture ecr-public-premium-repository-product-id-pattern, step task#2 — CreatePremiumRepository with a valid repositoryName and a marketplaceProducts list (within the modelled 1..5 size bound) whose entries repeat the same product id.
3. Assert HTTP 400 with error code InvalidParameterException (already correct) AND body $.message exactly "Invalid parameter at 'marketplaceProducts' failed to satisfy constraint: 'must not contain duplicates. Remove the duplicate product IDs and retry.'" — the member name is taken from the request's offending member; the rule clause, its period and the remediation sentence are fixed text and must appear verbatim, with no leading "Member ".
4. Regression guard: the 364 currently passing steps must still pass — in particular the successful CreatePremiumRepository leg for a marketplaceProducts list with distinct ids, so the wording change must not start refusing valid input.
