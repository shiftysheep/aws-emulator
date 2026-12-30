Issue-Source: trace-sweep-divergence
Issue-Trace: personalize-runtime-action-recommendations-num-results-bounds
Issue-Step: task#4
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: personalize-runtime-action-recommendations-num-results-bounds personalize-runtime-personalized-ranking-context-value-length-bound personalize-runtime-ranking-input-item-id-length-limit personalize-runtime-ranking-context-key-length-limit personalize-runtime-recommendations-promotion-filter-value-key-length-limit personalize-runtime-recommendations-promotion-filter-value-length-bounds personalize-runtime-recommendations-promotion-filter-values-key-pattern personalize-runtime-recommendations-promotion-name-length-bounds
Issue-Shape-Id: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Key: personalize-runtime|GetActionRecommendations|4xx->4xx|$.message
Issue-Key: personalize-runtime|GetPersonalizedRanking|4xx->4xx|$.message
Issue-Key: personalize-runtime|GetPersonalizedRanking|4xx->4xx|$headers.x-amzn-errortype
Issue-Key: personalize-runtime|GetRecommendations|4xx->4xx|$.message
Issue-Key: personalize-runtime|GetRecommendations|4xx->4xx|$headers.x-amzn-errortype
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Trace-Services: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: 511b1d820617fb2826069ca12b2dbbfc2cd85776

# Personalize Runtime boundary constraint refusals: missing nested-map validation and misworded clauses

> _Note: this issue was identified against the code base at commit `511b1d820617fb2826069ca12b2dbbfc2cd85776`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRecommendations

