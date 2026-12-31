Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock.ingest-content-composes-into-supplied-definition bedrock.ingest-content-with-existing-definition-merges-new-rules
Issue-Shape-Id: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Key: bedrock.ingest-content-composes-into-supplied-definition|run#19|AssertionError|assert overdue_vars, (
Issue-Key: bedrock.ingest-content-with-existing-definition-merges-new-rules|run#31|AssertionError|assert added, "the merged definition adds no variable from the new document"
Issue-Finder-Service: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Trace-Services: com.amazonaws.bedrock#AmazonBedrockControlPlaneService
Issue-Commit: fafbb986658609baf3362f3425358b05882afecc

# bedrock: an INGEST_CONTENT automated-reasoning build workflow completes but derives nothing from its source documents

> _Note: this cause was identified against the code base at commit `fafbb986658609baf3362f3425358b05882afecc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

> _Provenance: this was cause 1 of 2 of `20261230T141231Z-bedrock-2-net-new-causes-an-ingest-content.md`. Cause 2 of that issue (`CreateModelInvocationJob` storing `inputDataConfig`/`outputDataConfig` without the bucket-owning account, so `s3BucketOwner` was absent from every later read) is fixed and that report now sits under `issues/things-that-now-work/`; this cause is unfixed and is re-filed here so it is not recorded as working. Both of its `Issue-Key` lines and both of its trace ids moved with it._

## Operation
StartAutomatedReasoningPolicyBuildWorkflow (`buildWorkflowType=INGEST_CONTENT`) / GetAutomatedReasoningPolicyBuildWorkflowResultAssets (`assetType=POLICY_DEFINITION`)

## Description
AWS: the Smithy model binds `StartAutomatedReasoningPolicyBuildWorkflow` with the `INGEST_CONTENT` member of `AutomatedReasoningPolicyBuildWorkflowType` and `sourceContent` `AutomatedReasoningPolicyBuildWorkflowSource {policyDefinition, workflowContent.documents[] = AutomatedReasoningPolicyBuildWorkflowDocument {document, documentContentType, documentName, documentDescription}}`. The operation "initiates the process of analyzing source documents and generating policy rules, variables, and types", a document's `document` is "the actual content of the source document that will be analyzed to extract policy rules and concepts", and the definition the build publishes carries `rules` that are "the formal logic rules extracted from the source document" beside `variables` that "represent concepts in the policy". Recorded behaviour: a completed INGEST_CONTENT build returns the supplied definition with every supplied type, variable and rule preserved AND at least one new variable drawn from the document's subject matter plus at least one new rule whose expression references the added variable(s). AWS docs: https://docs.aws.amazon.com/bedrock/latest/userguide/create-automated-reasoning-policy.html

Emulator: the build reaches `COMPLETED` and the `POLICY_DEFINITION` asset contains only what the request supplied. In the compose check the built variables are exactly the two supplied ones (`borrowerTier`, `loanPeriodDays`), with nothing carrying the ingested document's subject concept and no rule added that uses one; in the merge check the merged definition's variable set equals the pre-existing set exactly, and likewise no rule is added. The composition the build publishes is `built_policy_definition` in `services/service-com-amazonaws-bedrock-amazonbedrockcontrolplaneservice/src/state/policy_ingestion.rs`, which composes only the repair annotations a start carried; the documents the start carried are stored (they are published as `SOURCE_DOCUMENT` result assets) and never read.

Why: INGEST_CONTENT is the whole point of handing a document to the policy builder. A client that submits a document, polls to `COMPLETED` and reads the asset back is told the ingestion succeeded while the policy gained nothing from the document, so the author's source material silently disappears and a policy built this way enforces none of the ingested rules. The failure is indistinguishable from success.

The ONE blocker, for whoever picks this up: AWS performs this translation with a language model that analyses the document's MEANING, and this emulator has no model runtime. No maintained crates.io crate translates natural language into formal logic offline — the model-backed runtimes need weights that cannot be fetched here, and the rule-based NLP crates need built artifacts that are downloaded rather than vendored. A fix attempt that derived the elements from the document's own words (sentence splitting plus the crate's existing Snowball stemming, published English function words and condition/comparative word tables, as `src/state/policy_translation.rs` reads a test's prose) was submitted and REFUSED by the merge gate's code reviewer as the "Outcomes no engine produced" antipattern — "nothing here analysed anything, so a completed INGEST_CONTENT build publishes a POLICY_DEFINITION whose 'formal logic rules extracted from the source document' no engine extracted" — with the permitted exits named as publishing the definition the build ran on unchanged (what the code does today) or answering the build's modelled failure state. Answering the start with a 501, or failing a build the recording serves with a 200, is a re-worded refusal rather than a fix, and would also break the other recorded units that poll this build to `COMPLETED`. So this cause is gated on an in-process language-model runtime; the crate is otherwise ready for it — `state/policy_ingestion.rs` is the one place a derived element would be composed into the definition the build publishes, and `state/policy_repair.rs`'s `ingestContent` and `addRuleFromNaturalLanguage` annotations are no-ops for the same reason and would be served by the same capability.

Traces: bedrock.ingest-content-composes-into-supplied-definition, bedrock.ingest-content-with-existing-definition-merges-new-rules

## Evidence
Both checks pass every preservation assertion and fail only the document-derived additions:
  bedrock.ingest-content-composes-into-supplied-definition: AssertionError at check line 160 — "no added variable carries the document's overdue concept; built variables ['borrowerTier', 'loanPeriodDays']" (the two variables the request supplied; the ingested document is about overdue library items).
  bedrock.ingest-content-with-existing-definition-merges-new-rules: AssertionError at check line 171 — "the merged definition adds no variable from the new document" (the merged definition's variable set minus the pre-existing set is empty; the ingested document is a set of bicycle-room rules).
In both cases the build settled `COMPLETED` and `GetAutomatedReasoningPolicyBuildWorkflowResultAssets(assetType=POLICY_DEFINITION)` answered 200.

## Steps to Reproduce
1. Boot the emulator.
2. `CreateAutomatedReasoningPolicy`, then `StartAutomatedReasoningPolicyBuildWorkflow` with `buildWorkflowType=INGEST_CONTENT` and `sourceContent={policyDefinition: <a definition with some types/variables/rules>, workflowContent: {documents: [{document: <prose stating a rule about a new concept>, documentContentType: 'txt', documentName: ..., documentDescription: ...}]}}`.
3. Poll `GetAutomatedReasoningPolicyBuildWorkflow` until `COMPLETED`, then call `GetAutomatedReasoningPolicyBuildWorkflowResultAssets(assetType=POLICY_DEFINITION)`. Observe the asset holds only the supplied types, variables and rules — no variable drawn from the document and no rule referencing one.
4. Repeat with a policy created from a definition and that definition read back through `ExportAutomatedReasoningPolicyVersion` as `sourceContent.policyDefinition`, for the merge case.
