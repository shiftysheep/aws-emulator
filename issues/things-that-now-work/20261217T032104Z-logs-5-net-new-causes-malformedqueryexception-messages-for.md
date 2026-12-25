Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-anomaly-given-twice-rejected logs.insights-limit-negative-or-non-numeric-count-rejected logs.insights-pct-negative-percent-rejected logs.insights-sortslast-in-filter-or-sort-rejected logs.insights-unmask-of-a-string-literal-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-anomaly-given-twice-rejected|run#23|AssertionError|assert (code, message) == ("MalformedQueryException", expected), (
Issue-Key: logs.insights-limit-negative-or-non-numeric-count-rejected|run#14|AssertionError|assert (code, msg) == ("MalformedQueryException", (
Issue-Key: logs.insights-pct-negative-percent-rejected|run#24|AssertionError|assert (code, message) == ("MalformedQueryException", expected), (
Issue-Key: logs.insights-sortslast-in-filter-or-sort-rejected|run#21|AssertionError|assert (code, stated) == want, f"sortsLast in sort: expected {want!r}, got {(code, stated)!r}"
Issue-Key: logs.insights-unmask-of-a-string-literal-rejected|run#18|AssertionError|assert (code, message) == ("MalformedQueryException", want), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: f4ab4d6cbe62f713104fdd698632d9378d48e43d

# logs: 5 net-new causes — MalformedQueryException messages for refused Insights queries are emulator-authored or name the wrong symbol/span

> _Note: this issue was identified against the code base at commit `f4ab4d6cbe62f713104fdd698632d9378d48e43d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Five refusals where the emulator does refuse the query but with the wrong MalformedQueryException message. AWS's message is the only thing that tells a client WHICH construct failed and WHERE, so each wording is a requirement. In every case the fixed text is AWS's sentence and the variable parts are the offending symbol/name and the character span taken from the submitted query (plus the trailing ' (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <id>; Proxy: null)' suffix, whose request id is per-run and not part of the requirement).

Cause 1 of 5: `anomaly` given twice. AWS: `Ephemeral field is already defined: \ufdefdescription ([109,115])` — the duplicate ephemeral field and its span. Emulator: `Compile Error - Anomaly compilation Failed : Anomaly operation has to be used after Pattern`, a different (and here incorrect) diagnosis.
Check: logs.insights-anomaly-given-twice-rejected

Cause 2 of 5: `limit -1` / `limit abc`. AWS names the offending SYMBOL: `unexpected symbol found - at line 1 and position <p>` (for `-1` the symbol is `-`). Emulator reports the whole token: `unexpected symbol found -1 at line 1 and position 109`.
Check: logs.insights-limit-negative-or-non-numeric-count-rejected

Cause 3 of 5: `pct(wait, -1)`. AWS renders the invalid expression parenthesised: `Expression is invalid: (- 1L) ([97,98])`. Emulator: `Expression is invalid: -1L ([97,98])`.
Check: logs.insights-pct-negative-percent-rejected

Cause 4 of 5: `sortsLast` used in a sort clause. AWS refuses it as a parse error at the offending symbol: `unexpected symbol found ( at line 1 and position 102`. Emulator answers a different diagnosis with a mangled echo of the query: `No aggregation function expression allowed: sortsortsLast(v)desc ([88,109])`.
Check: logs.insights-sortslast-in-filter-or-sort-rejected

Cause 5 of 5: `unmask` of a string literal. AWS: `Query cannot be compiled`. Emulator: `Too Few Arguments ([82,117])`.
Check: logs.insights-unmask-of-a-string-literal-rejected

AWS: recorded behavior only for these texts — the model exposes MalformedQueryException with no message schema, so the recorded refusals are the reference.
Why: all five are 400 MalformedQueryException, so a client that only branches on the code is fine, but every client that SHOWS the message (query editors, consoles, CI that diffs refusals) tells its user the wrong construct and the wrong position; cause 1 and cause 4 actively mis-diagnose the error, and cause 2's token/symbol difference breaks any consumer that parses the symbol out of the sentence.
Fix: the Insights compiler's diagnostic construction behind StartQuery in the CloudWatch Logs handler — emit AWS's sentence for each class, with the offending symbol and the character span computed from the submitted query string.

## Evidence
logs.insights-anomaly-given-twice-rejected: AssertionError: a repeated anomaly answered 'MalformedQueryException' 'Compile Error - Anomaly compilation Failed : Anomaly operation has to be used after Pattern (...)', expected MalformedQueryException 'Ephemeral field is already defined: \ufdefdescription ([109,115]) (...)'
logs.insights-limit-negative-or-non-numeric-count-rejected: AssertionError: 'fields n | sort n desc | limit -1' was refused with 'MalformedQueryException' 'unexpected symbol found -1 at line 1 and position 109 (...)'; expected 'unexpected symbol found - at line 1 and position <head+len(lead)>'
logs.insights-pct-negative-percent-rejected: AssertionError: 'stats pct(wait, -1) as floor_wait' was refused as 'Expression is invalid: -1L ([97,98])'; expected 'Expression is invalid: (- 1L) ([97,98])'
logs.insights-sortslast-in-filter-or-sort-rejected: AssertionError: sortsLast in sort: expected ('MalformedQueryException', 'unexpected symbol found ( at line 1 and position 102'), got ('MalformedQueryException', 'No aggregation function expression allowed: sortsortsLast(v)desc ([88,109])')
logs.insights-unmask-of-a-string-literal-rejected: AssertionError: unmask of a string literal drew ('MalformedQueryException', 'Too Few Arguments ([82,117])'), expected MalformedQueryException 'Query cannot be compiled'

## Steps to Reproduce
Against a log group with a few events, call StartQuery with: (1) a query using `anomaly` twice; (2) "fields n | sort n desc | limit -1"; (3) "stats pct(wait, -1) as floor_wait"; (4) a sort clause calling sortsLast(v); (5) unmask of a string literal. Each is refused MalformedQueryException but with the message quoted under Evidence rather than AWS's.
