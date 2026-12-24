Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-agentcore-dataset-generation-lifecycle
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-agentcore-dataset-generation-lifecycle bedrock-agentcore-dataset-generation-refused-after-dataset-deleted bedrock-agentcore-dataset-generation-token-reuse-conflict bedrock-agentcore-dataset-generation-source-bounds-refused bedrock-agentcore-dataset-generation-read-identifier-bounds get-dataset-generation-id-charset-and-suffix-refused
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|GetDatasetGeneration|2xx->2xx|$.generationResults.examplesWritten
Issue-Key: bedrock-agentcore|GetDatasetGeneration|2xx->2xx|$.generationResults.scenariosGenerated
Issue-Key: bedrock-agentcore|GetDatasetGeneration|2xx->2xx|$.generationResults.sessionsMatched
Issue-Key: bedrock-agentcore|GetDatasetGeneration|2xx->2xx|$.generationResults.sessionsSelected
Issue-Key: bedrock-agentcore|GetDatasetGeneration|2xx->2xx|$.source.traceGeneration.sourceConfig.cloudWatchLogs.endTime
Issue-Key: bedrock-agentcore|GetDatasetGeneration|2xx->2xx|$.source.traceGeneration.sourceConfig.cloudWatchLogs.startTime
Issue-Key: bedrock-agentcore|GetDatasetGeneration|4xx->2xx|$
Issue-Key: bedrock-agentcore|GetDatasetGeneration|4xx->2xx|$.message
Issue-Key: bedrock-agentcore|GetDatasetGeneration|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-agentcore|GetDatasetGeneration|4xx->2xx|status
Issue-Key: bedrock-agentcore|GetDatasetGeneration|4xx->4xx|$.message
Issue-Key: bedrock-agentcore|StartDatasetGeneration|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: 01c63c243f6977c62a0775b2f4e16964c75cccb8

# bedrock-agentcore dataset-generation reads diverge: empty generationResults, no resolved window, a deleted generation still 200, and reworded refusals (4 causes)

