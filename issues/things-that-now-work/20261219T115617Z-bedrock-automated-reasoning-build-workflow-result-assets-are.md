Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.build-quality-report-names-disjoint-rule-sets-and-unused-values bedrock.quality-report-names-unused-types-values-and-disjoint-rule-sets bedrock.ingest-content-composes-into-supplied-definition bedrock.ingest-content-with-existing-definition-merges-new-rules bedrock.refine-policy-repair-annotations-over-bound-rejected
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.build-quality-report-names-disjoint-rule-sets-and-unused-values|run#17|AssertionError|assert unused_values == {("Beverage", "COFFEE"), ("Beverage", "JUICE")}, (
Issue-Key: bedrock.quality-report-names-unused-types-values-and-disjoint-rule-sets|run#23|AssertionError|assert unused_values == want_values, f"unusedTypeValues {unused_values!r}, expected {want_values!r}"
Issue-Key: bedrock.ingest-content-composes-into-supplied-definition|run#19|AssertionError|assert overdue_vars, (
Issue-Key: bedrock.ingest-content-with-existing-definition-merges-new-rules|run#31|AssertionError|assert added, "the merged definition adds no variable from the new document"
Issue-Key: bedrock.refine-policy-repair-annotations-over-bound-rejected|run#16|AssertionError|assert names == expected, f"the built definition holds variables {names!r}, expected {expected!r}"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: 39b910122afa2953d0f7d004d1fce4a35f8a6161

# Bedrock automated-reasoning build-workflow result assets are not derived from the build's input: quality report over-reports unused type values, INGEST_CONTENT extracts nothing, REFINE_POLICY drops repair annotations (3 causes)

> _Note: this issue was identified against the code base at commit `39b910122afa2953d0f7d004d1fce4a35f8a6161`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetAutomatedReasoningPolicyBuildWorkflowResultAssets

## Description
Three net-new root causes in how a completed automated-reasoning build composes its POLICY_DEFINITION and QUALITY_REPORT assets. All three must be closed before submitting. The open issue 20261216T195316Z-bedrock-automated-reasoning-policies-build-workflow-validation-progression.md covers start-time validation, workflow progression, ARN handling and delete semantics; it does not cover the content of a completed build's assets, which is what diverges here.

Cause 1 of 3: the QUALITY_REPORT lists the values of an unused type in unusedTypeValues as well as the type in unusedTypes.
AWS: the two members partition the finding (Smithy: AutomatedReasoningPolicyDefinitionQualityReport.unusedTypes - "custom types that are defined but not referenced by any variables or rules"; unusedTypeValues (AutomatedReasoningPolicyDefinitionTypeValuePairList) - "type values that are defined but never used in any rules"). A type no variable uses is reported once, by name, in unusedTypes; unusedTypeValues names only the individual values of types that ARE in use but whose value a rule never mentions. Each entry is a {typeName, valueName} pair taken from the definition that was built.
Emulator: the report lists the unused type by name AND every one of its values as unusedTypeValues pairs, so the value list is the union of "unused values of used types" and "all values of unused types".
Why: a client cleaning up a definition from the report deletes or re-authors values it has already been told to drop with the whole type, and the counts it derives from unusedTypeValues are wrong; the two members stop being a partition.
Fix: the QUALITY_REPORT derivation in the build-workflow asset producer (exclude types already reported in unusedTypes when collecting unusedTypeValues).
Traces: bedrock.build-quality-report-names-disjoint-rule-sets-and-unused-values, bedrock.quality-report-names-unused-types-values-and-disjoint-rule-sets

Cause 2 of 3: an INGEST_CONTENT build completes without extracting anything from the ingested document.
AWS: INGEST_CONTENT derives policy elements from the supplied natural-language documents and composes them on top of any policyDefinition supplied with the request or already on the policy - the completed build's POLICY_DEFINITION asset keeps the supplied types, variables and rules and additionally carries variables and rules that encode the concepts stated in the document (documented behavior, https://docs.aws.amazon.com/bedrock/latest/userguide/create-automated-reasoning-policy.html; the model itself does not constrain the extracted content, so the requirement is only that the document contributes at least one new variable and at least one rule using it).
Emulator: the build reaches COMPLETED and the POLICY_DEFINITION asset is exactly the definition that was supplied - the document contributes no variable and no rule (one check saw only the two starting variables ['borrowerTier', 'loanPeriodDays']; the other saw no added variable at all).
Why: document ingest is the whole point of INGEST_CONTENT; a client gets a successful build whose result is its own input, so no policy can ever be authored from documents and any pipeline that reads back the merged definition sees silent data loss rather than a failure.
Fix: the INGEST_CONTENT path of the build-workflow executor (document extraction and its merge into the supplied/existing policy definition).
Traces: bedrock.ingest-content-composes-into-supplied-definition, bedrock.ingest-content-with-existing-definition-merges-new-rules

