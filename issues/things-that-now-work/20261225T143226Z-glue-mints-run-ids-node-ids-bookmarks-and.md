Issue-Source: trace-sweep-divergence
Issue-Trace: glue-workflow-trigger-lifecycle
Issue-Step: task#7
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-workflow-trigger-lifecycle glue-data-quality-ruleset-evaluation-run-cancel-and-recancel glue-job-bookmark-after-tracked-run-and-reset glue-job-source-control-push-then-pull-restores-definition
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Edges[*].DestinationId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Edges[*].SourceId
Issue-Key: glue|GetWorkflow|2xx->2xx|$.Workflow.Graph.Nodes[*].UniqueId
Issue-Key: glue|StartDataQualityRulesetEvaluationRun|2xx->2xx|$.RunId
Issue-Key: glue|GetJobBookmark|2xx->2xx|$.JobBookmarkEntry.JobBookmark
Issue-Key: glue|GetJob|2xx->2xx|$.Job.SourceControlDetails.LastSyncTimestamp
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 94907178d8846cbda3430f2aea219eb31d4d14c0

# glue mints run ids, node ids, bookmarks and sync timestamps in formats the service never returns

> _Note: this issue was identified against the code base at commit `94907178d8846cbda3430f2aea219eb31d4d14c0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetWorkflow

## Description
Four 200-status reads return values the emulator generated itself in a format that does not satisfy the shape the recording asserts for that member (the fixtures do not pin the literal value - they pin its shape - so these are format divergences, not per-run value differences). Four causes, all in how glue synthesizes derived values.

Cause 1 of 4 - workflow graph node and edge ids (fixture glue-workflow-trigger-lifecycle, step task#7, GetWorkflow):
AWS: Smithy Node.UniqueId is a NameString (1..255) and Edge.SourceId/DestinationId reference it; the format is recorded behavior only - the recording asserts a shape for each of Workflow.Graph.Nodes[].UniqueId and Workflow.Graph.Edges[].SourceId/DestinationId that the emulator's value does not match.
Emulator: emits a bare 32-character lowercase hex digest (e.g. a 32-hex string with no separators) for every node UniqueId and reuses it in the edge endpoints.
Why: a client that keys workflow graph nodes by UniqueId, or that validates the id before correlating runs to nodes, sees an identifier of a shape AWS never issues.
Fix: the glue GetWorkflow handler's workflow-graph construction (where node UniqueIds are derived) in the workflow state.
Traces: glue-workflow-trigger-lifecycle#task#7.

Cause 2 of 4 - data quality run id (fixture glue-data-quality-ruleset-evaluation-run-cancel-and-recancel, step task#9, StartDataQualityRulesetEvaluationRun):
AWS: StartDataQualityRulesetEvaluationRun.RunId is a HashString (length 1..255); the issued format is recorded behavior only - the recording asserts a shape the emulator's id does not satisfy, namely the 'dqrun-' prefix followed by a hex digest longer than the one the emulator mints.
Emulator: returns 'dqrun-' followed by a 32-character lowercase hex digest.
Why: the emulator's own CancelDataQualityRuleRecommendationRun validation and any client regex keyed to the issued id shape disagree with what the service hands out, so an id a client round-trips can be refused.
Fix: the glue data-quality run-id generator used by the StartDataQualityRulesetEvaluationRun handler.
Traces: glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9.

Cause 3 of 4 - job bookmark payload (fixture glue-job-bookmark-after-tracked-run-and-reset, step task#9, GetJobBookmark; same cluster covers steps task#11 and task#13):
AWS: JobBookmarkEntry.JobBookmark is a JsonValue; its content is recorded behavior only - the recording asserts a shape for the bookmark document that the emulator's document does not match.
Emulator: returns a JSON object keyed by the source name whose value is the emulator's internal cursor, e.g. {"<source>": {"key": "<object key>", "modified": <epoch seconds>}}. Hypothesis: the bookmark is serialized straight from the emulator's internal tracking struct rather than rendered in the service's bookmark document form.
Why: a client that stores a bookmark and replays it into ResetJobBookmark / a job run, or that parses it to resume processing, is handed a document with the emulator's internal key names.
Fix: the glue job-bookmark state's serialization in the GetJobBookmark handler.
Traces: glue-job-bookmark-after-tracked-run-and-reset#task#9.

Cause 4 of 4 - source-control last-sync timestamp (fixture glue-job-source-control-push-then-pull-restores-definition, step task#12, GetJob):
AWS: recorded behavior only - the recording asserts a shape for Job.SourceControlDetails.LastSyncTimestamp (note the Smithy SourceControlDetails structure in this model version does not declare the member at all, so the recording is the only reference) which the emulator's value does not satisfy; the recorded value is a string-typed shaped value where the emulator emits a bare JSON number.
Emulator: emits a fractional epoch-seconds JSON number for LastSyncTimestamp.
Why: a client deserializing the member with the type the service returns fails to parse it, or silently drops the sync time.
Fix: the glue GetJob serializer for SourceControlDetails.LastSyncTimestamp.
Traces: glue-job-source-control-push-then-pull-restores-definition#task#12.

## Evidence
glue-workflow-trigger-lifecycle#task#7 - expected 200, got 200; $.Workflow.Graph.Nodes[0].UniqueId value_mismatch (expected the asserted shape, got 'ab6ff0df76498fef1b9dc953c5c44b3e'); same for Nodes[1].UniqueId and Edges[0].SourceId/DestinationId.
glue-data-quality-ruleset-evaluation-run-cancel-and-recancel#task#9 - expected 200, got 200; $.RunId value_mismatch (expected the asserted shape, got 'dqrun-88bcc9bcdeeb36e5e4db8e75b0ea0be7').
glue-job-bookmark-after-tracked-run-and-reset#task#9 (cluster also covers task#11 and task#13) - expected 200, got 200; $.JobBookmarkEntry.JobBookmark value_mismatch (expected the asserted shape, got '{"orders_source": {"key": "orders/part-1.csv", "modified": <epoch>}}').
glue-job-source-control-push-then-pull-restores-definition#task#12 - expected 200, got 200; $.Job.SourceControlDetails.LastSyncTimestamp value_mismatch (expected the asserted string-shaped value, got the JSON number 1798208482.725).

## Steps to Reproduce
1. Replay fixture glue-workflow-trigger-lifecycle step task#7 and read Workflow.Graph: every node UniqueId is a bare 32-hex digest. 2. Replay glue-data-quality-ruleset-evaluation-run-cancel-and-recancel step task#9 and read the returned RunId. 3. Replay glue-job-bookmark-after-tracked-run-and-reset step task#9 (also task#11, task#13) and read JobBookmarkEntry.JobBookmark. 4. Replay glue-job-source-control-push-then-pull-restores-definition step task#12 and read Job.SourceControlDetails.LastSyncTimestamp - it is a JSON number, not the recorded string-shaped timestamp.

## Resolution

Causes 1, 2 and 4 are FIXED: each is one ISSUED FORM, and the three fixtures that turn on them
now replay end to end.

* Cause 1, the workflow graph node ids. A handle this service issues for a record of its own is
  the KIND of record it names, tagged as the service tags that kind, then that record's own
  fixed-width lowercase hexadecimal token — a job run reads `jr_<64 hex>` and a workflow run
  `wr_<64 hex>`, and a graph node reads `wnode_<64 hex>` over a token of the same width.
  `crate::state::new_graph_node_id` was minting the catalog's own `DatabaseId` spelling instead
  (an untagged 32-character token), and the edge endpoints that reference a node moved with it.
* Cause 2, the data quality run ids. Each id this service mints for one of its data quality
  records is the record's kind tag over a 40-character lowercase hexadecimal token — the width
  a result id (`dqresult-`) already carried here. Both run mints (the ruleset evaluation run and
  the rule recommendation run) now share one mint at that width. The profile, statistic and
  ruleset identifiers keep the store's own 128-bit token: no issued width is recorded for them.
* Cause 4, `SourceControlDetails$LastSyncTimestamp`. A member the published wire model does not
  declare is answered in the form the service really issues it in, and this one is a STRING of
  whole milliseconds since the epoch — not the epoch-seconds JSON number this protocol
  serialises a modelled `Timestamp` as. The local model addition now targets a string shape and
  `JobEntry::synchronize_source_control` stores `crate::state::to_instant_string`, so every read
  that projects a job's source control configuration reports it the same way. The snapshot's own
  instant members (`CreatedOn`, `LastModifiedOn`, …) are unchanged.

Cause 3, `JobBookmarkEntry$JobBookmark`, is DECLINED: it is the continuation state the service
GENERATES per run — the point the job's own run reached when its script committed, which the next
run resumes from and a reset drops. The member is a `JsonValue` documented only as "the bookmark
itself", no operation takes the document back, and the emulator's document keeps every invariant
the member has (one per job, stable across reads, advanced only by a tracked run's commit,
dropped by a reset). AWS publishes no structure for it, so there is no rule to implement.

Pinned by `tests/all/source_control_sync_instant_form.rs` (new), the new
`state::workflow_runs::issued_handle_grammar` unit table over every handle this store mints, and
the existing `tests/all/generated_identifier_form.rs` and data quality suites, whose written-out
grammars now state the recorded widths.
