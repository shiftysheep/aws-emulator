Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize-runtime.get-recommendations-malformed-campaign-arn-rejected personalize-runtime.get-recommendations-nonexistent-campaign-not-found personalize-runtime.get-personalized-ranking-malformed-campaign-arn-rejected personalize-runtime.get-personalized-ranking-nonexistent-campaign-not-found personalize-runtime.get-action-recommendations-malformed-campaign-arn-rejected personalize-runtime.get-action-recommendations-nonexistent-campaign-not-found
Issue-Shape-Id: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Key: personalize-runtime.get-recommendations-malformed-campaign-arn-rejected|run#5|AssertionError|assert err["Message"] == _PATTERN_MESSAGE, f"unexpected ValidationException message {err['Message']!r}"
Issue-Key: personalize-runtime.get-recommendations-nonexistent-campaign-not-found|run#11|AssertionError|assert err2["Message"] == _PATTERN_MESSAGE, f"unexpected ValidationException message {err2['Message']!r}"
Issue-Key: personalize-runtime.get-personalized-ranking-malformed-campaign-arn-rejected|run#7|AssertionError|assert message == (
Issue-Key: personalize-runtime.get-personalized-ranking-nonexistent-campaign-not-found|run#12|AssertionError|assert err2["Message"] == _PATTERN_MESSAGE, f"unexpected ValidationException message {err2['Message']!r}"
Issue-Key: personalize-runtime.get-action-recommendations-malformed-campaign-arn-rejected|run#5|AssertionError|assert err["Message"] == _PATTERN_MESSAGE, f"unexpected ValidationException message {err['Message']!r}"
Issue-Key: personalize-runtime.get-action-recommendations-nonexistent-campaign-not-found|run#11|AssertionError|assert err2["Message"] == _PATTERN_MESSAGE, f"unexpected ValidationException message {err2['Message']!r}"
Issue-Finder-Service: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Trace-Services: com.amazonaws.personalizeruntime#AmazonPersonalizeRuntime
Issue-Commit: c5a51e436b08847e8c507a08801b18ad5e305c29

# Pattern-constraint clause for the Arn shape (campaignArn) quotes the expression with its leading ^ anchor, which AWS's ValidationException message omits

> _Note: this issue was identified against the code base at commit `c5a51e436b08847e8c507a08801b18ad5e305c29`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetRecommendations

## Description
Cause 1 of 1: the boundary's `@pattern` clause for the `Arn` shape renders the model's expression with its OPENING `^` anchor retained, while AWS renders that shape's expression with NO anchor at all.

All six failing personalize-runtime checks fail on the same single assertion: the text of the `ValidationException` message produced when `campaignArn` is not ARN-shaped (`"not-an-arn"`). Every other assertion in those checks passes — the code (`ValidationException`), the HTTP status, and the positive-control `InvalidInputException` "<arn> does not exist or is not active yet." for a well-formed-but-unregistered ARN are all correct. The ONLY divergence is the regular expression quoted inside the clause.

AWS: Smithy model `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/smithy-model/com-amazonaws-personalizeruntime-amazonpersonalizeruntime.json` declares `GetRecommendations.campaignArn`, `GetPersonalizedRanking.campaignArn` and `GetActionRecommendations.campaignArn` as target shape `Arn`, `@length(min: 0, max: 256)`, `@pattern("^arn:([a-z\\d-]+):personalize:.*:.*:.+$")`; each operation models `InvalidInputException` (400) and `ResourceNotFoundException` (404). The model does not state how the expression is QUOTED in a refusal — that is recorded behavior only. The recorded behavior is HTTP 400, error code `ValidationException`, message:

  1 validation error detected: Value at 'campaignArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:([a-z\d-]+):personalize:.*:.*:.+

Fixed text of that message: the `N validation error(s) detected: ` envelope, `Value at '<member path>' failed to satisfy constraint: `, and the literal `Member must satisfy regular expression pattern: `. Variable parts, taken from the request and the model: the error count (`1`), the member path (`campaignArn`, the member the caller got wrong), and the expression itself, read off the member's `@pattern` trait. For this shape the quoted expression carries NEITHER anchor — neither the `^` that opens the declared pattern nor the `$` that closes it. No value is echoed (this service withholds the submitted value in every clause).

Emulator: answers the same status and the same code, but quotes the expression with the opening anchor kept:

  1 validation error detected: Value at 'campaignArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:([a-z\d-]+):personalize:.*:.*:.+

The difference is exactly the leading `^`. This is deliberate and global today: `services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state/boundary.rs` documents the rule as "the model's own text, less only the `$` that CLOSES it" and implements it as one shape-independent rendering, which `src/service.rs` hands to the shared validation renderer for EVERY member-level clause of all three operations.

Why: a client that lifts the advertised expression out of the message to pre-validate input, to echo it to a user, or to compile it, is handed a different expression from the one AWS advertises — one anchored at its start where AWS's is an unanchored find. Any client or conformance test that compares the refusal message byte-for-byte against AWS diverges on all three inference operations, since `campaignArn` is the one member every call to this service must supply.

Not covered by, and NOT contradicted by, the resolved issue 20261229T161502Z-personalize-runtime-boundary-constraint-refusals-missing-nested-map.md: its Cause 5 is grounded in a recording of `promotions.1.member.name` (shape `Name`, `@pattern("^[a-zA-Z0-9][a-zA-Z0-9\\-_]*$")`), where AWS DOES retain the leading `^` and drops only the trailing `$`. Both recordings are ground truth, so the two shapes are quoted differently and the rendering cannot be one global rule: `Name` keeps `^`, `Arn` keeps neither anchor. That fix is correct for the member it was grounded in; it is this shape that is still wrong. The unanchored rendering already exists in the tree and is used for nested bracketed constraint sets (`set_pattern` -> `service_common::validation::unanchored`).

