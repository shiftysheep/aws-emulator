Issue-Source: trace-sweep-divergence
Issue-Trace: bedrock-runtime-count-tokens-input-forms-agree
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: bedrock-runtime-count-tokens-input-forms-agree bedrock-runtime-count-tokens-model-id-charset bedrock-runtime-count-tokens-model-id-length-edge bedrock-runtime-get-async-invoke-arn-length-edge bedrock-runtime-list-async-invokes-enum-filter-edges
Issue-Shape-Id: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Key: bedrock-runtime|CountTokens|2xx->2xx|$.inputTokens
Issue-Key: bedrock-runtime|Converse|2xx->2xx|$.usage.inputTokens
Issue-Key: bedrock-runtime|Converse|2xx->2xx|$.usage.totalTokens
Issue-Key: bedrock-runtime|CountTokens|4xx->2xx|$.message
Issue-Key: bedrock-runtime|CountTokens|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: bedrock-runtime|CountTokens|4xx->2xx|status
Issue-Key: bedrock-runtime|CountTokens|4xx->4xx|$.message
Issue-Key: bedrock-runtime|GetAsyncInvoke|4xx->4xx|$.message
Issue-Key: bedrock-runtime|ListAsyncInvokes|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Trace-Services: com.amazonaws.bedrockruntime#AmazonBedrockFrontendService
Issue-Commit: 9076298553cea7381166cb77b895c879f2562125

# bedrock-runtime: 6 net-new CountTokens and async-invoke causes — token counts are a constant and refusal text diverges

> _Note: this issue was identified against the code base at commit `9076298553cea7381166cb77b895c879f2562125`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CountTokens

## Description
Six net-new root causes in the bedrock-runtime wire surface, all on the token-counting and async-invoke paths. Causes 1-2 are the token-accounting stage (counts are not derived from the request payload); causes 3-6 are refusal verdicts and refusal message text. The open behavioral issues 20261216T194413Z-bedrock-runtime-3-net-new-generation-causes-converse.md and 20261216T194413Z-bedrock-runtime-7-net-new-refusal-causes-mislabelled.md describe neighbouring families (generated text, Converse content refusals) but carry none of the replay keys below, so these are filed here for re-replay. A fixer must close all six before submitting.

Cause 1 of 6: CountTokens returns a constant token count instead of counting the tokens in the submitted payload, so the two input forms no longer agree with each other or with the request's actual size.
AWS: Smithy: CountTokens.input is the CountTokensInput union with members invokeModel (InvokeModelTokensRequest) and converse (ConverseTokensRequest); CountTokens.output.inputTokens is a required Integer; http POST /model/{modelId}/count-tokens. The model does not state the counting algorithm, so recorded behavior only: inputTokens is the token count of the payload actually submitted, it scales with the payload, and the invokeModel form and the converse form of the SAME content return the SAME number (this is exactly what the fixture asserts across its three steps).
Emulator: every CountTokens call answers HTTP 200 with the same fixed inputTokens regardless of payload — the three steps that each submit a differently sized/shaped equivalent body all return 10 where the recording returns 33 for that payload.
Why: a client that uses CountTokens to budget a prompt against a model's context window, to split a document into chunks, or to pre-price a call gets a number unrelated to its input. Because the value is plausible and the status is 200 there is nothing to catch: oversized prompts pass the client-side check and are then rejected by the model call, and the invokeModel/converse equivalence the API guarantees is broken.
Fix: the CountTokens handler's token-accounting component — the code that produces CountTokensResponse.inputTokens — must count the tokens of the decoded CountTokensInput union member (text, messages, system blocks, tool specs) rather than return a constant, and must count both union forms through the same path so equivalent payloads agree.
Traces: bedrock-runtime-count-tokens-input-forms-agree#task#1 (cluster also covers task#2 and task#3).

Cause 2 of 6: Converse reports the same constant in usage.inputTokens/usage.totalTokens, so the usage block does not describe the request either.
AWS: Smithy: Converse.output.usage is a required TokenUsage; the model does not state how it is computed, so recorded behavior only: usage.inputTokens is the token count of the request's messages/system content and usage.totalTokens is inputTokens plus outputTokens, so totalTokens - inputTokens equals the generated length.
Emulator: the same request answers 200 with usage.inputTokens = 10 and usage.totalTokens = 11 where the recording reports 17 and 18 — the input figure is the same constant as Cause 1, and totalTokens is simply that constant plus one.
Why: a client metering spend, enforcing a per-session token budget, or logging usage records values that do not move with the conversation, and a client that cross-checks CountTokens against Converse usage sees two unrelated accountings agree only because both are constant.
Fix: the Converse handler's usage/metrics assembly must derive TokenUsage from the same token-accounting component as Cause 1 (input side) and from the actual generated content (output side), instead of emitting a fixed pair.
Traces: bedrock-runtime-count-tokens-input-forms-agree#task#5.

