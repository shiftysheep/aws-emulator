Issue-Source: trace-sweep-divergence
Issue-Trace: glue-lineage-run-event-builds-dataset-graph
Issue-Step: task#3
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-lineage-run-event-builds-dataset-graph
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetLineageNode|2xx->2xx|$.CreatedAt
Issue-Key: glue|GetLineageNode|2xx->2xx|$.FormsOutput[*]
Issue-Key: glue|GetLineageNode|2xx->2xx|$.Id
Issue-Key: glue|GetLineageNode|2xx->2xx|$.UpdatedAt
Issue-Key: glue|GetLineageNode|2xx->2xx|$.UpstreamNodes[*].Id
Issue-Key: glue|PostLineageEvent|4xx->4xx|$.Message
Issue-Key: glue|GetLineageNode|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 0761abd0a306ff8eae0247060a1dc3157ac6b4a7

# Glue lineage node reads omit members and lineage refusals are emulator-authored

> _Note: this issue was identified against the code base at commit `0761abd0a306ff8eae0247060a1dc3157ac6b4a7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetLineageNode

## Description
The lineage surface is now answering (the op is no longer a stub - the replay reports these clusters with an empty stub_path), but every lineage read and both lineage refusals diverge from the recording. Note: open issue 20261216T225108Z-glue-getlineagenode-stub.md was filed when GetLineageNode was an unimplemented scaffold; it does not carry these replay keys and does not cover the divergences below.

Cause 1 of 4: dataset lineage nodes come back without their timestamps or their form output (fixture glue-lineage-run-event-builds-dataset-graph, step task#3; same cause also at step task#5).
AWS: Smithy: GetLineageNode -> GetLineageNodeResponse {Id (required), TypeName (required), SourceIdentifier, EventTimestamp, Name, Description, UpstreamNodes, DownstreamNodes, FormsOutput}. The on-disk model declares no CreatedAt/UpdatedAt, so for those two members this is recorded behavior only: the recording shows the 200 body carrying both CreatedAt and UpdatedAt timestamps, and FormsOutput holding one entry {TypeName: 'Dataset', Content: '{}'} for a dataset node.
Emulator: returns neither CreatedAt nor UpdatedAt, and returns no FormsOutput entry for dataset nodes.
Why: a lineage client walking the graph has no creation/update time for a node and no form payload to read the node's typed attributes from, so a dataset node that exists in AWS's graph is unusable in the emulator's.
Fix: the GetLineageNode handler's node-projection (the lineage node state it reads and the members it emits).
Traces: glue-lineage-run-event-builds-dataset-graph#task#3 and #task#5.

Cause 2 of 4: Job and JobRun lineage forms carry emulator-authored Content documents (fixture glue-lineage-run-event-builds-dataset-graph, step task#4).
AWS: recorded behavior shows the Job form's Content as a JSON document holding only the latest run reference ({"latestRunId": "<job id>/<run id>"}), and the JobRun form's Content holding {"endTime", "job": {"id"}, "status"} with endTime as a second-precision UTC instant.
Emulator: adds keys AWS does not put there - the Job form gains "id" and "name", the JobRun form gains "jobRunId", "jobRunSourceIdentifier" and a nested "Job" object - and renders endTime with milliseconds.
Why: the Content document is parsed by lineage consumers; extra keys and a different timestamp precision mean a consumer written against AWS reads a different shape than it was built for.
Fix: the lineage form projection for Job/JobRun nodes in the GetLineageNode handler.
Traces: glue-lineage-run-event-builds-dataset-graph#task#4.

Cause 3 of 4: PostLineageEvent's invalid-event refusal message is the emulator's own (fixture glue-lineage-run-event-builds-dataset-graph, step task#7; the cluster also covers steps task#8 and task#9).
AWS: Smithy: PostLineageEvent errors include InvalidInputException (client, httpError 400). Recorded response: HTTP 400 with Message exactly 'Event contains invalid or missing required fields' - fixed text, no variable parts.
Emulator: HTTP 400 with Message 'The event is not in OpenLineage format. Only OpenLineage run events and dataset events are supported.'
Why: a producer that retries or reclassifies based on this refusal text cannot match AWS's sentence; the emulator's sentence also asserts a different reason (format vs missing required fields) for the same rejected event.
Fix: the PostLineageEvent handler's event-validation refusal path.
Traces: glue-lineage-run-event-builds-dataset-graph#task#7.

Cause 4 of 4: GetLineageNode for an absent node returns a message where AWS returns none (fixture glue-lineage-run-event-builds-dataset-graph, step task#10).
AWS: Smithy: GetLineageNode errors include EntityNotFoundException (client, httpError 400). Recorded response: HTTP 400 whose Message is the empty string - AWS sends the error class with no message text for this miss.
Emulator: HTTP 400 with Message 'Lineage node <identifier> not found.', interpolating the requested Identifier.
Why: a client that keys off Message being empty, or that logs/compares it, sees emulator-authored text; the identifier it echoes is also request-derived and varies per call.
Fix: the GetLineageNode handler's not-found refusal path - emit the empty Message AWS sends.
Traces: glue-lineage-run-event-builds-dataset-graph#task#10.

## Evidence
Replay: all four clusters are service=glue, fixture glue-lineage-run-event-builds-dataset-graph, verdict=mismatch, stub_path empty, owned_by empty.

task#3 - divergence_key service=glue|GetLineageNode|status=200->200|keys=$.CreatedAt,$.FormsOutput[0],$.Id,$.UpdatedAt,$.UpstreamNodes[0].Id:
  $.CreatedAt: missing (expected a timestamp, got None)
  $.UpdatedAt: missing (expected a timestamp, got None)
  $.FormsOutput[0]: missing (expected {'Content': '{}', 'TypeName': 'Dataset'}, got None)
  ($.Id and $.UpstreamNodes[0].Id are per-run generated identifiers and are NOT claimed as a defect here.)

task#5 (cluster also covers task#6) - keys=$.CreatedAt,$.FormsOutput[0],$.UpdatedAt: same three omissions.

task#4 - keys=$.CreatedAt,$.FormsOutput[0],$.FormsOutput[1],$.UpdatedAt,$.UpstreamNodes[0].Id:
  $.FormsOutput[0]: expected {'TypeName': 'Job', 'Content': '{"latestRunId":"<job>/<run>"}'}, got Content '{"id":"<job>","name":"daily-rollup","latestRunId":"<job>/<run>"}'
  $.FormsOutput[1]: expected {'TypeName': 'JobRun', 'Content': '{"endTime":"2026-11-30T12:00:00Z","job":{"id":"<job>"},"status":"COMPLETE"}'}, got Content '{"jobRunId":"...","jobRunSourceIdentifier":"...","Job":{...},"status":"COMPLETE","endTime":"2026-11-30T12:00:00.000Z"}'

task#7 (cluster covers task#7, task#8, task#9) - divergence_key service=glue|PostLineageEvent|status=400->400|keys=$.Message:
  $.Message: value_mismatch (expected 'Event contains invalid or missing required fields', got 'The event is not in OpenLineage format. Only OpenLineage run events and dataset events are supported.')

task#10 - divergence_key service=glue|GetLineageNode|status=400->400|keys=$.Message:
  $.Message: value_mismatch (expected '', got 'Lineage node s3://<bucket>/never-written not found.')

The job id, run id, bucket name and node ids quoted above are this run's generated values and are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay trace set simparity-wire-aws-v1.
2. Replay fixture glue-lineage-run-event-builds-dataset-graph end to end: it posts OpenLineage events, reads the resulting dataset/job/run nodes (steps task#3-task#6), posts invalid events (task#7-task#9) and reads an absent node (task#10).
3. Compare each 200 body's CreatedAt/UpdatedAt/FormsOutput and each 400 body's Message against the recording.
4. Observe the omitted timestamps and dataset form, the extra keys in the Job/JobRun form Content, and the two emulator-authored refusal messages.
