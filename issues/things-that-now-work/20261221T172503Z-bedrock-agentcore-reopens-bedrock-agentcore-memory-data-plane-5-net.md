Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: bedrock-agentcore.ingest-data-combined-payload-over-limit-rejected bedrock-agentcore.ingest-data-json-payload-at-or-over-102400-bytes-rejected bedrock-agentcore.ingest-data-payload-item-of-100-kib-rejected bedrock-agentcore.ingest-data-refuses-payload-of-exactly-102400-bytes bedrock-agentcore.ingest-data-combined-payload-reaching-100-kib-rejected bedrock-agentcore.create-event-json-payload-over-102400-bytes-rejected bedrock-agentcore.ingest-data-into-memory-without-strategy-rejected bedrock-agentcore.ingest-data-rejected-until-memory-gains-a-strategy bedrock-agentcore.ingest-data-without-long-term-strategy-rejected bedrock-agentcore.create-event-branch-from-unknown-root-event-rejected bedrock-agentcore.create-event-message-count-over-limit-rejected bedrock-agentcore.list-events-branch-filter-scopes-events-to-the-named-branch
Issue-Shape-Id: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Key: bedrock-agentcore|IngestData|ValidationException
Issue-Key: bedrock-agentcore.ingest-data-combined-payload-reaching-100-kib-rejected|run#11|AssertionError|assert refused == (
Issue-Key: bedrock-agentcore.create-event-json-payload-over-102400-bytes-rejected|run#10|AssertionError|assert got == (
Issue-Key: bedrock-agentcore.ingest-data-into-memory-without-strategy-rejected|run#13|AssertionError|assert got == ("ValidationException", _NO_STRATEGY), f"IngestData with no strategy answered {got!r}"
Issue-Key: bedrock-agentcore.ingest-data-rejected-until-memory-gains-a-strategy|run#17|AssertionError|assert refused == ("ValidationException", _NO_STRATEGY), (
Issue-Key: bedrock-agentcore.ingest-data-without-long-term-strategy-rejected|run#10|AssertionError|assert refused == (
Issue-Key: bedrock-agentcore.create-event-branch-from-unknown-root-event-rejected|_memory_status_after_create#5|AssertionError|raise AssertionError(f"memory never left CREATING in {budget_s:.0f}s")
Issue-Key: bedrock-agentcore.create-event-message-count-over-limit-rejected|_settled_status#5|AssertionError|raise AssertionError(f"memory still CREATING after {budget_s:.0f}s")
Issue-Key: bedrock-agentcore.list-events-branch-filter-scopes-events-to-the-named-branch|_wait_memory_settled#6|AssertionError|raise AssertionError(f"memory still CREATING after {budget_s:.0f}s")
Issue-Finder-Service: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Trace-Services: com.amazonaws.bedrockagentcore#AmazonBedrockAgentCore
Issue-Commit: a64118e26ca499ec9e987c19ba3a566129cb523c

# REOPENS bedrock-agentcore memory data plane: 5 net-new causes — IngestData refuses payloads inside the 100 KiB bound, the size and no-strategy refusals use emulator wording, and a new memory is still CREATING on its first read

