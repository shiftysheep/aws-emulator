Issue-Source: trace-sweep-divergence
Issue-Trace: mediapackage-listing-and-validation
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: mediapackage-listing-and-validation
Issue-Shape-Id: com.amazonaws.mediapackage#MediaPackage
Issue-Key: mediapackage|ListChannels|4xx->4xx|$.errors.maxResults
Issue-Finder-Service: com.amazonaws.mediapackage#MediaPackage
Issue-Trace-Services: com.amazonaws.mediapackage#MediaPackage
Issue-Commit: 7677d0ba2c8ef68aeea8fbf804b1c08bb29862c9

# ListChannels 422 renders the maxResults errors entry as an array where MediaPackage answers a bare string

> _Note: this issue was identified against the code base at commit `7677d0ba2c8ef68aeea8fbf804b1c08bb29862c9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListChannels

## Description
One net-new cause, on ListChannels: when MediaPackage refuses a listing because the `maxResults` QUERY PARAMETER carries a page size outside the bound the service enforces, it renders that parameter's entry in the error body's `errors` object as a BARE JSON STRING holding the requirement, and the emulator now renders it as a one-element JSON ARRAY. The refusal itself is otherwise entirely correct — same status, same wire error code, same `message` — so the only diverging JSON path in the step is the container type of `$.errors.maxResults`.

Cause 1 of 1: `maxResults` sent outside the page-size bound on ListChannels (GET /channels?maxResults=<n>).
  AWS: recorded behavior only for the envelope's SHAPE. Smithy (com.amazonaws.mediapackage#MediaPackage, ListChannels): `MaxResults` is `@httpQuery("maxResults")` with `@range(min: 1, max: 1000)`, and ListChannels declares `UnprocessableEntityException` with `httpError` 422, whose only modelled member is `Message`; the model says nothing about the `errors` object, so the recordings are the authority for it. The recorded refusal is HTTP 422 with error code `UnprocessableEntityException`, `message` = the parameter name followed by the requirement ("maxResults must be an integer between <min> and <max>") and `errors` = {"maxResults": "must be an integer between <min> and <max>"} — the requirement as a bare STRING, not wrapped in a list. Fixed text of the requirement: "must be an integer between " + the lower bound + " and " + the upper bound (one sentence for every rejected page size — too small, too large, or not a number at all). Variable parts: the parameter name, which the envelope keys the entry by, and the two bounds, which come from the bound the service enforces for that listing, never from the value the request sent. The emulator's `message` and bounds already MATCH the recording, so its wording and its limits are right; only the JSON type of the `errors` value differs.
  Emulator: status 422 and code `UnprocessableEntityException` are correct and `$.message` matches, but the body answers `errors` = {"maxResults": ["must be an integer between <min> and <max>"]}. Replay reports exactly one diverging path, `$.errors.maxResults: type_mismatch (expected 'must be an integer between 1 and 50', got ['must be an integer between 1 and 50'])`.
  Why: a client decoding this refusal reads `errors.maxResults` as the reason string the service documents for a rejected page size — it displays it, logs it or matches on it. Handed a list instead, a typed SDK or strict decoder fails to decode the error body at all, so a listing refused for a reason the service stated plainly surfaces as an unparseable error rather than "fix this parameter"; a lenient client that stringifies the value shows the caller the bracketed, quoted list instead of the sentence. Pagination loops that auto-correct their page size from the stated bound cannot read the bound back out.
  Fix: the mediapackage crate's error-envelope SERIALIZER, which currently collapses every `errors` entry to a single form. It must again render BOTH entry forms the recordings show — the bare-string requirement entry used by this query-parameter page-size refusal, and the list-of-reasons entry used by the refusals the service decides against state — and the page-size gate that raises this error must produce the string-valued form. This is the opposite half of the already-open issue 20261221T000102Z-mediapackage-422-errors-entry-for-a-refused-request, which reported eight CreateOriginEndpoint member refusals rendered as bare strings where the recordings carry arrays; the serializer was made uniformly list-valued, and this step is the entry the recordings carry as a string. That issue does not cover this one: it is a different operation, a different replay key, and the divergence runs in the opposite direction, so a fixer closing it has already "fixed" everything it names while this step still diverges. No other open issue covers it.
  Traces: mediapackage-listing-and-validation#task#5 (service mediapackage, ListChannels, expected 422, actual 422). Code the cause runs through: the page-size gate `page_size_violation` / `page_size_requirement` -> `member_invalid` (services/service-com-amazonaws-mediapackage-mediapackage/src/state.rs lines 503-526 and 346-350) -> `ServiceError::unprocessable_member` (services/service-com-amazonaws-mediapackage-mediapackage/src/scaffolded.rs lines 378-387), serialized by `SerializableStruct for ServiceError` (same file, lines 452-477), whose map branch writes every entry as a list.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (emulator up, 93 steps: 92 passed, 1 mismatched, 0 errored, 0 blocked; score 98.9%).

The single divergence:
- fixture mediapackage-listing-and-validation, step task#5, service `mediapackage`, operation ListChannels, verdict `mismatch`, expected status 422, actual status 422, affected_count 1 (affected: mediapackage-listing-and-validation#task#5).
- detail: `$.errors.maxResults: type_mismatch (expected 'must be an integer between 1 and 50', got ['must be an integer between 1 and 50'])`.
- divergence_key: `service=mediapackage|ListChannels|status=422->422|keys=$.errors.maxResults`.
- No `stub_path` (the operation is implemented) and no `owned_by` (no open issue carries this replay key).

Recorded (AWS):  {"message": "maxResults must be an integer between <min> and <max>", "errors": {"maxResults": "must be an integer between <min> and <max>"}}
Emulator:        {"message": "maxResults must be an integer between <min> and <max>", "errors": {"maxResults": ["must be an integer between <min> and <max>"]}}

Neither the HTTP status (422), nor the wire error type (`UnprocessableEntityException`, the modelled 422 error of ListChannels), nor `$.message`, nor the bounds stated in the requirement diverge; the reason text the emulator states is the service's. Only the JSON type of the `errors` entry's value differs — scalar string expected, one-element array served.

The emulator's serializer states the uniform rule in its own comment: services/service-com-amazonaws-mediapackage-mediapackage/src/scaffolded.rs lines 460-474 — "Every entry takes one form — the LIST of reasons for its key — so one reason is a list holding it rather than a bare string, whichever step refused the request." The corpus shows that is not true of this entry.

## Steps to Reproduce
1. Start the emulator with the mediapackage service serving.
2. Call ListChannels with a page size outside the bound the service enforces, e.g. `GET /channels?maxResults=0` (also reproducible with a value above the upper bound, or a non-numeric value such as `maxResults=abc`), signed for mediapackage.
3. Observe HTTP 422 with `x-amzn-errortype: UnprocessableEntityException` and the correct `message` ("maxResults must be an integer between <min> and <max>"), but a body whose `errors` entry is an ARRAY:
   {"message": "maxResults must be an integer between <min> and <max>", "errors": {"maxResults": ["must be an integer between <min> and <max>"]}}
   where the recording carries the requirement as a bare string:
   {"message": "maxResults must be an integer between <min> and <max>", "errors": {"maxResults": "must be an integer between <min> and <max>"}}
4. Decode the response with a client that reads `errors.maxResults` as a reason string: it fails to decode (or renders the bracketed list) where the recorded body decodes.
5. Re-replay fixture mediapackage-listing-and-validation step task#5 to confirm the fix; re-replay the CreateOriginEndpoint steps named in open issue 20261221T000102Z-mediapackage-422-errors-entry-for-a-refused-request as well, so that restoring the string form for this entry does not regress the entries the corpus records as arrays.