Cause 3 of 6: CountTokens accepts a modelId that does not support token counting and answers a count, where AWS refuses the request.
AWS: Smithy: CountTokens declares ValidationException (client, httpError 400); modelId targets FoundationModelVersionIdentifier (@length 1..256, @pattern ^[a-zA-Z_\.\-/0-9:]+$). Recorded behavior for a well-formed modelId naming a model with no token-counting support: HTTP 400 with x-amzn-errortype naming the error shape and the fixed message text "The provided model doesn't support counting tokens." — this message has no variable parts; it is fixed text for the whole error class.
Emulator: the same request answers HTTP 200 with an inputTokens body; no $.message and no x-amzn-errortype header are emitted at all.
Why: a client probing which models it may count tokens for concludes every model supports it, and its capability table is wrong for every unsupported model; code that branches on the 400 never takes the fallback path and silently trusts a count the service never produced.
Fix: the CountTokens handler's pre-count model-capability check — after modelId syntax validation and before counting, a modelId that resolves to a model without token-counting support must raise ValidationException (400) with that exact sentence, and the error serializer must set x-amzn-errortype.
Traces: bedrock-runtime-count-tokens-model-id-charset#task#2.

Cause 4 of 6: a modelId that violates the modelId constraints is refused with the generic framework validation template instead of AWS's model-identifier sentence.
AWS: Smithy: CountTokens.modelId targets FoundationModelVersionIdentifier with @length 1..256 and @pattern ^[a-zA-Z_\.\-/0-9:]+$; error ValidationException (400). Recorded behavior for a modelId breaking either constraint (a disallowed character, and a length at the edge): HTTP 400 ValidationException whose message is the fixed sentence "The provided model identifier is invalid." — fixed text with no variable parts; the rejected identifier is NOT echoed and the regex is NOT disclosed.
Emulator: answers 400 but with the generic constraint template, e.g. "1 validation error detected: Value '<the submitted modelId>' at 'modelId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z_\.\-/0-9:]+" — the submitted identifier is echoed back and the internal pattern is exposed.
Why: clients and test suites that match on AWS's refusal text do not recognise the refusal, and the emulator leaks the request value and the model's pattern into a message AWS keeps opaque, so a defensive client cannot distinguish a malformed identifier from any other validation failure.
Fix: the CountTokens modelId validation path must special-case the modelId member so its length/pattern failures render AWS's identifier sentence rather than falling through to the shared constraint-template renderer.
Traces: bedrock-runtime-count-tokens-model-id-charset#task#3 (cluster also covers bedrock-runtime-count-tokens-model-id-length-edge#task#1).

Cause 5 of 6: GetAsyncInvoke refuses a malformed invocationArn with a not-found sentence carrying an unformatted placeholder, instead of AWS's ARN-validity sentence.
AWS: Smithy: GetAsyncInvoke.invocationArn is a required httpLabel targeting InvocationArn (@length 1..2048, @pattern ^arn:aws(-[^:]+)?:bedrock:[a-z0-9-]{1,20}:[0-9]{12}:async-invoke/[a-z0-9]{12}$); errors are AccessDenied/InternalServer/Throttling/ValidationException(400) — GetAsyncInvoke models NO ResourceNotFoundException. Recorded behavior for an invocationArn that does not satisfy that shape: HTTP 400 ValidationException with the fixed message "The provided Async Invoke arn is not valid" — fixed text, no variable parts.
Emulator: answers 400 but with "jobArn: {} is not found." — a not-found sentence about a member name ('jobArn') the operation does not have, with an unsubstituted '{}' format placeholder where a value would go.
Why: the client is told the invocation is absent when the ARN was never well-formed, so retry/poll logic treats a permanent input error as a transient or lifecycle condition and keeps polling an ARN that can never resolve; the literal '{}' also shows the message is not rendered from the request at all.
Fix: the GetAsyncInvoke handler's invocationArn validation — reject the label against the InvocationArn constraints before any state lookup and emit AWS's ARN sentence; the state-lookup miss path must not supply the message for a syntactically invalid ARN, and its own template must stop emitting an unsubstituted placeholder.
Traces: bedrock-runtime-get-async-invoke-arn-length-edge#task#3.

