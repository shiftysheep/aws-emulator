Issue-Source: trace-sweep-divergence
Issue-Trace: apigatewayv2-api-tag-key-value-boundaries
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: apigatewayv2-api-tag-key-value-boundaries
Issue-Shape-Id: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Key: apigatewayv2|TagResource|4xx->4xx|$
Issue-Key: apigatewayv2|TagResource|4xx->2xx|$
Issue-Key: apigatewayv2|TagResource|4xx->2xx|$headers.content-length
Issue-Key: apigatewayv2|TagResource|4xx->2xx|$headers.x-amzn-errortype
Issue-Key: apigatewayv2|TagResource|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Commit: ce106bb55456b0c72a5a64790e412387dd156bf3

# apigatewayv2 TagResource tag-key refusals diverge: reserved aws: keys accepted and the constraint body is mis-serialized

> _Note: this issue was identified against the code base at commit `ce106bb55456b0c72a5a64790e412387dd156bf3`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TagResource

## Description
Two net-new causes in the apigatewayv2 TagResource tag-key refusal path (POST /v2/tags/{ResourceArn}). Both were found replaying the fixture apigatewayv2-api-tag-key-value-boundaries, and both concern what the service does with a tag key the caller may not set. THIS ISSUE CARRIES 2 CAUSES; both must be closed before it is submitted.

--- Cause 1 of 2: the tag-key constraint refusal body is serialized differently from AWS's recorded body (fixture apigatewayv2-api-tag-key-value-boundaries, step task#4; same cluster also task#5) ---

AWS: recorded behavior only for the key window itself — the Smithy model (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json) binds TagResource.Tags to map Tags{key: __string, value: StringWithLengthBetween1And1600} and places NO @length or @pattern on the key, so the 1..128 key window is not modelled; the operation models BadRequestException (HTTP 400, member Message with jsonName "message"). The recording shows AWS answering HTTP 400 with the constraint-framework sentence whose fixed text is "<N> validation error detected: Value '<rejected value>' at '<member>' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]" — fixed text being everything outside the angle brackets, with the rejected map rendered as {<key>=<value>} and the member name (here addedTags) taken from the request's tag collection. Crucially, the recorded response body at the root is a JSON STRING, not a JSON object: the replay compares expected '{"message": "1 validation error detected: ..."}' as a string against the emulator's parsed object.