Cause 3 of 3: a REFINE_POLICY build ignores the repair annotations it was started with.
AWS: the annotations in sourceContent.workflowContent.policyRepairAssets.annotations are applied to the policy definition the build produces - an addVariable annotation makes that variable part of the completed build's POLICY_DEFINITION asset, alongside the seed definition's own variables (Smithy: AutomatedReasoningPolicyAnnotationList is the repair-content annotation list; the start-time length bound on it is enforced, and that part already behaves correctly).
Emulator: the build completes but its POLICY_DEFINITION holds only the seed definition's variables - every annotated variable is dropped.
Why: a client that repairs a policy by submitting annotations is told the build COMPLETED while none of its edits were applied, so the repair loop can never converge and the client believes state it cannot read back.
Fix: the REFINE_POLICY path of the build-workflow executor (apply policyRepairAssets.annotations to the definition it emits).
Traces: bedrock.refine-policy-repair-annotations-over-bound-rejected

## Evidence
Cause 1: for a definition with types Beverage(TEA, COFFEE, JUICE) used by variable drink and Lane(EXPRESS, STANDARD) used by nothing, and rules naming only TEA, the report's unusedTypeValues were [('Beverage','COFFEE'), ('Beverage','JUICE'), ('Lane','EXPRESS'), ('Lane','STANDARD')], expected [('Beverage','COFFEE'), ('Beverage','JUICE')] with unusedTypes ['Lane']. The second check, over LoyaltyTier/WrapStyle, reports the same shape of divergence: unusedTypeValues [('LoyaltyTier','LAPSED'), ('LoyaltyTier','STANDARD'), ('WrapStyle','PLAIN'), ('WrapStyle','RIBBON')], expected [('LoyaltyTier','LAPSED'), ('LoyaltyTier','STANDARD')].
Cause 2: INGEST_CONTENT of a plain-text document about overdue library items, started beside a starting definition, ended COMPLETED; the POLICY_DEFINITION asset's variables were exactly the two supplied ones ('no added variable carries the document's overdue concept; built variables [borrowerTier, loanPeriodDays]'). The merge check against an existing definition reports 'the merged definition adds no variable from the new document'.
Cause 3: REFINE_POLICY started with two addVariable annotations (perk000, perk001) over a seed definition holding guestCount ended COMPLETED, and the built definition's variables were ['guestCount'], expected ['guestCount', 'perk000', 'perk001']. The over-bound rejection in the same check (2x the modelled annotation-list maximum -> ValidationException) passed.

## Steps to Reproduce
Cause 1: CreateAutomatedReasoningPolicy; StartAutomatedReasoningPolicyBuildWorkflow(buildWorkflowType=IMPORT_POLICY) with a definition containing one type used by a variable (with values no rule names) and one type no variable uses; wait for COMPLETED; GetAutomatedReasoningPolicyBuildWorkflowResultAssets(assetType=QUALITY_REPORT) and compare unusedTypes against unusedTypeValues.
Cause 2: CreateAutomatedReasoningPolicy; StartAutomatedReasoningPolicyBuildWorkflow(buildWorkflowType=INGEST_CONTENT, sourceContent={policyDefinition: <seed>, workflowContent.documents: [{document: <txt bytes stating rules>, documentContentType: 'txt', documentName: ...}]}); wait for COMPLETED; GetAutomatedReasoningPolicyBuildWorkflowResultAssets(assetType=POLICY_DEFINITION) and look for variables/rules derived from the document.
Cause 3: CreateAutomatedReasoningPolicy; StartAutomatedReasoningPolicyBuildWorkflow(buildWorkflowType=REFINE_POLICY, sourceContent={policyDefinition: {variables:[guestCount], rules:[...]}, workflowContent.policyRepairAssets.annotations: [{addVariable: {name: 'perk000', type: 'BOOL', description: ...}}, {addVariable: {name: 'perk001', ...}}]}); wait for COMPLETED; GetAutomatedReasoningPolicyBuildWorkflowResultAssets(assetType=POLICY_DEFINITION) and list its variables.
