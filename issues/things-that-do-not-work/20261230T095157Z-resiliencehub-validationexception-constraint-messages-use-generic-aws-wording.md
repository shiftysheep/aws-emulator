Issue-Source: trace-sweep-divergence
Issue-Trace: resiliencehub-app-client-token-length-bounds
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: resiliencehub-app-client-token-length-bounds resiliencehub-grouping-rejection-batch-size-bounds resiliencehub-recommendation-status-batch-size-bounds resiliencehub-list-metrics-sort-field-length resiliencehub-resiliency-policy-rto-lower-bound
Issue-Shape-Id: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Key: resiliencehub|CreateApp|4xx->4xx|$.message
Issue-Key: resiliencehub|RejectResourceGroupingRecommendations|4xx->4xx|$.message
Issue-Key: resiliencehub|BatchUpdateRecommendationStatus|4xx->4xx|$.message
Issue-Key: resiliencehub|ListMetrics|4xx->4xx|$.message
Issue-Key: resiliencehub|CreateResiliencyPolicy|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Trace-Services: com.amazonaws.resiliencehub#AwsResilienceHub
Issue-Commit: e46d59247a2d71f743bff3e5901ae132a8613e43

# resiliencehub ValidationException constraint messages use generic AWS wording instead of the bracketed JSON-schema form

> _Note: this issue was identified against the code base at commit `e46d59247a2d71f743bff3e5901ae132a8613e43`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApp

## Description
FIVE causes, one root fault: every modeled-constraint refusal this service serves answers HTTP 400 ValidationException with the generic AWS-Query/EC2-style message template ("N validation error(s) detected: Value '<v>' at '<path>' failed to satisfy constraint: Member must ..."), whereas AWS Resilience Hub words constraint failures as a single bracketed list of the violated JSON-schema constraints. In all five clusters the HTTP status (400) and the error class (ValidationException) already agree with the recording and `$.message` is the ONLY diverging key, so the fault is in the shared constraint-violation message renderer the request walk refuses through, not in any one handler's decision to refuse. A fixer must close ALL FIVE causes below before submitting; each is a separate recorded step on a separate operation and each must be re-replayed individually.

Not already filed: none of these five clusters carries a stub_path or an owned_by. The open issue 20261229T125326Z-resiliencehub-draft-resolution-never-leaves-pending-arn-typed describes the SAME wording fault from the behavioral suite (its causes 3 and 4, CreateApp clientToken over-maximum and an unknown enum value), but it is a behavioral issue and carries NO wire replay key for any step below, so it covers none of them; the resiliencehubv2 issue 20261229T125725Z-resiliencehubv2-validationexception-messages-emit-raw-json-schema-text is a different service. Closing this issue should also fix the length/pattern and enum templates that behavioral issue names, but these five wire steps are what gates it here.