Emulator: answers HTTP 400 and reproduces that sentence verbatim (same count, same rejected pair, same member name addedTags, same constraint list), but serializes the payload as a bare JSON object, so the replay reports the root-level divergence `$: type_mismatch (expected '{"message": "1 validation error detected: Value \'{kkk...=v}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}', got {'message': "1 validation error detected: ..."})`. Hypothesis: AWS delivers this particular constraint-framework refusal with the `{"message": ...}` document escaped/quoted at the top level (the recorded bytes carry backslash escapes the emulator's body does not), which is why the recorded body parses to a string while the emulator's parses to an object; the status and the message text themselves agree.

Why: a client that parses this refusal as AWS actually frames it — or one that compares the raw body — does not see the same document the real service sends, so error handling written against recorded API Gateway v2 traffic reads the refusal payload differently against the emulator even though the human-readable sentence is right. Anything byte-comparing the error body (proxies, replay harnesses, recorded-response assertions) diverges on every tag-key constraint refusal.

Fix: the serializer for this refusal — the error channel that renders BadRequestException for the apigatewayv2 tag plane (crate::scaffolded's error rendering behind services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/ops/tag_resource.rs, where the message is built at lines 159-167 by crate::state::tag_entry_bounds::validate_tag_entries). The 400 status and the sentence are already correct; only the root-level framing/escaping of the body needs to match the recording.

Traces: apigatewayv2-api-tag-key-value-boundaries#task#4 (representative), apigatewayv2-api-tag-key-value-boundaries#task#5.

--- Cause 2 of 2: a reserved "aws:"-prefixed tag key is accepted and stored instead of being refused (fixture apigatewayv2-api-tag-key-value-boundaries, step task#6) ---

AWS: recorded behavior only — the model places no @pattern on the Tags key, but the recording shows AWS refusing a TagResource whose tag collection carries a key beginning with the reserved "aws:" prefix with HTTP 400 and the body {"message": "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)"}, plus an x-amzn-errortype header and a Content-Length. That message is ALL fixed text — it names no value from the request and no value from state, so it is reproduced exactly as quoted, for any key whose prefix matches aws: in any letter case.

Emulator: accepts the request. The replay reports `status: expected 400, got 204` and `$: empty_body (expected {'message': 'Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)'}, got {})`, with `$headers.x-amzn-errortype` and `$headers.content-length` both missing. The handler at services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/ops/tag_resource.rs weighs only three things — the per-entry key/value windows (crate::state::tag_entry_bounds::validate_tag_entries, lines 159-167), the ARN parse (line 175), and the resultant tag-set ceiling (crate::state::tag_set_bound::validate_resultant_tag_set, lines 209-216) — and then merges the entries into the resource's stored tags (lines 217-219). There is no reserved-prefix rule anywhere on that path, so the aws:-prefixed key is written onto the resource and the no-content success is returned. (Note the same success path also answers with TAG_WRITE_NO_CONTENT_STATUS rather than the `code: 201` the model declares for TagResource; that is the status seen here, 204.)

Why: a client relying on AWS's behaviour is told its write succeeded and believes the aws:-prefixed key is now on the resource, while on real AWS the call fails and nothing changes. Worse, the emulator's state then contains a reserved-namespace tag AWS can never hold, so subsequent reads (GetTags / the resource's own reader) report a tag set that is unreachable on the real service, and code whose error path depends on this refusal (validating user-supplied tag keys before a bulk write) is never exercised.

Fix: the TagResource handler's validation in the apigatewayv2 crate — the shared per-entry tag validation the tag plane already funnels through (crate::state::tag_entry_bounds / crate::state::tag_key_bound, called from src/ops/tag_resource.rs lines 159-167), so that the same reserved-prefix refusal is answered by every writer of this service's tag collections, before any resource is resolved and before any merge.

Traces: apigatewayv2-api-tag-key-value-boundaries#task#6.

No open issue covers either cause: the existing apigatewayv2 issues concern the WebSocket/execute-api data plane, custom-domain and ApiEndpoint publication, 204 Content-Length framing (20261117T231134Z-apigatewayv2-204-delete-responses-omit-the-content-length.md, about delete responses) and CreateApi/UpdateApi RouteSelectionExpression validation — none touches the tag-key refusal contract of TagResource.

## Evidence
Replay of trace set simparity-wire-aws-v1 (169 fixtures, 1505 steps, 1469 passed).

Cause 1 — fixture apigatewayv2-api-tag-key-value-boundaries, step task#4, operation TagResource, verdict mismatch, expected_status 400, actual_status 400, affected also task#5:
  detail: $: type_mismatch (expected '{"message": "1 validation error detected: Value \'{kkkkkkkk...(129 chars)...=v}\' at \'addedTags\' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"}', got {'message': "1 validation error detected: Value '{kkkkkkkk...=v}' at 'addedTags' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 128, Member must have length greater than or equal to 1]"})
  i.e. expected body parses to a JSON string; the emulator's parses to a JSON object. Status and message text agree.

Cause 2 — fixture apigatewayv2-api-tag-key-value-boundaries, step task#6, operation TagResource, verdict mismatch, expected_status 400, actual_status 204:
  detail: status: expected 400, got 204
          $: empty_body (expected {'message': 'Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)'}, got {})
          $headers.content-length: missing (expected '<shaped-not-asserted>', got None)
          $headers.x-amzn-errortype: missing (expected '<shaped-not-asserted>', got None)

Model evidence (services/service-com-amazonaws-apigatewayv2-apigatewayv2/smithy-model/com-amazonaws-apigatewayv2-apigatewayv2.json): TagResource POST /v2/tags/{ResourceArn}, code 201, input {ResourceArn (__string, @httpLabel, required), Tags (map Tags, jsonName "tags")}; errors BadRequestException(400), ConflictException(409), NotFoundException(404), TooManyRequestsException(429). Shape Tags: map key __string (NO length/pattern constraint), value StringWithLengthBetween1And1600 — so neither the 1..128 key window nor the aws:-prefix rule is modelled; both are recorded behavior only.

Source evidence: services/service-com-amazonaws-apigatewayv2-apigatewayv2/src/ops/tag_resource.rs lines 135-137 (SUCCESS_STATUS = crate::state::TAG_WRITE_NO_CONTENT_STATUS), 159-167 (per-entry key/value window refusal, the only key check), 175-179 (ARN parse), 209-216 (resultant tag-set ceiling), 217-219 (unconditional merge of the requested entries). No reserved-prefix check exists on this path.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay the wire corpus simparity-wire-aws-v1 (replay_wire_corpus), or replay fixture apigatewayv2-api-tag-key-value-boundaries on its own.
3. Cause 1 — step task#4 (and task#5): call apigatewayv2 TagResource (POST /v2/tags/{ResourceArn}) on an existing HTTP API's ARN with a tag collection whose key is 129 characters long. The emulator answers 400 with the right sentence but the body is framed as a JSON object, while the recorded AWS body at the root is a JSON string: the replay reports `$: type_mismatch`.
4. Cause 2 — step task#6: call TagResource on the same API ARN with a tag key beginning with `aws:` (any letter case). Expect HTTP 400 with x-amzn-errortype and body {"message": "Invalid tag key. Customers cannot set tag keys starting with aws: (case insensitive)"}; the emulator answers 204 with an empty body and stores the reserved key, which a following GetTags on the same ARN then reports.
