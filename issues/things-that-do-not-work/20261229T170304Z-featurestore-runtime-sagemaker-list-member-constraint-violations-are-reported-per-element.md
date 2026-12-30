Issue-Source: trace-sweep-divergence
Issue-Trace: sagemaker-featurestore-runtime-batch-write-record-target-store-and-ttl-out-of-model
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: sagemaker-featurestore-runtime-batch-write-record-target-store-and-ttl-out-of-model sagemaker-featurestore-runtime-get-record-feature-name-trailing-separator
Issue-Shape-Id: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Key: featurestore-runtime.sagemaker|BatchWriteRecord|4xx->4xx|$.message
Issue-Key: featurestore-runtime.sagemaker|GetRecord|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Trace-Services: com.amazonaws.sagemakerfeaturestoreruntime#AmazonSageMakerFeatureStoreRuntime
Issue-Commit: 5200948b8806c205a36235c0cc14b77f96f8b520

# List-member constraint violations are reported per element instead of aggregated at the list member

> _Note: this issue was identified against the code base at commit `5200948b8806c205a36235c0cc14b77f96f8b520`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
BatchWriteRecord, GetRecord

## Description
Two causes, both the same shape of defect in how a constraint violation on a LIST MEMBER is rendered into ValidationError$Message. Both must be closed before this issue is submitted.

Shared shape: AWS attributes a violation found on an element of a list to the LIST member itself, echoes the whole list value in square brackets, and nests the element's constraints inside "Member must satisfy constraint: [<constraint>, <constraint>, ...]" — listing EVERY constraint the element failed to satisfy as a comma-separated set, and echoing each modelled @pattern verbatim (anchors included). The emulator instead attributes it to the indexed element path ('<list>.<n>.member'), echoes the bare element value, emits the element constraint un-nested, and reports only ONE of the failed constraints with its pattern's leading '^' stripped.