> _Note: this issue was identified against the code base at commit `01c63c243f6977c62a0775b2f4e16964c75cccb8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetDatasetGeneration

## Description
Four distinct causes on the bedrock-agentcore dataset-generation plane (StartDatasetGeneration / GetDatasetGeneration). All four must be closed before this issue is submitted; each names its own fixture and step.

Cause 1 of 4: a generation that read a traced session reports every generationResults count as 0, and the echoed source omits the resolved time window.
AWS: Smithy GetDatasetGeneration -> GetDatasetGenerationResponse$generationResults (GenerationResults) is documented as "Counts of the sessions, scenarios and examples the generation has processed", and $source (GenerationSourceRecord) as "The source the generation was started with, including the resolved time window". CloudWatchLogsSourceConfig$endTime documents "The default is the time the generation starts" and $startTime "The default is 7 days before endTime", so a request that states neither side still has a window resolved onto it and the read reports that resolved window. The recording shows a generation over a CloudWatch Logs source (logGroupNamePrefixes + serviceNames) that matched and selected one session and produced one scenario and one written example: sessionsMatched=1, sessionsSelected=1, scenariosGenerated=1, examplesWritten=1, with source.traceGeneration.sourceConfig.cloudWatchLogs.startTime and .endTime both present (values not asserted).
Emulator: every count is 0 (sessionsMatched/sessionsSelected/scenariosGenerated/examplesWritten reported 0 against the expected 1) and sourceConfig.cloudWatchLogs.startTime/.endTime are absent from the response entirely. The generation plane declares it holds no agent traces at all, so the first stage counts nothing and every stage behind it inherits the zero; the echoed sourceConfig is the request's own config cloned, so the window the start resolved is never written back.
Why: a client that starts a generation to turn its traced agent sessions into dataset examples sees a COMPLETED generation that matched no session and wrote no example, so it concludes its traces were not found and never reads the examples the dataset now holds at AWS; and a client that read back the window the service resolved for an open-ended request gets no window at all, so it cannot tell which span was actually read.
Fix: the generation plane's result derivation and source projection in the service's state component -- the record's per-stage counting must select sessions from the CloudWatch Logs trace source the generation names (the emulator's logs plane) instead of returning a constant zero, and the reported source must carry the window the start settled rather than the request's unresolved copy.
Traces: bedrock-agentcore-dataset-generation-lifecycle#task#7 (counts and window; cluster also covers bedrock-agentcore-dataset-generation-refused-after-dataset-deleted#task#7 and bedrock-agentcore-dataset-generation-token-reuse-conflict#task#7) and bedrock-agentcore-dataset-generation-source-bounds-refused#task#10 (counts).

Cause 2 of 4: a deleted dataset generation is still reported 200 by GetDatasetGeneration, so a read never reaches ResourceNotFoundException.
AWS: Smithy GetDatasetGeneration models ResourceNotFoundException (HTTP 404) -- "The exception that occurs when the specified resource does not exist. This can happen when using an invalid identifier or when trying to access a resource that has been deleted" -- and DatasetGenerationStatus carries DELETING for a generation on its way out. The recorded step polls the read after the generation is deleted and expects HTTP 404 with error code ResourceNotFoundException and message "Dataset generation not found" (fixed text; no variable part).
Emulator: the poll never sees an error at all -- after 30 attempts the read still answers HTTP 200 with the full generation body (status COMPLETED), no $.message and no x-amzn-errortype. Nothing removes or tombstones the record: DeleteDatasetGeneration is still an unimplemented scaffold that answers 501 (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/ops/delete_dataset_generation.rs returns Scaffolded::not_implemented), so the generation stays in the plane forever and the read keeps resolving it.
Why: a client that deletes a generation and polls for its disappearance loops until it times out, and any cleanup/teardown step that waits for the 404 never completes; worse, a stale generation keeps occupying the dataset's "only one generation in progress at a time" slot semantics.
Fix: the generation plane's deletion path and the GetDatasetGeneration handler's lookup -- a deleted generation must stop resolving (404 ResourceNotFoundException with the fixed sentence "Dataset generation not found"), which requires DeleteDatasetGeneration to actually write that deletion (its scaffold stub is tracked by the stub census; this cause is the read's own contract that the generation is gone).
Traces: bedrock-agentcore-dataset-generation-lifecycle#task#10.

Cause 3 of 4: ResourceNotFoundException messages on the dataset-generation read name the wrong resource and append the identifier.
AWS: the recorded refusals word this error class with fixed text and no variable part -- "Dataset not found" when the dataset the path names does not exist, and "Dataset generation not found" when the dataset exists but holds no such generation. The dataset is resolved first, so a read addressed to an absent dataset is refused about the DATASET, not about the generation (recorded behavior only; the model states the error and its status, not the sentence).
Emulator: for a read whose datasetId resolves nothing it answers 404 with "Dataset generation not found: <generationId>" -- it attributes the miss to the generation and appends the identifier, where AWS names the dataset and quotes nothing back. The lookup in the state component resolves only the generation map, filtered by datasetId, and words every miss with the shared not-found template that interpolates the identifier, so both the resource named and the trailing ": <id>" diverge. (The whole message here is fixed text: there is no request-derived or state-derived part to fill in.)
Why: a client that distinguishes "the dataset is gone" from "that generation is gone" -- for example to decide whether to recreate the dataset or just re-start the generation -- is told the wrong thing, and any assertion on the refusal sentence fails.
Fix: the GetDatasetGeneration lookup in the service's state component: resolve the dataset before the generation and word each refusal with its own fixed sentence, without interpolating the requested identifier.
Traces: bedrock-agentcore-dataset-generation-read-identifier-bounds#task#1 (cluster also covers get-dataset-generation-id-charset-and-suffix-refused#task#1); the same "no variable part" wording is what bedrock-agentcore-dataset-generation-lifecycle#task#10 expects for the generation case.

Cause 4 of 4: StartDatasetGeneration's clientToken conflict is worded by the emulator instead of AWS.
AWS: Smithy StartDatasetGeneration models ConflictException (HTTP 409) and clientToken as an @idempotencyToken (len 33..256). The recorded refusal for a token replayed beside a different payload is HTTP 409 with the fixed sentence "A different request was already submitted with this clientToken" -- fixed text throughout, no request- or state-derived part.
Emulator: the status and error class are right (409 ConflictException) but the message is the emulator's own constant "Client token exists but request payload differs" (DATASET_GENERATION_CLIENT_TOKEN_PAYLOAD_DIFFERS_MESSAGE in the generation plane's state module).
Why: a client that matches on the refusal text to tell an idempotency-token collision apart from the other ConflictException this operation raises (a dataset that already has a generation in progress) cannot do so, because neither sentence is AWS's.
Fix: the StartDatasetGeneration refusal wording in the generation plane's state component -- replace the emulator-authored constant with AWS's sentence.
Traces: bedrock-agentcore-dataset-generation-token-reuse-conflict#task#8.

No open issue carries these replay keys. The nearest open issues are "Implement bedrock-agentcore StartDatasetGeneration: unimplemented scaffold stub" (20261216T200854Z-bedrock-agentcore-startdatasetgeneration-stub.md -- that operation now serves, so that stub issue does not cover any cause here) and "Dataset version delete and GetDataset projection diverge from AWS" (20261216T194527Z, a bedrock-agentcore-control dataset issue, not the generation plane).

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (score 91.7%, 57 mismatched steps).

Cause 1 -- fixture bedrock-agentcore-dataset-generation-lifecycle step task#7, GetDatasetGeneration, status 200 vs 200:
  $.generationResults.examplesWritten: value_mismatch (expected 1, got 0)
  $.generationResults.scenariosGenerated: value_mismatch (expected 1, got 0)
  $.generationResults.sessionsMatched: value_mismatch (expected 1, got 0)
  $.generationResults.sessionsSelected: value_mismatch (expected 1, got 0)
  $.source.traceGeneration.sourceConfig.cloudWatchLogs.endTime: missing (expected present, got None)
  $.source.traceGeneration.sourceConfig.cloudWatchLogs.startTime: missing (expected present, got None)
  affected: bedrock-agentcore-dataset-generation-refused-after-dataset-deleted#task#7, bedrock-agentcore-dataset-generation-token-reuse-conflict#task#7
Same counts at bedrock-agentcore-dataset-generation-source-bounds-refused#task#10.
Source: services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/state/dataset_generations.rs -- selected_sessions() returns 0 unconditionally ("this plane holds the agent traces of none of them, so a window of any width selects none"), generation_results() derives all eight counts from it; reported_source() clones trace.source_config, so the window generation_window() resolved is not echoed.

Cause 2 -- fixture bedrock-agentcore-dataset-generation-lifecycle step task#10, GetDatasetGeneration, expected 404, got 200:
  status: expected 404, got 200
  $.message: missing (expected 'Dataset generation not found', got None)
  $headers.x-amzn-errortype: missing
  $: poll: error code None not in ['ResourceNotFoundException'] after 30 attempt(s); body still {'generationId': '...', 'status': 'COMPLETED', ...}
Source: ops/delete_dataset_generation.rs:187 -- Err(crate::scaffolded::Scaffolded::not_implemented("DeleteDatasetGeneration")).

Cause 3 -- fixture bedrock-agentcore-dataset-generation-read-identifier-bounds step task#1, GetDatasetGeneration, status 404 vs 404:
  $.message: value_mismatch (expected 'Dataset not found', got 'Dataset generation not found: <generationId>')
  affected: get-dataset-generation-id-charset-and-suffix-refused#task#1
Source: state/dataset_generations.rs resolve_dataset_generation() -> resource_not_found_message(NotFoundResource::DatasetGeneration, generation_id).

Cause 4 -- fixture bedrock-agentcore-dataset-generation-token-reuse-conflict step task#8, StartDatasetGeneration, status 409 vs 409:
  $.message: value_mismatch (expected 'A different request was already submitted with this clientToken', got 'Client token exists but request payload differs')
Source: state/dataset_generations.rs DATASET_GENERATION_CLIENT_TOKEN_PAYLOAD_DIFFERS_MESSAGE; raised in ops/start_dataset_generation.rs.

## Steps to Reproduce
1. Boot the emulator built from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Cause 1: create an ACTIVE dataset, record one traced agent session into the CloudWatch log groups the generation's source names, call StartDatasetGeneration with a cloudWatchLogs source (logGroupNamePrefixes + serviceNames, no startTime/endTime), wait for the generation to reach COMPLETED and call GetDatasetGeneration -- observe every generationResults count 0 instead of the matched/selected/generated/written 1, and source.traceGeneration.sourceConfig.cloudWatchLogs with no startTime/endTime. Replay bedrock-agentcore-dataset-generation-lifecycle#task#7 and bedrock-agentcore-dataset-generation-source-bounds-refused#task#10.
3. Cause 2: delete that generation, then poll GetDatasetGeneration -- observe 200 with the whole generation body forever instead of 404 ResourceNotFoundException "Dataset generation not found". Replay bedrock-agentcore-dataset-generation-lifecycle#task#10.
4. Cause 3: call GetDatasetGeneration with a datasetId no dataset exists under -- observe 404 'Dataset generation not found: <generationId>' instead of 'Dataset not found'. Replay bedrock-agentcore-dataset-generation-read-identifier-bounds#task#1.
5. Cause 4: call StartDatasetGeneration twice with the same clientToken and different payloads -- observe 409 'Client token exists but request payload differs' instead of 'A different request was already submitted with this clientToken'. Replay bedrock-agentcore-dataset-generation-token-reuse-conflict#task#8.