Cause 1 of 5: CreateApp with an EMPTY clientToken (below the member's minimum length) — fixture resiliencehub-app-client-token-length-bounds, step task#1.
  AWS: Smithy: CreateApp (restJson1, POST /create-app, success 200) takes clientToken -> ClientToken with @length min 1, max 63 and @pattern ^[A-Za-z0-9_.-]{0,63}$; the modeled refusal is ValidationException (errorKind client, httpError 400, member message -> String500 @length 1..500). Recorded behavior only for the WORDING: the recorded AWS 400 body's message is the bracketed JSON-schema clause `[string "<value>" is too short (length: <actual>, required minimum: <min>)]`. Fixed text: `[string "`, `" is too short (length: `, `, required minimum: `, `)]`. Variable parts taken from the request and the model: the rejected value, its actual length, and the minimum the member's @length declares. Required: HTTP 400, error code ValidationException, and that message.
  Emulator: answers 400 ValidationException with "1 validation error detected: Value '' at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1" (replay detail: `$.message: value_mismatch (expected '[string "" is too short (length: 0, required minimum: 1)]', got "1 validation error detected: Value '' at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1")`).
  Why: the message is part of the refusal contract. A client, test or operator that matches Resilience Hub's documented bracketed wording does not recognise the refusal, and tooling that parses the bracketed clause list to report WHICH constraint failed gets a string it cannot parse.
  Fix: the shared boundary constraint validator's message renderer for @length-minimum violations, on the path this service's operations deserialize/validate through — not the CreateApp handler, which never sees the request.
  Traces: resiliencehub-app-client-token-length-bounds#task#1.

Cause 2 of 5: RejectResourceGroupingRecommendations with more `entries` than the list's maximum — fixture resiliencehub-grouping-rejection-batch-size-bounds, step task#2.
  AWS: Smithy: RejectResourceGroupingRecommendations (restJson1, POST /reject-resource-grouping-recommendations, 200) takes entries -> RejectGroupingRecommendationEntries, required, @length min 1 max 30; refusal ValidationException (client, 400). Recorded behavior only for the wording: AWS answers the bracketed clause `[array is too long: must have at most <max> elements but instance has <count> elements]`. Fixed text: `[array is too long: must have at most `, ` elements but instance has `, ` elements]`; the maximum comes from the model and the element count from the request.
  Emulator: answers 400 with "1 validation error detected: Value '31 items' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 30" (replay detail: `$.message: value_mismatch (expected '[array is too long: must have at most 30 elements but instance has 31 elements]', got "1 validation error detected: Value '31 items' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 30")`).
  Why: same consequence as cause 1, on the collection class of refusal — and the emulator additionally invents a pseudo-value ("31 items") that no AWS message carries. It is listed separately because it is a second message template in the validation layer and is not closed by fixing the string-length renderer.
  Fix: the same shared constraint validator's message renderer, its collection-@length (array too long) template.
  Traces: resiliencehub-grouping-rejection-batch-size-bounds#task#2 (cluster also hit at task#3 of the same fixture).

Cause 3 of 5: BatchUpdateRecommendationStatus with more `requestEntries` than the list's maximum — fixture resiliencehub-recommendation-status-batch-size-bounds, step task#2.
  AWS: Smithy: BatchUpdateRecommendationStatus (restJson1, POST /batch-update-recommendation-status, 200) takes requestEntries -> UpdateRecommendationStatusRequestEntries, required, @length min 1 max 50; refusal ValidationException (client, 400). Recorded behavior only for the wording: the same bracketed array template as cause 2, with this member's own maximum and the request's element count.
  Emulator: answers 400 with "1 validation error detected: Value '51 items' at 'requestEntries' failed to satisfy constraint: Member must have length less than or equal to 50" (replay detail: `$.message: value_mismatch (expected '[array is too long: must have at most 50 elements but instance has 51 elements]', got ...)`).
  Why: same as cause 2. Listed separately because it is a distinct recorded step on a distinct operation that a fixer must re-replay to confirm the renderer change reaches every batch operation, not only the grouping one.
  Fix: the same collection-@length message template in the shared constraint validator.
  Traces: resiliencehub-recommendation-status-batch-size-bounds#task#2 (cluster also hit at task#3).

Cause 4 of 5: ListMetrics with a `sorts` entry whose `field` exceeds its string maximum — fixture resiliencehub-list-metrics-sort-field-length, step task#2.
  AWS: Smithy: ListMetrics (restJson1, POST /list-metrics, 200, readonly, paginated) takes sorts -> SortList (@length 0..50) whose entry carries a `field` string bounded at 255 characters; refusal ValidationException (client, 400). Recorded behavior only for the wording: AWS answers the bracketed clause `[string "<value>" is too long (length: <actual>, maximum allowed: <max>)]` — fixed text `[string "`, `" is too long (length: `, `, maximum allowed: `, `)]`, with the rejected value, its length and the modeled maximum filled in from the request and the model. Note AWS's clause names NO member path: it does not say "at 'sorts.1.member.field'".
  Emulator: answers 400 with "1 validation error detected: Value '<256-char value>' at 'sorts.1.member.field' failed to satisfy constraint: Member must have length less than or equal to 255" (replay detail: `$.message: value_mismatch (expected '[string "Application Name xxxx…" is too long (length: 256, maximum allowed: 255)]', got "1 validation error detected: Value 'Application Name xxxx…' at 'sorts.1.member.field' failed to satisfy constraint: Member must have length less than or equal to 255")`).
  Why: same as cause 1, and here the emulator also leaks a Smithy member path (`sorts.1.member.field`) that is an artifact of its own validator, not anything AWS emits.
  Fix: the same shared constraint validator's string-@length-maximum template, which must render the bracketed clause for a nested member too rather than a member path.
  Traces: resiliencehub-list-metrics-sort-field-length#task#2 (cluster also hit at task#3).

Cause 5 of 5: CreateResiliencyPolicy with a negative `rtoInSecs` (below the numeric minimum) — fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#1.
  AWS: Smithy: CreateResiliencyPolicy (restJson1, POST /create-resiliency-policy, 200) takes policy -> DisruptionPolicy, a map of DisruptionType to FailurePolicy whose rtoInSecs/rpoInSecs carry @range min 0; refusal ValidationException (client, 400). Recorded behavior only for the wording: AWS answers the bracketed clause list `[numeric instance is lower than the required minimum (minimum: <min>, found: <value>), format attribute "int32" not supported]` — fixed text `[numeric instance is lower than the required minimum (minimum: `, `, found: `, `), format attribute "int32" not supported]`, with the modeled minimum and the request's value filled in; the second clause is fixed text AWS's JSON-schema validator always appends for an int32 member.
  Emulator: answers 400 with "1 validation error detected: Value '-1' at 'policy.Software.member.rtoInSecs' failed to satisfy constraint: Member must have value greater than or equal to 0" (replay detail: `$.message: value_mismatch (expected '[numeric instance is lower than the required minimum (minimum: 0, found: -1), format attribute "int32" not supported]', got "1 validation error detected: Value '-1' at 'policy.Software.member.rtoInSecs' failed to satisfy constraint: Member must have value greater than or equal to 0")`).
  Why: same as cause 1, on the numeric-@range class of refusal; a client reading the bracketed clause list to learn the violated bound (and that the member is an int32) gets nothing parseable.
  Fix: the same shared constraint validator's numeric-@range template, including the trailing int32 format clause AWS appends.
  Traces: resiliencehub-resiliency-policy-rto-lower-bound#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator up — /__admin/health answered 200 and the :40375 data listener accepts; 15 fixtures replayed, 134 steps: 104 passed, 30 mismatched, 0 errored, 0 blocked; score 77.6%; bootstrap_signal false). Five mismatch clusters, all verdict=mismatch, all with `$.message` as the ONLY diverging key and expected_status == actual_status == 400:

Cause 1 — divergence_key: service=resiliencehub|CreateApp|status=400->400|keys=$.message
  representative: fixture resiliencehub-app-client-token-length-bounds, step task#1; affected (1): resiliencehub-app-client-token-length-bounds#task#1
  detail: $.message: value_mismatch (expected '[string "" is too short (length: 0, required minimum: 1)]', got "1 validation error detected: Value '' at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1")

Cause 2 — divergence_key: service=resiliencehub|RejectResourceGroupingRecommendations|status=400->400|keys=$.message
  representative: fixture resiliencehub-grouping-rejection-batch-size-bounds, step task#2; affected (2): resiliencehub-grouping-rejection-batch-size-bounds#task#2, resiliencehub-grouping-rejection-batch-size-bounds#task#3
  detail: $.message: value_mismatch (expected '[array is too long: must have at most 30 elements but instance has 31 elements]', got "1 validation error detected: Value '31 items' at 'entries' failed to satisfy constraint: Member must have length less than or equal to 30")

Cause 3 — divergence_key: service=resiliencehub|BatchUpdateRecommendationStatus|status=400->400|keys=$.message
  representative: fixture resiliencehub-recommendation-status-batch-size-bounds, step task#2; affected (2): resiliencehub-recommendation-status-batch-size-bounds#task#2, resiliencehub-recommendation-status-batch-size-bounds#task#3
  detail: $.message: value_mismatch (expected '[array is too long: must have at most 50 elements but instance has 51 elements]', got "1 validation error detected: Value '51 items' at 'requestEntries' failed to satisfy constraint: Member must have length less than or equal to 50")

Cause 4 — divergence_key: service=resiliencehub|ListMetrics|status=400->400|keys=$.message
  representative: fixture resiliencehub-list-metrics-sort-field-length, step task#2; affected (2): resiliencehub-list-metrics-sort-field-length#task#2, resiliencehub-list-metrics-sort-field-length#task#3
  detail: $.message: value_mismatch (expected '[string "Application Name xxxxxxxx…(256 chars)" is too long (length: 256, maximum allowed: 255)]', got "1 validation error detected: Value 'Application Name xxxxxxxx…(256 chars)' at 'sorts.1.member.field' failed to satisfy constraint: Member must have length less than or equal to 255")

Cause 5 — divergence_key: service=resiliencehub|CreateResiliencyPolicy|status=400->400|keys=$.message
  representative: fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#1; affected (1): resiliencehub-resiliency-policy-rto-lower-bound#task#1
  detail: $.message: value_mismatch (expected '[numeric instance is lower than the required minimum (minimum: 0, found: -1), format attribute "int32" not supported]', got "1 validation error detected: Value '-1' at 'policy.Software.member.rtoInSecs' failed to satisfy constraint: Member must have value greater than or equal to 0")

(The long string values above are per-run fixture payloads; only the message TEMPLATE and the modeled bounds are requirements.)

Model citations (services/service-com-amazonaws-resiliencehub-awsresiliencehub/smithy-model/com-amazonaws-resiliencehub-awsresiliencehub.json):
  CreateApp.clientToken = ClientToken, @length 1..63, @pattern ^[A-Za-z0-9_.-]{0,63}$; ValidationException client/400, message -> String500 @length 1..500.
  RejectResourceGroupingRecommendations.entries = RejectGroupingRecommendationEntries, required, @length 1..30.
  BatchUpdateRecommendationStatus.requestEntries = UpdateRecommendationStatusRequestEntries, required, @length 1..50.
  ListMetrics.sorts = SortList @length 0..50 (entry field bounded at 255).
  CreateResiliencyPolicy.policy = DisruptionPolicy (map of DisruptionType -> FailurePolicy, rtoInSecs/rpoInSecs @range min 0).

Emulator source backing the diagnosis: the handlers do not build these messages — services/service-com-amazonaws-resiliencehub-awsresiliencehub/src/ops/create_resiliency_policy.rs:181-189 documents that "The boundary constraint validator already refused every modeled constraint on this input, INCLUDING each enum member's value set and FailurePolicy's @range(min: 0) on rtoInSecs/rpoInSecs", i.e. the wording comes from the shared validator ahead of `handle`, which is why all five operations emit the identical generic template.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus). Each cause below is one recorded step; all five must be re-replayed after a fix.
2. Cause 1 — fixture resiliencehub-app-client-token-length-bounds, step task#1: POST /create-app with a valid `name` and clientToken="" (empty). Observe HTTP 400 ValidationException whose message is "1 validation error detected: Value '' at 'clientToken' failed to satisfy constraint: Member must have length greater than or equal to 1" instead of '[string "" is too short (length: 0, required minimum: 1)]'.
3. Cause 2 — fixture resiliencehub-grouping-rejection-batch-size-bounds, step task#2: POST /reject-resource-grouping-recommendations with a valid appArn and 31 entries (one over the modeled 30). Observe the generic "...Value '31 items' at 'entries'..." message instead of '[array is too long: must have at most 30 elements but instance has 31 elements]'.
4. Cause 3 — fixture resiliencehub-recommendation-status-batch-size-bounds, step task#2: POST /batch-update-recommendation-status with 51 requestEntries (one over the modeled 50). Same generic template instead of the bracketed array clause.
5. Cause 4 — fixture resiliencehub-list-metrics-sort-field-length, step task#2: POST /list-metrics with sorts=[{field: <256-character string>, ...}] (one over 255). Observe the generic message naming the Smithy member path 'sorts.1.member.field' instead of '[string "<value>" is too long (length: 256, maximum allowed: 255)]'.
6. Cause 5 — fixture resiliencehub-resiliency-policy-rto-lower-bound, step task#1: POST /create-resiliency-policy with policy.Software.rtoInSecs = -1. Observe the generic message instead of '[numeric instance is lower than the required minimum (minimum: 0, found: -1), format attribute "int32" not supported]'.
7. In every case the HTTP status (400) and the error code (ValidationException) already match the recording; only `$.message` diverges.
