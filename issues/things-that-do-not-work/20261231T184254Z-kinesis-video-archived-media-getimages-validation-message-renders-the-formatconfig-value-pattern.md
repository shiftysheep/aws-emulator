Issue-Source: trace-sweep-divergence
Issue-Trace: kinesisvideoarchivedmedia-get-images-jpeg-quality-value-length-bound
Issue-Step: task#5
Issue-Severity: LOW
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: kinesisvideoarchivedmedia-get-images-jpeg-quality-value-length-bound
Issue-Shape-Id: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Key: kinesis-video-archived-media|GetImages|4xx->4xx|$.message
Issue-Finder-Service: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Trace-Services: com.amazonaws.kinesisvideoarchivedmedia#AWSAcuityReader
Issue-Commit: 0a45cf4c602e8a9103b41bde6b3957553c02f154

# GetImages validation message renders the FormatConfig value @pattern with its trailing anchor, diverging from AWS's constraint text

> _Note: this issue was identified against the code base at commit `0a45cf4c602e8a9103b41bde6b3957553c02f154`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetImages

## Description
Cause 1 of 1: GetImages rejects an out-of-constraint FormatConfig map value with the right status and error class but the wrong constraint text in the message.

AWS: Smithy: GetImages.FormatConfig targets FormatConfig (map, @length min 1 max 1); its value targets FormatConfigValue (string, @length min 0 max 256, @pattern "^[a-zA-Z_0-9]+$"); modeled error InvalidArgumentException @httpError 400. For a value that violates those constraints AWS answers HTTP 400 and the standard framework validation message. Its fixed text is "1 validation error detected: Value at '<memberName>' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to <max>, Member must have length greater than or equal to <min>, Member must satisfy regular expression pattern: <pattern>]", with the member name (here formatConfig), the two length bounds (here 256 and 0) and the rendered pattern taken from the modeled constraints on the request's member. The recorded response shows AWS renders that pattern WITHOUT its trailing end-of-string anchor, i.e. "^[a-zA-Z_0-9]+" and not the model's literal "^[a-zA-Z_0-9]+$" — recorded behavior only; the model states the pattern but not how the message renders it.

Emulator: returns HTTP 400 (matching) but emits the pattern clause verbatim from the model with the anchor retained: "... Member must satisfy regular expression pattern: ^[a-zA-Z_0-9]+$]". Every other part of the message, the status and the error class agree; the single divergence is the trailing '$' in the rendered pattern.

Why: the message is part of the contract for this error class. A client that asserts on, logs, or parses the constraint text AWS produces — including snapshot assertions and SDK test suites that compare validation messages — sees a message that never occurs against AWS, so a correct client reads the emulator as having rejected the field for a different pattern than AWS enforces. The divergence is cosmetic in effect but is a fixed-text difference, not a per-run value.

Fix: the shared constraint-violation message renderer used by GetImages' input validation — the helper that formats a @pattern clause for a map value must render the pattern the way AWS does (dropping the trailing end-of-string anchor) rather than interpolating the modeled regex verbatim. The length clauses it already renders correctly, so the change belongs in the pattern-clause formatting only, not in GetImages' handler or serializer.

Traces: kinesisvideoarchivedmedia-get-images-jpeg-quality-value-length-bound#task#5 (expected 400 with "...pattern: ^[a-zA-Z_0-9]+]", got 400 with "...pattern: ^[a-zA-Z_0-9]+$]").

Note: the two open kinesis-video-archived-media issues (GetImages Image$TimeStamp millisecond truncation, and GetHLSStreamingSessionURL's missing retention-period check) do not cover this: neither concerns the rendering of input-constraint validation messages.

## Evidence
Fixture kinesisvideoarchivedmedia-get-images-jpeg-quality-value-length-bound, step task#5, operation GetImages.
Status: expected 400, actual 400 (agrees).
$.message expected: "1 validation error detected: Value at 'formatConfig' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: ^[a-zA-Z_0-9]+]"
$.message actual:   "1 validation error detected: Value at 'formatConfig' failed to satisfy constraint: Map value must satisfy constraint: [Member must have length less than or equal to 256, Member must have length greater than or equal to 0, Member must satisfy regular expression pattern: ^[a-zA-Z_0-9]+$]"
Fixed text of the message: everything outside the interpolated slots. Values from the request/model: the member name 'formatConfig', the bounds 256 and 0, and the rendered pattern. Divergence: the rendered pattern carries the trailing '$' anchor that AWS's message omits.
Model basis: FormatConfigValue = string, @length(min 0, max 256), @pattern "^[a-zA-Z_0-9]+$"; GetImages errors include InvalidArgumentException (httpError 400).

## Steps to Reproduce
1. Boot the emulator and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Call GetImages with a FormatConfig entry whose JPEGQuality value violates the FormatConfigValue constraints (the value used by fixture kinesisvideoarchivedmedia-get-images-jpeg-quality-value-length-bound at step task#5).
3. Compare the response body's $.message against the recorded AWS message: the status is 400 in both, but the emulator's 'Member must satisfy regular expression pattern:' clause ends with '^[a-zA-Z_0-9]+$' where AWS renders '^[a-zA-Z_0-9]+'.