Fix: the pattern-quoting seam this service hands to the shared validation renderer — `quoted_pattern` in `src/state/boundary.rs`, reached from `refused` in `src/service.rs`. It must decide the rendering per declaring shape rather than applying one drop to every member, so a clause about an `Arn` member quotes the expression unanchored while a clause about `Promotion.name` keeps its opening anchor. The unit test in the same file that pins "a quoted pattern keeps everything but the closing anchor" encodes the current global rule and must be re-stated per shape alongside the change.

Traces: the six behavioral checks listed in trace_ids — the malformed-campaign-arn-rejected and nonexistent-campaign-not-found checks of GetRecommendations, GetPersonalizedRanking and GetActionRecommendations. All six assert the same message and all six fail only on the leading `^`.

## Evidence
Suite: simparity-behavioral-aws-v1, 10/17 passed, 7 mismatched. 6 of the 7 mismatches are personalize-runtime and all 6 carry the identical assertion failure.

Expected (recorded AWS behavior, asserted identically by all six checks):
  Code:    ValidationException
  Status:  400
  Message: "1 validation error detected: Value at 'campaignArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:([a-z\\d-]+):personalize:.*:.*:.+"

Actual (emulator):
  Code:    ValidationException   (correct)
  Status:  400                   (correct)
  Message: "1 validation error detected: Value at 'campaignArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:([a-z\\d-]+):personalize:.*:.*:.+"

Per-check assertion text:
- personalize-runtime.get-recommendations-malformed-campaign-arn-rejected — check_..._malformed_campaign_arn_rejected.py:27 `assert err["Message"] == _PATTERN_MESSAGE` -> AssertionError: unexpected ValidationException message "...pattern: ^arn:([a-z\\d-]+):personalize:.*:.*:.+"
- personalize-runtime.get-recommendations-nonexistent-campaign-not-found — line 42, same message, reached as the check's positive control (its primary InvalidInputException assertion PASSED).
- personalize-runtime.get-personalized-ranking-malformed-campaign-arn-rejected — line 25, same.
- personalize-runtime.get-personalized-ranking-nonexistent-campaign-not-found — line 45, same (positive control; InvalidInputException assertion passed).
- personalize-runtime.get-action-recommendations-malformed-campaign-arn-rejected — line 27, same.
- personalize-runtime.get-action-recommendations-nonexistent-campaign-not-found — line 40, same (positive control; InvalidInputException assertion passed).

That the only divergence is the message text is shown by the checks' other assertions passing: for a well-formed but unregistered ARN every one of the six got exactly `InvalidInputException` / `<arn> does not exist or is not active yet.`

Model fact (smithy_query on the crate's model, operations GetRecommendations/GetPersonalizedRanking/GetActionRecommendations): `campaignArn` -> target `Arn`, `@length(0,256)`, `@pattern("^arn:([a-z\\d-]+):personalize:.*:.*:.+$")`; errors InvalidInputException (400), ResourceNotFoundException (404).

Code that produces the divergence:
- services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state/boundary.rs:65-84 — `quoted_pattern`, documented as "the model's own text, less only the `$` that CLOSES it ... everything else the model wrote — its leading `^` included — is the expression this service advertises and is quoted as declared", implemented as `service_common::validation::unanchored_at_the_close(pattern)`.
- services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state/boundary.rs:86-96 — `set_pattern`, the already-present fully-unanchored rendering (`service_common::validation::unanchored`), used only for nested bracketed sets.
- services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/service.rs:73-87 — `refused` passes `crate::state::quoted_pattern` to the shared renderer for every member-level clause of all three operations.
- services/service-com-amazonaws-personalizeruntime-amazonpersonalizeruntime/src/state/boundary.rs:477-521 — the unit test pinning the current global "keeps everything but the closing anchor" rule, including the row `("the opening anchor only", r"^arn:.+", r"^arn:.+", ...)`.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Call any of the three inference operations with a `campaignArn` that is not ARN-shaped, e.g. POST /recommendations with body {"campaignArn": "not-an-arn", "userId": "user-1"} (GetRecommendations); likewise POST /personalize-ranking with {"campaignArn": "not-an-arn", "userId": "user-1", "inputList": ["item-a","item-b","item-c"]} (GetPersonalizedRanking) and POST /action-recommendations with {"campaignArn": "not-an-arn", "userId": "user-1"} (GetActionRecommendations).
3. Observe HTTP 400 with error code `ValidationException` and message `1 validation error detected: Value at 'campaignArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:([a-z\\d-]+):personalize:.*:.*:.+`.
4. Compare against AWS's recorded message, which quotes the same expression with NO anchors: `...Member must satisfy regular expression pattern: arn:([a-z\\d-]+):personalize:.*:.*:.+`. The sole difference is the leading `^`.
5. Confirm the clause's requirement half is the global rendering, not a per-shape one: read `quoted_pattern` at src/state/boundary.rs:65-84 and its test at :477-521.
6. Confirm the distinction that must be preserved: a `promotions[0].name` violation (shape `Name`) is recorded by the wire corpus RETAINING its leading `^` (resolved issue 20261229T161502Z-personalize-runtime-boundary-constraint-refusals-missing-nested-map.md, cause 5), so the fix must key on the declaring shape and must not simply switch the global rendering to fully unanchored.
7. Re-replay all six checks in trace_ids; each must then report the unanchored expression for `campaignArn` while the promotion-name clause keeps its opening anchor.