> _Note: this issue was identified against the code base at commit `a64118e26ca499ec9e987c19ba3a566129cb523c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
IngestData

## Description
REOPENS 20261216T200854Z-bedrock-agentcore-9-net-new-memory-data-plane.md: its fix left the call refused. That issue's causes 5 and 6 (IngestData payload-size and memory-strategy preconditions) were closed by adding bounds that now refuse requests AWS accepts, and its cause 4 (a memory lingering in CREATING) is unchanged. Five independent root causes remain in the AgentCore memory data plane.

Cause 1 of 5: IngestData refuses a request whose payload is INSIDE the 102,400-byte bound, because the bound is judged on the whole HTTP request body instead of on the payload items.
AWS: Smithy (bedrock-agentcore) — IngestData is POST /memories/{memoryId}/ingest with success code 202 returning IngestDataOutput.sessionId, and models ValidationException (HTTP 400). The model declares no size bound on source.inline.payload, so the limit is recorded behavior only: the recordings count the bound over the payload ITEMS alone — each item contributes the UTF-8 bytes of its content text plus a fixed 4 bytes (the role/item overhead) — so a request whose items total 102,399 bytes is accepted with HTTP 202 and echoes its sessionId, while one totalling exactly 102,400 is refused 400. Members that are not the payload (actorId, sessionId, contentTimestamp, clientToken, metadata) are not counted.
Emulator: a request whose items total 102,399 bytes is refused HTTP 400 ValidationException "source.inline.payload must not exceed 102400 bytes." and ingests nothing. Two different accountings are at fault: the front-door wrapper refuses on the request's Content-Length (services/service-com-amazonaws-bedrockagentcore-amazonbedrockagentcore/src/service/memory_write_size.rs, SubmissionCapped::run — `content_length(req).is_some_and(|sent| sent >= self.cap)`), so the JSON envelope and every unrelated member are charged against the payload's own cap; and the in-handler accounting (src/service/payload_bounds.rs, ingest_payload_refusal/submitted_data_bytes) counts ONLY `json` entries — a conversational entry contributes zero — and measures the serialized JSON text including the `{"json":{"content":…}}` wrapper and the list's brackets and separators, not text bytes + 4 per item.
Why: a client sending a payload AWS accepts gets a 400 and nothing is ingested, and the payload size it may actually use shrinks with the length of unrelated members (actorId, sessionId, timestamp, client token), so no caller can compute the limit AWS documents.
Fix: IngestData's payload-size validation — count the request's payload items as the recording does (per item: content text bytes + 4) inside the handler's validation, and stop deriving the submission refusal from the request's Content-Length.
Traces: bedrock-agentcore.ingest-data-combined-payload-over-limit-rejected, bedrock-agentcore.ingest-data-json-payload-at-or-over-102400-bytes-rejected, bedrock-agentcore.ingest-data-payload-item-of-100-kib-rejected, bedrock-agentcore.ingest-data-refuses-payload-of-exactly-102400-bytes.

Cause 2 of 5: the oversize-payload refusal of IngestData is worded as the emulator's own sentence.
AWS: recorded behavior only — HTTP 400 ValidationException with message "Payload size of <counted> bytes exceeds the maximum allowed size of 102400 bytes". Fixed text: "Payload size of ", " bytes exceeds the maximum allowed size of ", " bytes". Variable parts: the size the service counted for THIS request's payload and the limit itself; no member path and no caller value are named.
Emulator: "source.inline.payload must not exceed 102400 bytes." — the member path instead of the counted size, and a trailing period AWS does not write (src/service/payload_bounds.rs::payload_too_large, reused by memory_write_size.rs::submission_too_large_response).
Why: a client matching on the AWS sentence (or parsing the counted size out of it to resize its batch) never matches, and learns nothing about how large its request was judged to be.
Fix: the refusal builder for the payload size bound in IngestData's validation (payload_bounds::payload_too_large and the submission-cap response that reuses it).
Traces: bedrock-agentcore.ingest-data-combined-payload-reaching-100-kib-rejected.

Cause 3 of 5: CreateEvent's oversize JSON-payload refusal is worded as the emulator's own sentence.
AWS: Smithy — CreateEvent is POST /memories/{memoryId}/events, success 201, and models ValidationException (HTTP 400); the size bound on a json payload entry is recorded behavior only. The recorded refusal is 400 ValidationException "JSON payload size of <size> bytes exceeds the maximum allowed size of 102400 bytes". Fixed text: "JSON payload size of ", " bytes exceeds the maximum allowed size of ", " bytes"; the variables are the serialized size of the request's json payload and the limit.
Emulator: "payload must not exceed 102400 bytes." — the member name in place of the two sizes.
Why: the status and code are right but the message is a different sentence, so a client cannot tell from it what size was counted and any text assertion against AWS fails.
Fix: CreateEvent's payload-size refusal wording (src/service/payload_bounds.rs::event_payload_refusal).
Traces: bedrock-agentcore.create-event-json-payload-over-102400-bytes-rejected.

Cause 4 of 5: the "no strategy to ingest into" refusal names the memory, where AWS states a fixed sentence.
AWS: recorded behavior only — IngestData into a memory holding no (long-term) strategy is refused HTTP 400 ValidationException with the message "Memory has no eligible strategy to ingest content into", which is entirely fixed text: it carries NO memory id, name or strategy name. Once a strategy is added the identical request is accepted with 202.
Emulator: "Memory <memoryId> has no memory strategy for long-term extraction" — a different sentence that additionally echoes the memory id from the request (crate::state::ingestion_without_a_strategy, called from src/ops/ingest_data.rs).
Why: a client that branches on this refusal's text to add a strategy and retry never recognizes it; the id interpolation also makes the message vary per request where AWS's does not.
Fix: the IngestData strategy-precondition refusal message in the handler's validation.
Traces: bedrock-agentcore.ingest-data-into-memory-without-strategy-rejected, bedrock-agentcore.ingest-data-rejected-until-memory-gains-a-strategy, bedrock-agentcore.ingest-data-without-long-term-strategy-rejected.

Cause 5 of 5: a memory is still CREATING on the first GetMemory after CreateMemory, so three event flows are never graded (cause 4 of the reopened issue, unchanged).
AWS: recorded behavior only — in the recordings the CreateMemory → GetMemory sequence reaches status ACTIVE and the dependent CreateEvent/ListEvents steps run.
Emulator: the first GetMemory after CreateMemory answers status CREATING. CreateMemory stores transient_status CREATING with settles_at = now + MEMORY_SETTLE_DELAY (services/service-com-amazonaws-bedrockagentcorecontrol-amazonbedrockagentcorecontrol/src/ops/create_memory.rs; the delay is a chosen 500 ms in that crate's state.rs). The three checks below poll GetMemory with the REMAINDER of the suite's per-check budget — min(300, time_left - 60), which is 0 under the 60 s per-check cap — so they read CREATING exactly once and abort with "memory still CREATING after -0s" / "memory never left CREATING in -0s" before any event assertion runs.
Why: a caller that reads the memory immediately after creating it sees CREATING, and every assertion of these flows (a branch forked from an unknown rootEventId, the per-request message-count bound, branch-filtered ListEvents) is ungraded, so those behaviors are unverified.
Fix: CreateMemory's CREATING → ACTIVE status progression in the control-plane memory state — settle the memory so its first read reports ACTIVE.
Traces: bedrock-agentcore.create-event-branch-from-unknown-root-event-rejected, bedrock-agentcore.create-event-message-count-over-limit-rejected, bedrock-agentcore.list-events-branch-filter-scopes-events-to-the-named-branch.

## Evidence
Cause 1 — IngestData of payload items totalling 102,399 bytes (one byte under the bound) answered HTTP 400 "botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the IngestData operation: source.inline.payload must not exceed 102400 bytes."; expected HTTP 202 echoing the request's sessionId. Observed for a two-item conversational payload counted at 102,399 (ingest-data-combined-payload-over-limit-rejected), for a single json item of 102,399 bytes (ingest-data-json-payload-at-or-over-102400-bytes-rejected), for a single conversational item of 102,399 bytes of text+role (ingest-data-payload-item-of-100-kib-rejected) and for two conversational items totalling 102,399 (ingest-data-refuses-payload-of-exactly-102400-bytes).
Cause 2 — a request counted at exactly 102,400 bytes answered ('ValidationException', 'source.inline.payload must not exceed 102400 bytes.'); expected ('ValidationException', 'Payload size of 102400 bytes exceeds the maximum allowed size of 102400 bytes') — the 102400 before "bytes exceeds" is the size counted for that request, not a constant.
Cause 3 — a 102,401-byte json payload answered ('ValidationException', 'payload must not exceed 102400 bytes.'); expected ('ValidationException', 'JSON payload size of 102401 bytes exceeds the maximum allowed size of 102400 bytes'), where 102401 is the request's own serialized json size.
Cause 4 — IngestData on a strategy-less memory answered ('ValidationException', 'Memory sim2realBareMemory5221ca42251a-400txv96w2 has no memory strategy for long-term extraction') and ('ValidationException', 'Memory sim2real_ingstr_fdc4e8e87f7f-k6j8xiksnr has no memory strategy for long-term extraction'); expected ('ValidationException', 'Memory has no eligible strategy to ingest content into') with no id in it (the ids quoted are the runs' own memory ids, not part of the template).
Cause 5 — "AssertionError: memory still CREATING after -0s" and "AssertionError: memory never left CREATING in -0s", raised on the FIRST GetMemory following CreateMemory; expected status ACTIVE.

## Steps to Reproduce
1. CreateMemory (bedrock-agentcore-control) with eventExpiryDuration=7 and a semanticMemoryStrategy, then GetMemory. Observed: the first read answers status CREATING (cause 5); poll until ACTIVE to continue.
2. IngestData with source={"inline":{"payload":[{"conversational":{"content":{"text":"m"*N,"role":"USER"}}}]}} sized so the items total 102,399 bytes (text bytes + 4 per item). Observed: HTTP 400 ValidationException "source.inline.payload must not exceed 102400 bytes."; expected HTTP 202 with the request's sessionId (cause 1).
3. Repeat with items totalling exactly 102,400 bytes. Observed: the same sentence; expected "Payload size of 102400 bytes exceeds the maximum allowed size of 102400 bytes" (cause 2).
4. CreateEvent on the same memory with payload=[{"json":{"content":"j"*102399}}] (102,401 serialized bytes). Observed: "payload must not exceed 102400 bytes."; expected "JSON payload size of 102401 bytes exceeds the maximum allowed size of 102400 bytes" (cause 3).
5. CreateMemory with NO memoryStrategies, wait for ACTIVE, then IngestData one conversational item. Observed: "Memory <id> has no memory strategy for long-term extraction"; expected "Memory has no eligible strategy to ingest content into". Add a semanticMemoryStrategy with UpdateMemory and repeat the identical request: it must then answer 202 (cause 4).