## Description
Replaying the wire corpus against the emulator produced 9 mismatched steps on personalize-runtime, all on how the request boundary refuses a constraint violation. They cluster into 5 distinct causes, ALL of which must be fixed and re-replayed. Related but NOT covering: open issue 20261228T175008Z-personalize-runtime-getrecommendations-error-response--r9.md (a promotion's filterValues *binding* failure named against the top-level member) — that is a different code path (filter binding in state) from the boundary constraint validation below.

Cause 1 of 5: GetActionRecommendations renders the service's numResults ceiling as a modeled-constraint violation.
AWS: Smithy: GetActionRecommendations.numResults -> NumResults is `@range(min: 0)` with NO modeled maximum, so the 100-result ceiling is a service-side runtime rule and not a boundary @range clause. The recorded response is HTTP 400 InvalidInputException whose message is the bare sentence `NumResults cannot be greater than 100`. Fixed text: the whole sentence; the only variable part is the limit (100), which is the service ceiling, not a request value. Notably the message carries NO `N validation error(s) detected:` prefix and no `Value at '...' failed to satisfy constraint:` clause, because it is not a boundary validation error.
Emulator: answers HTTP 400 with `Value at 'numResults' failed to satisfy constraint: Member must have value less than or equal to 100` — i.e. it invents a modeled @range max and reports the ceiling through the generic constraint-clause renderer.
Why: a client that keys off the message (or that parses the `N validation errors detected` boundary-error form to enumerate offending members) sees a member-constraint failure where AWS reports a plain service rule, and sees a constraint AWS's model does not contain; SDK-level constraint introspection and operator log matching both diverge.
Fix: the GetActionRecommendations handler's numResults check — it must raise the service-rule InvalidInputException sentence directly instead of going through the shared constraint-clause renderer.
Traces: personalize-runtime-action-recommendations-num-results-bounds#task#4.

Cause 2 of 5: map-value length violations are named by `<member>.<key>` and emit a single bare clause instead of AWS's `Map value must satisfy constraint: [...]` form.
AWS: Smithy: GetPersonalizedRanking.context -> Context is a map whose value target AttributeValue is `@length(min: 0, max: 1000)`. A value over that bound is refused HTTP 400 InvalidInputException with `1 validation error detected: Value at 'context' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 1000, Member must have length greater than or equal to 0]`. Fixed text: the `N validation error(s) detected:` prefix, `Value at '<path>' failed to satisfy constraint: Map value must satisfy constraint: [` ... `]`, and the bracketed clause list naming BOTH modeled bounds, max first then min. Variable parts: the error count, the member path, and the bound values from the model. The path is the MAP MEMBER itself (`context`) — the offending key is never appended.
Emulator: answers HTTP 400 with `1 validation error detected: Value at 'context.DEVICE' failed to satisfy constraint: Member must have length less than or equal to 1000` — it appends the offending map key to the path and emits one scalar clause rather than the bracketed `Map value must satisfy constraint: [...]` pair. (`DEVICE` is the recording's key, not part of the required text; the defect is that any key is appended at all.)
Why: a client correlating the reported path back to a request member cannot resolve `context.DEVICE` against the modeled input shape, and a client that asserts on the complete clause list loses the min bound; the same renderer governs every map-valued member of the service, so the wording is wrong service-wide.
Fix: the shared boundary validation / constraint-clause renderer used by the personalize-runtime ops (service_common::validation as consumed from the crate's op modules) — map value violations must be reported against the map member with the aggregated `Map value must satisfy constraint: [...]` clause list.
Traces: personalize-runtime-personalized-ranking-context-value-length-bound#task#2, plus personalize-runtime-ranking-input-item-id-length-limit#task#2 in the same cluster.

Cause 3 of 5: GetPersonalizedRanking does not validate context map KEYS at the boundary — it reaches campaign lookup first.
AWS: Smithy: GetPersonalizedRanking.context -> Context key target AttributeName is `@length(min: 0, max: 150)` and `@pattern("^[A-Za-z\\d_]+$")`. An over-long key is refused HTTP 400 InvalidInputException with `1 validation error detected: Value at 'context' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 150, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [A-Za-z\\d_]+]`. Fixed text: the prefix, `Value at '<path>' failed to satisfy constraint: Map keys must satisfy constraint: [` ... `]` and the three clauses in that order (max length, min length, pattern); variable parts are the error count, the path and the modeled bounds/pattern. Boundary validation runs BEFORE any resource resolution, so a malformed request never reaches campaign lookup.
Emulator: skips key validation entirely and answers the campaign-resolution refusal instead — HTTP 400, x-amzn-errortype `InvalidInputException`, message `<campaignArn> does not exist or is not active yet.` (the recorded ARN is a per-run generated value and is not itself a requirement).
Why: a client sending a malformed context key is told its campaign does not exist, so it retries against a campaign that is actually fine and never learns which member it must correct; worse, the same request would succeed-then-fail differently once the campaign exists, making the validation non-deterministic from the caller's view.
Fix: GetPersonalizedRanking's input validation — map key constraints (length and pattern) must be enforced at the request boundary, ahead of the handler's campaign/state lookup.
Traces: personalize-runtime-ranking-context-key-length-limit#task#2.

Cause 4 of 5: GetRecommendations does not validate the nested promotion's filterValues map at the boundary — it also reaches campaign lookup first.
AWS: Smithy: GetRecommendations.promotions -> Promotion.filterValues -> FilterValues has key target FilterAttributeName `@length(min: 0, max: 50)` + `@pattern("^[A-Za-z0-9_]+$")` and value target FilterAttributeValue `@length(min: 0, max: 1000)`. A violating key is refused HTTP 400 InvalidInputException with `1 validation error detected: Value at 'promotions.1.member.filterValues' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 50, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [A-Za-z0-9_]+]`. Fixed text as in cause 3; the variable parts are the error count, the list-element path (`promotions.<position>.member.<member>`), and the modeled bounds/pattern. Again this precedes resource resolution.
Emulator: answers the campaign-resolution refusal — HTTP 400, x-amzn-errortype `InvalidInputException`, `<campaignArn> does not exist or is not active yet.` — so nested list/struct/map members are not constraint-checked at all.
Why: identical to cause 3, and it hides the one member path a caller needs (`promotions.1.member.filterValues`) behind an unrelated not-found sentence; a client cannot distinguish a bad promotion payload from a missing campaign.
Fix: GetRecommendations' input validation (services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/ops/get_recommendations.rs) — the boundary must walk into promotions[].filterValues and apply the modeled key/value length and pattern constraints before state lookup.
Traces: personalize-runtime-recommendations-promotion-filter-value-key-length-limit#task#2, and in the same cluster personalize-runtime-recommendations-promotion-filter-value-length-bounds#task#1, personalize-runtime-recommendations-promotion-filter-value-length-bounds#task#3, personalize-runtime-recommendations-promotion-filter-values-key-pattern#task#1.

Cause 5 of 5: the @pattern clause drops the pattern's leading `^` anchor.
AWS: Smithy: GetRecommendations.promotions -> Promotion.name -> Name is `@length(min: 1, max: 63)` + `@pattern("^[a-zA-Z0-9][a-zA-Z0-9\\-_]*$")`. A name violating both is refused HTTP 400 InvalidInputException with `2 validation errors detected: Value at 'promotions.1.member.name' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'promotions.1.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9][a-zA-Z0-9\\-_]*`. Fixed text: the prefix, the two clauses joined by `; `, and the literal `Member must satisfy regular expression pattern: ` followed by the pattern as the service renders it — which RETAINS the leading `^` and omits only the trailing `$`. Variable parts: the error count, the path and the pattern/bound from the model.
Emulator: emits the same two clauses but renders the pattern as `[a-zA-Z0-9][a-zA-Z0-9\\-_]*`, stripping the leading `^` as well, so the pattern a client is told to satisfy is not the one the service enforces (the emulator's form also matches unanchored substrings).
Why: a client or test that echoes the advertised pattern to its user, or compiles it to pre-validate input, gets a strictly weaker expression than the service applies and will submit requests that are refused again.
Fix: the shared constraint-clause renderer's pattern formatting — strip only the trailing `$`, keep the leading `^`.
Traces: personalize-runtime-recommendations-promotion-name-length-bounds#task#3.

## Evidence
Replay of trace set simparity-wire-aws-v1 (27 fixtures, 68 steps, 59 passed, 9 mismatched, score 86.8%); emulator up (/__admin/health 200). All 9 mismatches are personalize-runtime, clustering into the 5 causes above.

Cause 1 — fixture personalize-runtime-action-recommendations-num-results-bounds, step task#4, GetActionRecommendations, status 400 -> 400:
  expected $.message: 'NumResults cannot be greater than 100'
  actual   $.message: "Value at 'numResults' failed to satisfy constraint: Member must have value less than or equal to 100"

Cause 2 — fixture personalize-runtime-personalized-ranking-context-value-length-bound, step task#2, GetPersonalizedRanking, status 400 -> 400 (cluster also covers personalize-runtime-ranking-input-item-id-length-limit#task#2):
  expected $.message: "1 validation error detected: Value at 'context' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 1000, Member must have length greater than or equal to 0]"
  actual   $.message: "1 validation error detected: Value at 'context.DEVICE' failed to satisfy constraint: Member must have length less than or equal to 1000"

Cause 3 — fixture personalize-runtime-ranking-context-key-length-limit, step task#2, GetPersonalizedRanking, status 400 -> 400:
  expected $.message: "1 validation error detected: Value at 'context' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 150, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [A-Za-z\\d_]+]"
  actual   $.message: 'arn:aws:personalize:us-west-2:000000000000:campaign/<generated> does not exist or is not active yet.'
  actual   $headers.x-amzn-errortype: 'InvalidInputException' (expected '<shaped-not-asserted>')

Cause 4 — fixture personalize-runtime-recommendations-promotion-filter-value-key-length-limit, step task#2, GetRecommendations, status 400 -> 400 (cluster also covers personalize-runtime-recommendations-promotion-filter-value-length-bounds#task#1 and #task#3, personalize-runtime-recommendations-promotion-filter-values-key-pattern#task#1):
  expected $.message: "1 validation error detected: Value at 'promotions.1.member.filterValues' failed to satisfy constraint: Map keys must satisfy constraint: [Member must have length less than or equal to 50, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: [A-Za-z0-9_]+]"
  actual   $.message: 'arn:aws:personalize:us-west-2:000000000000:campaign/<generated> does not exist or is not active yet.'

Cause 5 — fixture personalize-runtime-recommendations-promotion-name-length-bounds, step task#3, GetRecommendations, status 400 -> 400:
  expected $.message: "2 validation errors detected: Value at 'promotions.1.member.name' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'promotions.1.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: ^[a-zA-Z0-9][a-zA-Z0-9\\-_]*"
  actual   $.message: "2 validation errors detected: Value at 'promotions.1.member.name' failed to satisfy constraint: Member must have length greater than or equal to 1; Value at 'promotions.1.member.name' failed to satisfy constraint: Member must satisfy regular expression pattern: [a-zA-Z0-9][a-zA-Z0-9\\-_]*"

Model facts used (services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/smithy-model/com-amazonaws-personalizeruntime-amazonpersonalizeruntime.json): NumResults @range(min 0) with no max; Context key AttributeName @length(0,150) @pattern ^[A-Za-z\d_]+$, value AttributeValue @length(0,1000); FilterValues key FilterAttributeName @length(0,50) @pattern ^[A-Za-z0-9_]+$, value FilterAttributeValue @length(0,1000); Promotion.name -> Name @length(1,63) @pattern ^[a-zA-Z0-9][a-zA-Z0-9\-_]*$; GetRecommendations/GetPersonalizedRanking/GetActionRecommendations all model InvalidInputException (400).

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it; replay trace set simparity-wire-aws-v1.
2. Cause 1: POST /action-recommendations (GetActionRecommendations) with a valid campaignArn/userId and numResults greater than 100. Expect HTTP 400 InvalidInputException with message 'NumResults cannot be greater than 100'; observe the generic "Value at 'numResults' failed to satisfy constraint: Member must have value less than or equal to 100" instead. Fixture personalize-runtime-action-recommendations-num-results-bounds, step task#4.
3. Cause 2: POST /personalize-ranking (GetPersonalizedRanking) with a context entry whose VALUE exceeds 1000 characters. Expect the refusal to name 'context' and carry the bracketed "Map value must satisfy constraint: [max..., min...]" clause list; observe the path 'context.<key>' and a single bare clause. Fixture personalize-runtime-personalized-ranking-context-value-length-bound, step task#2.
4. Cause 3: POST /personalize-ranking with a context entry whose KEY exceeds 150 characters (campaign ARN syntactically valid but not registered). Expect the boundary 'Map keys must satisfy constraint: [...]' refusal against 'context'; observe the campaign '<arn> does not exist or is not active yet.' message, proving key validation never ran. Fixture personalize-runtime-ranking-context-key-length-limit, step task#2.
5. Cause 4: POST /recommendations (GetRecommendations) with promotions[0].filterValues carrying a key longer than 50 characters (and separately: a key violating [A-Za-z0-9_]+, and a value longer than 1000). Expect the boundary refusal against 'promotions.1.member.filterValues'; observe the campaign not-found message. Fixture personalize-runtime-recommendations-promotion-filter-value-key-length-limit, step task#2 (and ...filter-value-length-bounds#task#1/#task#3, ...filter-values-key-pattern#task#1).
6. Cause 5: POST /recommendations with promotions[0].name = "" (violating both @length min 1 and @pattern). Compare the pattern clause: expected 'pattern: ^[a-zA-Z0-9][a-zA-Z0-9\\-_]*', observed 'pattern: [a-zA-Z0-9][a-zA-Z0-9\\-_]*' with the leading ^ stripped. Fixture personalize-runtime-recommendations-promotion-name-length-bounds, step task#3.
7. Re-replay all five fixtures (plus the clustered members listed in the evidence) after fixing; each cause must be closed independently.
