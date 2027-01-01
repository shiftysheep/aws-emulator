Issue-Source: trace-sweep-divergence
Issue-Trace: wellarchitected-review-template-lifecycle
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wellarchitected-review-template-lifecycle wellarchitected-workload-create-validation-envelopes
Issue-Shape-Id: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Key: wellarchitected|CreateReviewTemplate|4xx->4xx|$.Message
Issue-Key: wellarchitected|CreateWorkload|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Trace-Services: com.amazonaws.wellarchitected#WellArchitectedApiServiceLambda
Issue-Commit: 50e49297c326425f7dfd2fb6d73f0503daefd45d

# ValidationException pattern messages echo the model regex with its anchors stripped

> _Note: this issue was identified against the code base at commit `50e49297c326425f7dfd2fb6d73f0503daefd45d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateReviewTemplate

## Description
Well-Architected renders its pattern-constraint refusal message by quoting the ECMA 262 regular expression the violated member is constrained by. The emulator builds that message from a de-anchored form of the modelled pattern: the leading `^` and the trailing `$` of the @pattern trait are dropped before the regex is interpolated into the message, so every pattern-violation message the service emits names a regular expression that is not the one the member is actually constrained by. Two operations are recorded diverging on exactly this, on two different members with two unrelated patterns, which shows the defect is in the shared constraint-message renderer and not in either handler's own text.

Cause 1 of 2 — CreateReviewTemplate.TemplateName (fixture wellarchitected-review-template-lifecycle, step task#5).
AWS: Smithy: CreateReviewTemplate.TemplateName -> TemplateName, a string with @length(min 3, max 100) and @pattern "^[A-Za-z0-9-_.,:/()@!&?#+'\u2019\\s]+$"; the operation models ValidationException (httpError 400). The recorded response for a TemplateName that fails that pattern is HTTP 400 ValidationException whose Message is "[Validation] [ECMA 262 regex \"<pattern>\" does not match input string \"<value>\"]". The fixed text of that template is the "[Validation] [ECMA 262 regex " prefix, the " does not match input string " infix and the closing "]"; the variable parts are the member's modelled @pattern, quoted VERBATIM INCLUDING ITS `^` and `$` ANCHORS, and the rejected input string taken from the request. For this member the regex AWS quotes is exactly "^[A-Za-z0-9-_.,:/()@!&?#+'\u2019\\s]+$".
Emulator: same status (400) and same error shape, but the Message quotes "[A-Za-z0-9-_.,:/()@!&?#+'\u2019\\s]+" — the identical character class with the `^` and `$` removed. Replay: `$.Message: value_mismatch`, expected `[Validation] [ECMA 262 regex "^[A-Za-z0-9-_.,:/()@!&?#+'\u2019\s]+$" does not match input string "..."]`, got `[Validation] [ECMA 262 regex "[A-Za-z0-9-_.,:/()@!&?#+'\u2019\s]+" does not match input string "..."]`.

Cause 2 of 2 — CreateWorkload.ArchitecturalDesign (fixture wellarchitected-workload-create-validation-envelopes, step task#5).
AWS: Smithy: CreateWorkload.ArchitecturalDesign -> WorkloadArchitecturalDesign, a string with @length(max 2048) and @pattern "^(|(https?|ftp):\\/\\/[^\\s/$.?#].[^\\s]*)$"; the operation models ValidationException (httpError 400). The recorded response for a non-URL value is HTTP 400 ValidationException with the same message template as Cause 1, quoting that member's anchored pattern verbatim and the rejected request value.
Emulator: status and shape match, but the Message quotes "(|(https?|ftp):\\/\\/[^\\s/$.?#].[^\\s]*)" — again the anchors stripped. Replay: `$.Message: value_mismatch` on this one key only. Note this pattern is anchor-sensitive in substance, not only in text: without `^`/`$` the alternation's empty branch matches any input at any position, so a reader (or a client that re-applies the quoted regex to pre-validate) concludes the rejected value should have been accepted.

Why: the HTTP status, the error code and the error message are all part of the contract. A client that parses the quoted regex out of a ValidationException to show the user the rule, to drive client-side pre-validation, or to assert in a test against recorded AWS behaviour, receives a different and strictly weaker expression than the one the service enforces. For Cause 2 the de-anchored expression actually matches the rejected input, so the diagnostic contradicts itself: the service says the value does not match a regex that does match it. Message-equality assertions in SDK and integration test suites fail against the emulator even though the status and error shape are right.

Fix: the shared constraint-validation message renderer for pattern (@pattern) violations — it must interpolate the member's modelled pattern string exactly as the Smithy model carries it, with no normalisation, trimming or anchor removal, rather than the de-anchored regex it currently compiles for matching. The matcher may keep whatever internal form it needs; only the rendered message must carry the model's literal pattern. Neighbouring open issue 20261229T140128Z-wellarchitected-valid-requests-are-refused-and-invalid-inputs-are.md covers unrelated accept/refuse verdicts on four other operations and 20261120T200450Z-wellarchitected-listanswers-refuses-an-undefined-pillarid-with-a-constant.md covers a constant ListAnswers message; neither names these two steps nor this renderer, so neither carries these replay keys.

Traces: wellarchitected-review-template-lifecycle#task#5 (CreateReviewTemplate), wellarchitected-workload-create-validation-envelopes#task#5 (CreateWorkload).

## Evidence
Cause 1 — fixture wellarchitected-review-template-lifecycle, step task#5, operation CreateReviewTemplate.
  Expected status 400, actual status 400 (status and error shape agree).
  $.Message expected: [Validation] [ECMA 262 regex "^[A-Za-z0-9-_.,:/()@!&?#+'\u2019\\s]+$" does not match input string "<rejected value>"]
  $.Message actual:   [Validation] [ECMA 262 regex "[A-Za-z0-9-_.,:/()@!&?#+'\u2019\\s]+" does not match input string "<rejected value>"]
  Divergence key: service=wellarchitected|CreateReviewTemplate|status=400->400|keys=$.Message (verdict mismatch, affected_count 1, owned_by empty, stub_path empty).
  Model citation: TemplateName -> string @length(min 3, max 100) @pattern "^[A-Za-z0-9-_.,:/()@!&?#+'\u2019\\s]+$"; CreateReviewTemplate errors include ValidationException (httpError 400).

Cause 2 — fixture wellarchitected-workload-create-validation-envelopes, step task#5, operation CreateWorkload.
  Expected status 400, actual status 400.
  $.Message expected: [Validation] [ECMA 262 regex "^(|(https?|ftp):\\/\\/[^\\s/$.?#].[^\\s]*)$" does not match input string "<rejected value>"]
  $.Message actual:   [Validation] [ECMA 262 regex "(|(https?|ftp):\\/\\/[^\\s/$.?#].[^\\s]*)" does not match input string "<rejected value>"]
  Divergence key: service=wellarchitected|CreateWorkload|status=400->400|keys=$.Message (verdict mismatch, affected_count 1, owned_by empty, stub_path empty).
  Model citation: WorkloadArchitecturalDesign -> string @length(max 2048) @pattern "^(|(https?|ftp):\\/\\/[^\\s/$.?#].[^\\s]*)$"; CreateWorkload errors include ValidationException (httpError 400).

In both causes the only diverging key is $.Message, and in both the delta is exactly the removal of the leading `^` and the trailing `$` from the quoted pattern. The rejected input string itself is echoed correctly in both, confirming the defect is confined to how the pattern is rendered.

## Steps to Reproduce
1. Replay fixture wellarchitected-review-template-lifecycle against the emulator and stop at step task#5; then replay wellarchitected-workload-create-validation-envelopes and stop at step task#5.
2. Equivalently, by hand for Cause 1: POST /reviewTemplates with a valid Description, Lenses and ClientRequestToken and a TemplateName that violates TemplateName's @pattern (e.g. one containing `*`). Observe HTTP 400 ValidationException whose Message quotes the character class without `^`/`$`. Expected: the Message quotes the model's pattern verbatim, anchors included.
3. By hand for Cause 2: POST /workloads with valid WorkloadName, Description, Environment, Lenses and ClientRequestToken and ArchitecturalDesign set to a non-URL value (e.g. a value containing a space). Observe HTTP 400 ValidationException whose Message quotes `(|(https?|ftp):\/\/[^\s/$.?#].[^\s]*)` without anchors. Expected: `^(|(https?|ftp):\/\/[^\s/$.?#].[^\s]*)$`.
4. For Cause 2, apply the regex the emulator quoted to the value it rejected: it matches, so the emulator's own diagnostic contradicts its refusal — which is the client-visible consequence of dropping the anchors.
5. Repeat with any other @pattern-constrained member of this service to confirm the anchor loss is renderer-wide rather than specific to these two operations.
