Issue-Source: trace-sweep-divergence
Issue-Trace: test-transformer-grok-ip-pattern-cap-bound
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: test-transformer-grok-ip-pattern-cap-bound
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs|TestTransformer|4xx->2xx|$.__type
Issue-Key: logs|TestTransformer|4xx->2xx|$.message
Issue-Key: logs|TestTransformer|4xx->2xx|status
Issue-Key: logs|PutTransformer|4xx->2xx|$
Issue-Key: logs|PutTransformer|4xx->2xx|status
Issue-Key: logs|GetTransformer|2xx->2xx|$.transformerConfig[*].grok.match
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: a54f3277e71fae063589be7edc24696f02eca252

# logs grok pattern-usage cap of 5 is not enforced on TestTransformer or PutTransformer

> _Note: this issue was identified against the code base at commit `a54f3277e71fae063589be7edc24696f02eca252`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
TestTransformer

## Description
Three net-new root causes, all on the CloudWatch Logs grok-processor validation path: a grok `match` expression that uses one named pattern more than five times is accepted everywhere instead of being refused, and the over-cap configuration is then persisted and served back. Smithy cited per cause from com.amazonaws.cloudwatchlogs#Logs_20140328.

Cause 1 of 3: TestTransformer accepts a grok processor that uses one pattern six times.
AWS: a grok processor may use any one named pattern at most five times in its `match` expression; a sixth use is refused with HTTP 400 and the JSON error body {"__type": "InvalidParameterException", "message": "Pattern '<pattern>' is used more than the allowed limit of 5 times"}. Smithy: TestTransformer.transformerConfig -> Processors (@required, @length 1..20) and the operation models InvalidParameterException (client error, httpError 400); the cap itself is recorded behavior only — the model does not express it, and the recorded response supplies the status, the error code and the message. The message is fixed text apart from `<pattern>`, which is the grok pattern name taken from the request (`IP` in the recording, `IPV6` for the IPv6 form).
Emulator: the call answers HTTP 200 with a transformedLogs body; `$.__type` and `$.message` are absent entirely, so there is no refusal at all.
Why: a client validating its transformer with TestTransformer before deployment gets a green answer for a configuration CloudWatch Logs rejects, so the failure surfaces only later, against real ingest.
Fix: the grok pattern-count validation in the TestTransformer handler (shared with PutTransformer).
Traces: test-transformer-grok-ip-pattern-cap-bound#task#3.

Cause 2 of 3: PutTransformer accepts and stores the same over-cap grok processor.
AWS: the same cap governs PutTransformer; the sixth use of a pattern is refused with HTTP 400 InvalidParameterException and the same message, "Pattern '<pattern>' is used more than the allowed limit of 5 times" (fixed text plus the pattern name from the request), and the log group's stored transformer is left unchanged. Smithy: PutTransformer.transformerConfig -> Processors (@required, @length 1..20); errors include InvalidParameterException (400). Cap value: recorded behavior only.
Emulator: HTTP 200 with an empty body `{}` — no `__type`, no `message` — so the configuration is written to state.
Why: the emulator stores a transformer AWS never would, and every later ingest through that log group behaves differently from AWS.
Fix: the grok pattern-count validation in the PutTransformer handler, ahead of the state write.
Traces: test-transformer-grok-ip-pattern-cap-bound#task#6.

Cause 3 of 3: GetTransformer serves the over-cap grok `match` back, because the refused Put was persisted.
AWS: since the sixth-use PutTransformer is refused, GetTransformer still returns the last accepted configuration — the five-capture `match` expression. Smithy: GetTransformer.transformerConfig -> Processors (@length 1..20).
Emulator: `$.transformerConfig[0].grok.match` comes back with six captures where AWS returns five, i.e. the readback reflects the write that should never have landed.
Why: a client that reads its transformer back to confirm what is deployed is told six pattern uses are in effect, which no real log group can hold.
Fix: follows from Cause 2 — the state written by PutTransformer; no separate GetTransformer change should be needed once the write is refused.
Traces: test-transformer-grok-ip-pattern-cap-bound#task#7.

Related open issue: 20261229T170000Z-logs-ingest-and-large-object-paths-10-causes.md (Cause 5) describes the same cap from the behavioral suite, but it carries no wire replay key for these fixture steps, so these three causes are filed here with their own bindings.

## Evidence
Cause 1 (TestTransformer, test-transformer-grok-ip-pattern-cap-bound#task#3): status: expected 400, got 200; $.__type: missing (expected 'InvalidParameterException', got None); $.message: missing (expected "Pattern 'IP' is used more than the allowed limit of 5 times", got None).
Cause 2 (PutTransformer, test-transformer-grok-ip-pattern-cap-bound#task#6): status: expected 400, got 200; $: empty_body (expected {'__type': 'InvalidParameterException', 'message': "Pattern 'IP' is used more than the allowed limit of 5 times"}, got {}).
Cause 3 (GetTransformer, test-transformer-grok-ip-pattern-cap-bound#task#7): $.transformerConfig[0].grok.match: value_mismatch (expected '%{IP:ip01} %{IP:ip02} %{IP:ip03} %{IP:ip04} %{IP:ip05}', got '%{IP:ip01} %{IP:ip02} %{IP:ip03} %{IP:ip04} %{IP:ip05} %{IP:ip06}').
In the recorded message the fixed text is "Pattern '" ... "' is used more than the allowed limit of 5 times"; the only variable part is the pattern name, taken from the grok expression in the request.

## Steps to Reproduce
1. Replay fixture test-transformer-grok-ip-pattern-cap-bound.
2. Step task#3: call TestTransformer with a grok processor whose match is '%{IP:ip01} %{IP:ip02} %{IP:ip03} %{IP:ip04} %{IP:ip05} %{IP:ip06}' — the emulator answers 200 instead of 400 InvalidParameterException.
3. Step task#6: call PutTransformer on the log group with the same six-capture grok processor — the emulator answers 200 with {} and stores it.
4. Step task#7: call GetTransformer for that log group — transformerConfig[0].grok.match comes back with six captures instead of the five-capture expression AWS still holds.
