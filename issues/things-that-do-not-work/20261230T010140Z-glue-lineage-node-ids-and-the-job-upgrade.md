Issue-Source: trace-sweep-divergence
Issue-Trace: glue-lineage-run-event-builds-dataset-graph
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-lineage-run-event-builds-dataset-graph glue-job-upgrade-analysis-observe-stop
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetLineageNode|2xx->2xx|$.Id
Issue-Key: glue|GetLineageNode|2xx->2xx|$.UpstreamNodes[*].Id
Issue-Key: glue|GetJobUpgradeAnalysis|2xx->2xx|$.resultPath
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365

# Glue lineage node ids and the job-upgrade-analysis resultPath are minted in non-recorded forms

> _Note: this issue was identified against the code base at commit `fc6038e2c4846de9d58d6b5e6f77bcb1d9c30365`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLineageNode

## Description
Three 200-status reads answer with values the emulator derived itself in a form that does not satisfy the shape the recording asserts for that member. The fixtures do not pin these members' literal values — they pin their SHAPE (the replay renders the expected side as '<shaped-not-asserted>') — so these are issued-FORM divergences, not per-run value differences: the emulator's value is rejected because its grammar is wrong, not because the run produced a different id. Three causes, all in how the glue crate synthesizes derived values.

Note on neighbouring issues: resolved issue 20261227T170335Z-glue-lineage-node-reads-omit-members-and-lineage.md covered the OMITTED members of these same lineage reads (CreatedAt/UpdatedAt/FormsOutput) and explicitly declined $.Id/$.UpstreamNodes[*].Id as "per-run generated identifiers"; those omissions are now served, which is why these two clusters remain with an EMPTY owned_by. Resolved issue 20261225T143226Z-glue-mints-run-ids-node-ids-bookmarks-and.md established that this exact signal (a value_mismatch against a shape-only assertion on a generated handle) is an issued-form defect and fixed it for workflow graph nodes, data quality run ids and SourceControlDetails$LastSyncTimestamp — it did not cover lineage node ids or resultPath and carries neither replay key. Resolved issue 20261225T063257Z-glue-job-upgrade-analysis-reads-omit-members-and.md covered omitted upgrade-analysis members, not the form of resultPath. Open issue 20261216T225108Z-glue-getlineagenode-stub.md was filed when GetLineageNode was an unimplemented scaffold; the operation now answers 200, so it does not describe this. No open issue carries these keys.

Cause 1 of 3 — GetLineageNode mints lineage node Ids outside the form the service issues (fixture glue-lineage-run-event-builds-dataset-graph, step task#3, keys $.Id and $.UpstreamNodes[0].Id).
AWS: Smithy (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json): GetLineageNode -> GetLineageNodeResponse {Id @required targeting LineageNodeId @length 1..36, TypeName @required, SourceIdentifier, EventTimestamp, Name, Description, UpstreamNodes targeting LineageNodeReferenceList, DownstreamNodes, FormsOutput}; errors AccessDeniedException, EntityNotFoundException, InternalServiceException, InvalidInputException, ThrottlingException (all client, httpError 400). The model states only the 1..36 length ceiling, so the issued grammar is recorded behavior only: the recording pins a shape for Id and for each UpstreamNodes[].Id rather than the literal value, and a hyphenated 8-4-4-4-12 UUID does not satisfy it. The same reference id must be served for the same node under both the node's own read and every reference to it from a neighbour.
Emulator: emits a hyphenated 36-character UUID for the node's own Id and for the Id of each entry in UpstreamNodes (this run: Id '5b506121-86d5-4ef2-b487-dc4a464ba1e8', UpstreamNodes[0].Id '8d201f65-b3a8-4fa7-8d1c-3c5e90c8fa9f' — those literals are this run's values filling the template, not the requirement; the requirement is the grammar).
Why: a lineage client keys graph nodes by Id and re-reads a neighbour by the Id published in UpstreamNodes/DownstreamNodes. Handed an identifier of a class Glue never issues, a client that validates the id before correlating nodes (or that round-trips it into a subsequent GetLineageNode) rejects or mis-keys every node in the graph, and a test that pins node-id shape passes against AWS and fails here.
Fix: the glue lineage node-id mint in the service's lineage state (the generator the PostLineageEvent write uses to label a node), and the GetLineageNode handler's projection of that id into both $.Id and the LineageNodeReference entries, so one node keeps one id across both.
Traces: glue-lineage-run-event-builds-dataset-graph#task#3.

