Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: mediatailor.playback-configuration-unknown-insertion-mode-rejected mediatailor.yield-optimization-template-over-length-limit-rejected
Issue-Shape-Id: com.amazonaws.mediatailor#MediaTailor
Issue-Key: mediatailor.playback-configuration-unknown-insertion-mode-rejected|run#11|AssertionError|assert message == _REFUSAL, f"unexpected refusal message {message!r}"
Issue-Key: mediatailor.yield-optimization-template-over-length-limit-rejected|run#15|AssertionError|assert message == expected, (
Issue-Finder-Service: com.amazonaws.mediatailor#MediaTailor
Issue-Trace-Services: com.amazonaws.mediatailor#MediaTailor
Issue-Commit: e835224e49e40bc62c7870b754f1f934d1bc5e83

# mediatailor: PutPlaybackConfiguration validation refusals use generic Smithy constraint text for InsertionMode and OpenRtbTemplate (2 causes)

> _Note: this issue was identified against the code base at commit `e835224e49e40bc62c7870b754f1f934d1bc5e83`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
PutPlaybackConfiguration

## Description
PutPlaybackConfiguration refuses both of these inputs with the right HTTP status (400) and the right error code (BadRequestException), but renders the body's `message` with the emulator's generic Smithy constraint-violation formatter ("N validation error detected: Value 'X' at 'member.path' failed to satisfy constraint: ...") instead of MediaTailor's per-member refusal wording. The message of an error class is a requirement, so both refusals diverge. 2 causes.

Cause 1 of 2: PutPlaybackConfiguration — InsertionMode outside the accepted enum set.
AWS: Smithy: PutPlaybackConfigurationRequest.InsertionMode targets enum com.amazonaws.mediatailor#InsertionMode with values [STITCHED_ONLY, PLAYER_SELECT] and @default "STITCHED_ONLY"; the refusal is BadRequestException (HTTP 400). Recorded behavior: message is "InsertionMode has an invalid value. Accepted values are: ['STITCHED_ONLY', 'PLAYER_SELECT']". Fixed text: "InsertionMode has an invalid value. Accepted values are: [", then the accepted-value list with each value single-quoted and comma-space separated, then "]". Variable part: only the accepted-value set (taken from the enum); AWS does NOT echo the submitted value and does NOT name a lowercased member path. This is the same sentence template AWS uses for the sibling member ReportingMode.
Emulator: 400/BadRequestException with message "1 validation error detected: Value 'GUIDED_ONLY' at 'insertionMode' failed to satisfy constraint: Member must satisfy enum value set: [STITCHED_ONLY, PLAYER_SELECT]" — the emulator's framework sentence, echoing the submitted value and an internal lowercased member path MediaTailor never emits.
Why: a client that classifies the refusal by MediaTailor's sentence (or scrapes it into an operator log) sees generic framework text, so refusal-specific handling and log matching never fire; a caller reading which values to retry with gets them in a different, undocumented shape.
Fix: PutPlaybackConfiguration's input validation in the mediatailor crate — give InsertionMode its MediaTailor-specific refusal sentence instead of deferring to the shared constraint-message formatter.
Traces: check mediatailor.playback-configuration-unknown-insertion-mode-rejected.
Related but NOT covering this: open issue 20261229T205659Z-mediatailor-refusal-messages-are-emulator-authored-smithy-constraint.md describes the same formatter for other members (its Cause 4 is PutPlaybackConfiguration BeaconingConfiguration.ClientSide.ReportingMode); InsertionMode is a different member of the same operation and this behavioral check is not carried by that issue's replay keys.

