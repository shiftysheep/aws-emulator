Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: context.agentic-retrieve-stream-ends-with-result
Issue-Shape-Id: com.amazonaws.context#Context
Issue-Key: bedrock-agent-runtime|AgenticRetrieveStream|UnknownOperationError
Issue-Finder-Service: com.amazonaws.context#Context
Issue-Trace-Services: com.amazonaws.context#Context
Issue-Commit: 211a6fe179b06df9efcc60435564116012632338

# context AgenticRetrieveStream is not routed at all — the call is refused with UnknownOperationError instead of streaming retrieval events

> _Note: this issue was identified against the code base at commit `211a6fe179b06df9efcc60435564116012632338`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AgenticRetrieveStream

## Description
Cause 1 of 1: the emulator does not dispatch the modeled operation `AgenticRetrieveStream`. Unlike `AgenticRetrieve`, which answers the protocol-correct 501 `NotImplemented` scaffold signal (already filed separately), `AgenticRetrieveStream` has no route at all, so the request is rejected by the dispatcher before any handler is reached.

AWS: Smithy (services/service-com-amazonaws-context-context/smithy-model/com-amazonaws-context-context.json): the service `Context` speaks rpcv2Cbor and binds `AgenticRetrieveStream` (input `AgenticRetrieveStreamRequest` — required `agentContextId`, required `messages` @length(1..100), optional `sessionId`, `analysisConfiguration`, `retrievalConfiguration` of `StreamRetrievalConfiguration` with `maxIterations` @range(2..50)); output `AgenticRetrieveStreamResponse` whose single required member `stream` is the @streaming union `AgenticRetrieveStreamOutput` (`traceEvent`, `responseEvent`, `result`, plus the in-band `accessDeniedException` / `resourceNotFoundException` / `internalServerException` terminal events). Modeled errors: ConflictException 409, ResourceNotFoundException 404, AccessDeniedException 403, ValidationException 400, ThrottlingException 429, InternalServerException 500. A well-formed call therefore answers HTTP 200 with an event stream: progress `traceEvent`s (each with an `id` and `attributes.step` of Planning/Retrieval and `attributes.status`, whose retrieval actions name the agent context ARN as a `sourceRetrievers` identifier), zero or more `responseEvent` chunks that concatenate into the final answer, and exactly one closing `result` event carrying `answer` and `retrievedContext`.

Emulator: the SDK call fails with `botocore.exceptions.ClientError: An error occurred (UnknownOperationError) when calling the AgenticRetrieveStream operation: operation not found: AgenticRetrieveStream`. The error code `UnknownOperationError` and the message `operation not found: AgenticRetrieveStream` are not in the service model; no status/event stream is produced.

Why: a client cannot stream agentic retrieval at all, and it cannot even tell the operation apart from a mis-signed or mis-targeted request — `UnknownOperationError` says "this API does not exist", while every SDK and the model say it does. Even the emulator's own convention (a 501 `NotImplemented` naming the operation) would be a truer answer than refusing the target.

Fix: the operation's handler and its routing in the context service crate — an `AgenticRetrieveStream` entry must be dispatched by the generated op table (services/service-com-amazonaws-context-context/src/ops/, beside the existing agentic_retrieve.rs stub), together with the rpcv2Cbor event-stream serializer for the @streaming union `AgenticRetrieveStreamOutput`, so the operation either serves the stream or at minimum answers the modeled error channel rather than an unknown-target refusal.

Traces: behavioral check context.agentic-retrieve-stream-ends-with-result.

## Evidence
Expected (AWS, per the model and the recorded check): HTTP 200 with an event stream whose event kinds are a subset of {traceEvent, responseEvent, result}, ending with exactly one `result` event; `result.answer` equals the concatenation of the `responseEvent.text` chunks, and `result.retrievedContext` contains the node written by the preceding CreateChangeSet (entityType in NODE/EDGE/DOCUMENT).

Actual (emulator): botocore.exceptions.ClientError: An error occurred (UnknownOperationError) when calling the AgenticRetrieveStream operation: operation not found: AgenticRetrieveStream. Fixed text of the emulator message: "operation not found: "; variable part: the operation name from the request target. No modeled error code and no stream is returned.

## Steps to Reproduce
1. Create a GLUE_DATA_CATALOG connection and an agent context over it and wait until GetAgentContext reports ACTIVE.
2. CreateChangeSet writing one AWS::CONTEXT::CONCEPT node, and wait for the DATA_SOURCE_INGESTION catalog sync to publish.
3. Call AgenticRetrieveStream(agentContextId=<id>, messages=[{role: USER, content: "What is the Truck <term>?"}], retrievalConfiguration={maxIterations: 2}).
4. Observe the call is refused with UnknownOperationError / "operation not found: AgenticRetrieveStream" instead of returning a 200 event stream.

Replay: behavioral check context.agentic-retrieve-stream-ends-with-result.