Cause 2 of 3 — the same off-form mint reaches the upstream reference list of the job-node read (fixture glue-lineage-run-event-builds-dataset-graph, step task#4, key $.UpstreamNodes[0].Id).
AWS: Smithy as above — UpstreamNodes targets LineageNodeReferenceList (@length 0..250) whose entries carry the referenced node's Id; recorded behavior only for the id's grammar, which the recording asserts as a shape the emulator's value does not match.
Emulator: serves a hyphenated UUID here too (this run '93724f8d-e9d0-48f5-b5d3-169e5dd7c0ce'), on a different read of the same graph than Cause 1, so the defect is in every reference the graph publishes rather than in one node's own id.
Why: the upstream/downstream reference lists are how a consumer walks the graph; if their ids are of a class the service never issues, graph traversal is unusable even when the node bodies themselves are correct.
Fix: same component as Cause 1 — the lineage node-id mint and the reference-list projection in the GetLineageNode handler.
Traces: glue-lineage-run-event-builds-dataset-graph#task#4.

Cause 3 of 3 — GetJobUpgradeAnalysis publishes a resultPath whose form is the emulator's own (fixture glue-job-upgrade-analysis-observe-stop, step task#10; the cluster also covers step task#13).
AWS: Smithy: GetJobUpgradeAnalysis {analysisId @required @length 39 @pattern ^ja-[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$, jobName @required} -> GetJobUpgradeAnalysisResponse {jobName @required, analysisId @required, status @required, sourceVersion, targetVersion @required, analysisType, autoUpgradeEvaluationSummary, errorMessage, autoUpgradeEligibilitySummary}; errors AccessDeniedException, EntityNotFoundException, InternalServiceException, InvalidInputException, OperationNotSupportedException. The on-disk model does NOT declare a resultPath member at all, so for this member the recording is the only reference (the same situation as SourceControlDetails$LastSyncTimestamp in resolved issue 20261225T143226Z): recorded behavior only — the 200 body carries resultPath, and the recording pins its shape, which the emulator's value does not satisfy. Hypothesis: the recorded form is the analysis result prefix WITHOUT a trailing path separator, matching the way this service reports other object prefixes (the catalog-lineage dataset SourceIdentifier is recorded as 's3://<bucket>/<prefix>' with no trailing slash); the emulator appends one.
Emulator: returns an s3 URI it composes itself from the Glue assets bucket name, an 'upgrade-analysis' segment and the analysis id, ending in a path separator — this run 's3://aws-glue-assets-000000000000-us-west-2/upgrade-analysis/ja-37fa1bd1-e370-4bb9-a298-e70241f5227b/'. The account id, region and analysis id in that string are this run's values; the divergence is the composed form, not those values.
Why: a client reads resultPath to fetch the upgrade analysis artifacts (it concatenates the prefix with an object key, or lists the prefix). A prefix published in a different form than the service publishes it produces a double separator or an unlistable key, so the analysis output cannot be retrieved even though the analysis itself reports a terminal status.
Fix: the glue GetJobUpgradeAnalysis handler's projection of the analysis result location (the upgrade-analysis state's result-prefix derivation).
Traces: glue-job-upgrade-analysis-observe-stop#task#10 and #task#13.

## Evidence
Trace set simparity-wire-aws-v1 replayed against the emulator built from this checkout (emulator_up true, bootstrap_signal false, 3133 steps, score 90.4%). All three clusters below are service=glue, verdict=mismatch, expected_status 200 / actual_status 200, stub_path EMPTY and owned_by EMPTY — i.e. not blocked by an unimplemented operation and not owned by any open issue.

1. divergence_key service=glue|GetLineageNode|status=200->200|keys=$.Id,$.UpstreamNodes[0].Id — fixture glue-lineage-run-event-builds-dataset-graph, step task#3, affected_count 1:
   $.Id: value_mismatch (expected '<shaped-not-asserted>', got '5b506121-86d5-4ef2-b487-dc4a464ba1e8')
   $.UpstreamNodes[0].Id: value_mismatch (expected '<shaped-not-asserted>', got '8d201f65-b3a8-4fa7-8d1c-3c5e90c8fa9f')

2. divergence_key service=glue|GetLineageNode|status=200->200|keys=$.UpstreamNodes[0].Id — fixture glue-lineage-run-event-builds-dataset-graph, step task#4, affected_count 1:
   $.UpstreamNodes[0].Id: value_mismatch (expected '<shaped-not-asserted>', got '93724f8d-e9d0-48f5-b5d3-169e5dd7c0ce')

3. divergence_key service=glue|GetJobUpgradeAnalysis|status=200->200|keys=$.resultPath — fixture glue-job-upgrade-analysis-observe-stop, step task#10, affected_count 2 (affected: glue-job-upgrade-analysis-observe-stop#task#10, glue-job-upgrade-analysis-observe-stop#task#13):
   $.resultPath: value_mismatch (expected '<shaped-not-asserted>', got 's3://aws-glue-assets-000000000000-us-west-2/upgrade-analysis/ja-37fa1bd1-e370-4bb9-a298-e70241f5227b/')

Reading of the expected side: '<shaped-not-asserted>' is the replay's rendering of a member whose LITERAL value the fixture does not assert but whose SHAPE it does. A value_mismatch against it therefore reports that the emulator's value failed the recorded shape class, not that two runs produced different ids — the same signal that resolved issue 20261225T143226Z-glue-mints-run-ids-node-ids-bookmarks-and.md was filed and fixed on for Workflow.Graph.Nodes[*].UniqueId ('a bare 32-character lowercase hex digest' against the asserted shape) and StartDataQualityRulesetEvaluationRun RunId. Members whose shape the emulator DOES satisfy do not appear as divergences anywhere in this corpus, so the placeholder is not a blanket mismatch.

Smithy cross-check (services/service-com-amazonaws-glue-awsglue/smithy-model/com-amazonaws-glue-awsglue.json):
  - GetLineageNodeResponse.Id -> LineageNodeId, @required, @length 1..36; UpstreamNodes -> LineageNodeReferenceList @length 0..250. No pattern or format trait constrains the id, hence 'recorded behavior only' for its grammar.
  - GetJobUpgradeAnalysisResponse declares jobName, analysisId, status, sourceVersion, targetVersion, analysisType, autoUpgradeEvaluationSummary, errorMessage, autoUpgradeEligibilitySummary — and NO resultPath member, while the recorded 200 body carries one.

The node ids, analysis id, account id and region quoted above are this run's generated values and are not part of the requirement; the requirement is the issued form of each member.

## Steps to Reproduce
1. Clone this repository, build and boot the emulator from the checkout, and replay trace set simparity-wire-aws-v1.
2. Replay fixture glue-lineage-run-event-builds-dataset-graph end to end. It posts OpenLineage run events and then reads the resulting graph: step task#3 reads the dataset node, step task#4 reads the job node.
   - At task#3 read the 200 body's $.Id and $.UpstreamNodes[0].Id; at task#4 read $.UpstreamNodes[0].Id.
   - Observe each is a hyphenated 8-4-4-4-12 UUID, which the recording's asserted shape for a Glue lineage node id does not accept.
3. Replay fixture glue-job-upgrade-analysis-observe-stop. Step task#10 (and again at step task#13) calls GetJobUpgradeAnalysis with the analysisId returned by StartJobRunUpgradeAnalysis.
   - Read the 200 body's $.resultPath and observe it is an emulator-composed s3 URI ending in a path separator, which the recording's asserted shape for that member does not accept.
4. Compare each of those members against the recording: in all three clusters the status matches (200) and only the issued FORM of the derived value diverges.
5. Re-replay all three bindings after a fix: glue-lineage-run-event-builds-dataset-graph#task#3, glue-lineage-run-event-builds-dataset-graph#task#4 and glue-job-upgrade-analysis-observe-stop#task#10 (which also covers task#13).