Cause 2 of 2: PutPlaybackConfiguration — YieldOptimizationConfiguration.OpenRtbTemplate over its length limit.
AWS: Smithy: YieldOptimizationConfiguration.OpenRtbTemplate is @required and targets OpenRtbTemplateString with @length min 1, max 102400; a value of exactly the maximum is stored whole and one character more is refused with BadRequestException (HTTP 400). Recorded behavior: message is "OpenRtbTemplate length cannot exceed <max>. length: <submitted length>, valueToMaxLength: <the submitted value truncated to the first <max> characters>". Fixed text: "OpenRtbTemplate length cannot exceed ", ". length: ", ", valueToMaxLength: "; variable parts taken from the model's max length, the submitted value's length, and the submitted value itself cut at the limit — so the refusal body is itself ~102.4 KB.
Emulator: 400/BadRequestException whose message is the generic constraint sentence, 446 characters, beginning "1 validation error detected: Value '{\"imp\": [{\"id\": \"1\", \"bidfloor\": 0.5}], \"app\": {\"bundle\": \"com.example.player\", \"sto…" — a truncated echo of the value inside the framework template, not MediaTailor's length sentence, and without the length/valueToMaxLength fields.
Why: callers that parse the refusal to learn the limit and to recover the accepted prefix of their template (the `length:` and `valueToMaxLength:` fields are the only machine-readable parts) get neither, and message-matching clients misclassify a length refusal as an unspecified validation error.
Fix: PutPlaybackConfiguration's validation path for YieldOptimizationConfiguration.OpenRtbTemplate — emit MediaTailor's length-limit message template (limit from the member's @length max, length and truncated value from the request) rather than the shared constraint formatter.
Traces: check mediatailor.yield-optimization-template-over-length-limit-rejected.

## Evidence
Both checks replayed against the emulator returned the expected HTTP 400 and error code BadRequestException, and diverged only in `$.message`.

Cause 1 — mediatailor.playback-configuration-unknown-insertion-mode-rejected (PutPlaybackConfiguration with InsertionMode=GUIDED_ONLY, both for a new name and for an existing configuration):
  expected $.message = "InsertionMode has an invalid value. Accepted values are: ['STITCHED_ONLY', 'PLAYER_SELECT']"
  actual   $.message = "1 validation error detected: Value 'GUIDED_ONLY' at 'insertionMode' failed to satisfy constraint: Member must satisfy enum value set: [STITCHED_ONLY, PLAYER_SELECT]"
  (AssertionError: unexpected refusal message "1 validation error detected: Value 'GUIDED_ONLY' at 'insertionMode' ...")

Cause 2 — mediatailor.yield-optimization-template-over-length-limit-rejected (PutPlaybackConfiguration with YieldOptimizationConfiguration.OpenRtbTemplate of 102401 characters, after a 102400-character template was accepted and stored whole):
  expected a 102479-character $.message starting 'OpenRtbTemplate length cannot exceed 102400. length: 102401, valueToMaxLength: {"imp": [{"id": "1", "bidfloor": 0.5}], "'
  actual   a 446-character $.message starting '1 validation error detected: Value \'{"imp": [{"id": "1", "bidfloor": 0.5}], "app": {"bundle": "com.example.player", "sto'

(The template bodies, names and lengths above are this run's values filling the message template; the requirement is the fixed text plus the parts derived from the request and the member's modeled limit.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1).
2. Cause 1: PUT /playbackConfiguration with Name=<new name>, VideoContentSourceUrl and AdDecisionServerUrl set, and InsertionMode set to a value outside [STITCHED_ONLY, PLAYER_SELECT] (e.g. GUIDED_ONLY). The call is refused 400/BadRequestException; compare $.message with "InsertionMode has an invalid value. Accepted values are: ['STITCHED_ONLY', 'PLAYER_SELECT']". Repeat against an existing configuration name — same refusal. (check mediatailor.playback-configuration-unknown-insertion-mode-rejected)
3. Cause 2: PUT /playbackConfiguration with YieldOptimizationConfiguration {MinimumUnfilledDuration:6, PublisherId:<id>, Region:AMERICAS, OpenRtbTemplate:<exactly 102400 characters>} — accepted and read back whole by GET /playbackConfiguration/{Name}. Then PUT the same configuration with a 102401-character OpenRtbTemplate: the call is refused 400/BadRequestException; compare $.message with "OpenRtbTemplate length cannot exceed 102400. length: 102401, valueToMaxLength: <the submitted template cut to 102400 characters>". (check mediatailor.yield-optimization-template-over-length-limit-rejected)