Cause 1 of 2: BatchWriteRecord targetStores enum violation (fixture sagemaker-featurestore-runtime-batch-write-record-target-store-and-ttl-out-of-model, step task#1; the same cluster also covers step task#3).
  AWS: Smithy: BatchWriteRecordEntry$TargetStores targets TargetStores (list, @length 1..2) whose member targets the TargetStore enum with values [OnlineStore, OfflineStore]; an undeclared value is refused with ValidationError (HTTP 400). Message: "1 validation error detected: Value '[<the submitted list>]' at 'entries.<n>.member.targetStores' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [OnlineStore, OfflineStore]]". Fixed text: "validation error detected:", "at", "failed to satisfy constraint: Member must satisfy constraint:", "Member must satisfy enum value set:". Variable parts: the violation count, the submitted list value, the member path (including the entry index from the request), and the modelled enum value set.
  Emulator: HTTP 400 as well, but "1 validation error detected: Value 'ColdStore' at 'entries.1.member.targetStores.1.member' failed to satisfy constraint: Member must satisfy enum value set: [OnlineStore, OfflineStore]" — the element path instead of the list member, the bare element instead of the bracketed list, and no "Member must satisfy constraint: [...]" nesting.
  Why: a client that locates the offending request field from the message's member path is pointed at a path AWS never emits ('…targetStores.1.member'), so request-mapping and message-equality assertions written against AWS fail, and tooling that counts bracketed constraint sets sees none.
  Fix: the shared boundary constraint-validator that renders list-member violations into ValidationError$Message for this restJson1 request walk — the aggregation step, not the BatchWriteRecord handler (the boundary refuses the request before crate::state::target_stores_refusal is reached).
  Traces: sagemaker-featurestore-runtime-batch-write-record-target-store-and-ttl-out-of-model#task#1 and #task#3 (BatchWriteRecord, 400 vs 400, $.message).

Cause 2 of 2: GetRecord featureNames length+pattern violations (fixture sagemaker-featurestore-runtime-get-record-feature-name-trailing-separator, step task#1).
  AWS: Smithy: GetRecordRequest$FeatureNames targets FeatureNames (list, @length min 1, httpQuery FeatureName) whose member targets FeatureName, @length 1..64, @pattern ^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}$; a name that violates the member constraints is refused with ValidationError (HTTP 400). Message: "1 validation error detected: Value '[<the submitted list>]' at 'featureNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}]" — i.e. ALL of the element's constraints are listed, in the model's order, with the pattern echoed verbatim including its leading '^'. Fixed text as above plus "Member must have length less than or equal to" / "greater than or equal to" / "Member must satisfy regular expression pattern:"; variable parts are the submitted list value, the member path, the modelled bounds and the modelled pattern.
  Emulator: HTTP 400 with "1 validation error detected: Value 'plan_tier_' at 'featureNames.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}" — element path, bare value, only the one constraint that actually failed, no bracketed constraint set, and the pattern missing its leading '^'.
  Why: besides the member-path and wording divergence, a client that re-applies the echoed pattern gets an unanchored regex that accepts names the service rejects (a trailing separator such as "plan_tier_" passes locally), so client-side pre-validation silently disagrees with the service.
  Fix: the same shared boundary constraint-validator — list-member aggregation, full constraint-set enumeration, and verbatim pattern echo — applied to GetRecord's FeatureNames query binding.
  Traces: sagemaker-featurestore-runtime-get-record-feature-name-trailing-separator#task#1 (GetRecord, 400 vs 400, $.message).

Note: the two open issues on this service (…-putrecord-maintainability.md, …-deleterecord-validation--r2.md) concern PutRecord's offline replication duplication and DeleteRecord's EventTime typing; neither covers this message rendering.

## Evidence
Replay of trace set simparity-wire-aws-v1 (15 fixtures, 70 steps, 6 mismatched, score 91.4%); emulator up.

Cause 1 — sagemaker-featurestore-runtime-batch-write-record-target-store-and-ttl-out-of-model#task#1 (cluster also covers #task#3), BatchWriteRecord, expected 400 / actual 400, diverging key $.message:
  expected: "1 validation error detected: Value '[ColdStore]' at 'entries.1.member.targetStores' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [OnlineStore, OfflineStore]]"
  actual:   "1 validation error detected: Value 'ColdStore' at 'entries.1.member.targetStores.1.member' failed to satisfy constraint: Member must satisfy enum value set: [OnlineStore, OfflineStore]"

Cause 2 — sagemaker-featurestore-runtime-get-record-feature-name-trailing-separator#task#1, GetRecord, expected 400 / actual 400, diverging key $.message:
  expected: "1 validation error detected: Value '[plan_tier_]' at 'featureNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1, Member must satisfy regular expression pattern: ^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}]"
  actual:   "1 validation error detected: Value 'plan_tier_' at 'featureNames.1.member' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}"

Three divergences in one: (a) member path is the indexed element instead of the list member, (b) the value is the bare element instead of the bracketed list, (c) the element's constraints are not enumerated inside "Member must satisfy constraint: [...]", and the echoed @pattern loses its leading '^'.

Model grounding (smithy_query on services/service-com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime/smithy-model/com-amazonaws-sagemakerfeaturestoreruntime-amazonsagemakerfeaturestoreruntime.json):
  TargetStores: list @length 1..2, member -> TargetStore enum values [OnlineStore, OfflineStore]
  FeatureNames: list @length min 1, member -> FeatureName @length 1..64 @pattern ^[a-zA-Z0-9]([-_]*[a-zA-Z0-9]){0,63}$
  GetRecord: GET /FeatureGroup/{FeatureGroupName}, FeatureNames bound to httpQuery "FeatureName"; ValidationError httpError 400

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Cause 1: replay fixture sagemaker-featurestore-runtime-batch-write-record-target-store-and-ttl-out-of-model, step task#1 (and task#3) — POST /BatchWriteRecord with an entry whose TargetStores contains a value outside the TargetStore enum (e.g. "ColdStore"). Both sides answer 400; compare $.message.
3. Cause 2: replay fixture sagemaker-featurestore-runtime-get-record-feature-name-trailing-separator, step task#1 — GET /FeatureGroup/{FeatureGroupName}?RecordIdentifierValueAsString=…&FeatureName=plan_tier_ (a name with a trailing separator, which the modelled pattern rejects). Both sides answer 400; compare $.message.
4. Both steps report verdict=mismatch with diverging key $.message only.