Cause 6 of 6: the ListAsyncInvokes statusEquals enum refusal lists the permitted values in the emulator's own order rather than the order AWS reports.
AWS: Smithy: ListAsyncInvokes.statusEquals is an httpQuery targeting AsyncInvokeStatus, whose declared values are [InProgress, Completed, Failed]; error ValidationException (400). Recorded behavior for an out-of-set value: HTTP 400 with the constraint template whose fixed text is "1 validation error detected: Value '<value>' at 'statusEquals' failed to satisfy constraint: Member must satisfy enum value set: [Completed, InProgress, Failed]" — the quoted value is the request's statusEquals, the member name is 'statusEquals', and the value set is rendered in AWS's order, which is NOT the model's declaration order.
Emulator: emits the same template but with the set as [InProgress, Completed, Failed], i.e. the Smithy declaration order.
Why: a client or conformance test that matches the refusal text, or that parses the permitted set out of the message to populate a picker, sees a message AWS never emits; the ordering is part of the message contract for this error class, so every enum refusal on this member mismatches.
Fix: the ListAsyncInvokes enum-refusal rendering (the shared enum constraint-message renderer as used for AsyncInvokeStatus) must emit the value set in AWS's documented order for this member rather than iterating the model's enum declaration order. The sibling issue 20261216T194527Z-bedrock-agentcore-control-validationexception-orders-multiple-errors-and-enum-value-sets.md records the same ordering fault in another service and does not cover this step.
Traces: bedrock-runtime-list-async-invokes-enum-filter-edges#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 (37 fixtures, 96 steps, 87 passed, 9 mismatched, score 90.6%); emulator up (/__admin/health 200, :44501 accepting). All six clusters are verdict=mismatch, service=bedrock-runtime, with no stub_path and no owning issue.

Cause 1 — bedrock-runtime-count-tokens-input-forms-agree#task#1 (CountTokens, 200 -> 200): "$.inputTokens: value_mismatch (expected 33, got 10)"; cluster affected = task#1, task#2, task#3 (all three input forms).
Cause 2 — bedrock-runtime-count-tokens-input-forms-agree#task#5 (Converse, 200 -> 200): "$.usage.inputTokens: value_mismatch (expected 17, got 10)" and "$.usage.totalTokens: value_mismatch (expected 18, got 11)".
Cause 3 — bedrock-runtime-count-tokens-model-id-charset#task#2 (CountTokens): "status: expected 400, got 200"; "$.message: missing (expected \"The provided model doesn't support counting tokens.\", got None)"; "$headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)".
Cause 4 — bedrock-runtime-count-tokens-model-id-charset#task#3 (CountTokens, 400 -> 400): "$.message: value_mismatch (expected 'The provided model identifier is invalid.', got \"1 validation error detected: Value 'anthropic.claude-haiku-4-5-20251001-v1!0' at 'modelId' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z_\\.\\-/0-9:]+\")"; cluster also covers bedrock-runtime-count-tokens-model-id-length-edge#task#1. (The quoted identifier is that recording's request value; the requirement is the fixed sentence, which carries no request values at all.)
Cause 5 — bedrock-runtime-get-async-invoke-arn-length-edge#task#3 (GetAsyncInvoke, 400 -> 400): "$.message: value_mismatch (expected 'The provided Async Invoke arn is not valid', got 'jobArn: {} is not found.')".
Cause 6 — bedrock-runtime-list-async-invokes-enum-filter-edges#task#1 (ListAsyncInvokes, 400 -> 400): expected "... Member must satisfy enum value set: [Completed, InProgress, Failed]", got "... [InProgress, Completed, Failed]" (same quoted value 'Stopped' and same member name on both sides; only the set order differs).

## Steps to Reproduce
Replay the wire corpus (trace set simparity-wire-aws-v1) against the emulator; the six steps below diverge.

Cause 1: POST /model/{modelId}/count-tokens with a CountTokensInput whose invokeModel member carries a body, then the equivalent converse member, then a third equivalent form (fixture bedrock-runtime-count-tokens-input-forms-agree, task#1-#3). AWS returns the same inputTokens for all three and that number tracks the payload; the emulator returns one fixed number for every payload.
Cause 2: POST /model/{modelId}/converse with the same content (same fixture, task#5) and read usage.inputTokens/usage.totalTokens — AWS reports the conversation's token counts; the emulator reports the Cause-1 constant and constant+1.
Cause 3: POST /model/{modelId}/count-tokens with a well-formed modelId naming a model that does not support token counting (fixture bedrock-runtime-count-tokens-model-id-charset, task#2) — AWS returns 400 ValidationException with x-amzn-errortype and "The provided model doesn't support counting tokens."; the emulator returns 200 with a count.
Cause 4: POST /model/{modelId}/count-tokens with a modelId containing a character outside [a-zA-Z_.\-/0-9:] (same fixture, task#3), and with a modelId at the length edge (fixture bedrock-runtime-count-tokens-model-id-length-edge, task#1) — AWS returns 400 "The provided model identifier is invalid."; the emulator returns the generic pattern-constraint template echoing the identifier.
Cause 5: GET /async-invoke/{invocationArn} with an invocationArn that does not satisfy the InvocationArn pattern/length (fixture bedrock-runtime-get-async-invoke-arn-length-edge, task#3) — AWS returns 400 "The provided Async Invoke arn is not valid"; the emulator returns 400 "jobArn: {} is not found.".
Cause 6: GET /async-invoke?statusEquals=<value outside the enum> (fixture bedrock-runtime-list-async-invokes-enum-filter-edges, task#1) — AWS's 400 lists the set as [Completed, InProgress, Failed]; the emulator lists [InProgress, Completed, Failed].
