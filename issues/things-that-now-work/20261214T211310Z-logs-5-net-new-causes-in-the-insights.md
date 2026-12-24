Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-bin-ten-second-buckets-agree-across-unit-spellings logs.insights-datefloor-without-a-period-rejected logs.insights-dedup-followed-by-a-command-other-than-limit-rejected logs.insights-diff-without-a-preceding-pattern-rejected logs.insights-source-sixth-name-prefix-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-bin-ten-second-buckets-agree-across-unit-spellings|_refusal#23|AssertionError|raise AssertionError(f"expected StartQuery to be refused, it returned {out!r}")
Issue-Key: logs.insights-datefloor-without-a-period-rejected|run#16|AssertionError|assert (code, message) == ("MalformedQueryException", text), (
Issue-Key: logs.insights-dedup-followed-by-a-command-other-than-limit-rejected|run#17|AssertionError|assert (code, message) == (
Issue-Key: logs.insights-diff-without-a-preceding-pattern-rejected|run#22|AssertionError|assert verdict == ("NEW", "3", ""), (
Issue-Key: logs.insights-source-sixth-name-prefix-rejected|run#24|AssertionError|assert (code, message) == ("MalformedQueryException", expected), (
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 4dee1ba2b496b42a453a5b6ec65eca238b4d9ad5

# logs: 5 net-new causes in the Insights query compiler — StartQuery accepts bin(10000ms), reports the wrong error span for datefloor, mis-words the dedup-before-sort/fields/filter and 6-namePrefix refusals, and `pattern | diff` rows carry no @findingType/@diffCount/@baselinePattern

> _Note: this issue was identified against the code base at commit `4dee1ba2b496b42a453a5b6ec65eca238b4d9ad5`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Five distinct net-new root causes in the CloudWatch Logs Insights query-compiler surface reached through StartQuery, each grounded in a failing behavioral check listed under the suite report's `### logs` heading. None of these five checks is marked ALREADY FILED or OWNED in the replay report; every other `logs` failure in this run is OWNED by an open issue and was skipped. All five are StartQuery compile-time behaviours (acceptance/refusal classification, refusal message text and span arithmetic) plus one result-field gap in the `diff` command, so they share one service and one handler surface.

Related but NOT covering these: the open issue 20261213T152638Z-logs-4-net-new-causes-a-startquery-on.md carries, as its Cause 2, the complaint that `pattern @message | diff` rows carry no pattern TEXT (`@timelinePattern`/`@baselinePattern` have no `pattern` member), keyed on the check logs.insights-pattern-diff-compares-current-period-with-preceding-one. Cause 4 below is a different check and a different missing thing — the diff VERDICT fields `@findingType`/`@diffCount`/`@baselinePattern` are absent from the row altogether — so it is filed here and named against that issue rather than folded into it.

----------------------------------------------------------------
Cause 1 of 5: StartQuery ACCEPTS a millisecond bin above the 1000 ms maximum (`bin(10000ms)`), returning 200 and a queryId, where AWS refuses the query at compile time.
Failing check: logs.insights-bin-ten-second-buckets-agree-across-unit-spellings

AWS: Smithy (com.amazonaws.cloudwatchlogs#Logs_20140328) models StartQuery with required `startTime`, `endTime`, `queryString` (@length 0-10000) returning `queryId` (@length 1-256), and among its errors MalformedQueryException (client, HTTP 400), documented as "The query string is not valid. Details about this error are displayed in a QueryCompileError object." The `bin()` unit rule is documented in the Insights stats reference (CWL_QuerySyntax-Stats): the `ms` unit tops out at 1000, so `bin(1000ms)` is legal and buckets by the second while anything above it must be expressed in seconds. Recorded behavior for the refusal: HTTP 400, error code MalformedQueryException, message detail `Compile Error - Invalid bin(<unit-literal>): value exceeds the maximum for ms (1000). Use bin(<equivalent-seconds>s) instead.` carried in the service envelope ` (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)`. Fixed text: `Compile Error - Invalid bin(`, `): value exceeds the maximum for ms (1000). Use bin(`, `) instead.` and the whole envelope apart from the request id. Variable parts taken from the request: the offending bin literal as written (`10000ms`) and the seconds-equivalent suggestion (`10s`). The request id is per-call and is not part of the contract.
Emulator: the same StartQuery is accepted — HTTP 200 with a queryId body — so no error is raised at all. Everything the check asserts before this point passes on the emulator: `bin(10s)`, `bin(10sec)` and `bin(10secs)` all floor events to the same UTC 10-second buckets, emit no row for an empty bucket, agree with hand bucketing aliased and unaliased, and `bin(1000ms)` correctly buckets by the second. Only the above-maximum millisecond literal is mis-classified.
Why: a client that mistypes a bin width in milliseconds gets a query id instead of a compile error, so it polls GetQueryResults and consumes whatever bucketing the emulator improvises for a width AWS never runs. The failure mode is silent and the numbers are wrong rather than absent — aggregation over a 10000 ms bin either buckets at some other width or at the ms maximum, and the caller has no signal that its query was never valid.
Fix: the StartQuery handler's Insights query validation — the `bin()` unit/magnitude check in the query compiler, which must reject an `ms` magnitude above 1000 with MalformedQueryException before a query record is created (and must register no query for the refused call).
Traces: logs.insights-bin-ten-second-buckets-agree-across-unit-spellings.

----------------------------------------------------------------
Cause 2 of 5: the MalformedQueryException for `datefloor(@timestamp, <not-a-period>)` reports the span of the FUNCTION CALL instead of the span of the whole offending command.
Failing check: logs.insights-datefloor-without-a-period-rejected

AWS: Smithy models MalformedQueryException as a 400 client error on StartQuery. Recorded behavior for this refusal class: HTTP 400, code MalformedQueryException, message `Too Few Arguments ([<first>,<last>])` plus the service envelope ` (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)`. `<first>` and `<last>` are 1-based character offsets of the offending COMMAND in the service's own expanded query text, which prefixes a SOURCE clause of 50 characters plus the log group name ahead of the submitted query: `<first>` = 50 + len(logGroupName), `<last>` = `<first>` + len(queryString) - 1 for a single-command query. Fixed text: `Too Few Arguments ([`, `])` and the envelope; variable parts: the two offsets, derived from the request's log group name and query string. The offsets are a rule, not a recorded constant — the check derives them from the group name it generated.
Emulator: for `fields datefloor(@timestamp, 1x) as floored` on a 29-character group name the emulator answered code MalformedQueryException with `Too Few Arguments ([86,110]) ...` where the rule gives `Too Few Arguments ([79,121]) ...`. 79 = 50 + 29 is the command's start; 86 = 79 + 7 is the offset of the `datefloor` token inside that command, and 110 = 86 + 25 - 1 spans exactly `datefloor(@timestamp, 1x)` (25 characters). The emulator therefore measures the function-call expression, not the command. The sibling form `fields datefloor(@timestamp) as floored` (no second argument at all) is reported with the correct command span and passes, so the arithmetic is wrong only on the path where a non-period token is present.
Why: the span is the only machine-readable part of this refusal — a console or an SDK wrapper uses `[first,last]` to underline the failing command in the user's query text. Pointing at the function sub-expression, with a different start offset from the one the same service reports for the neighbouring error, makes the highlight land on the wrong range and makes two refusals of the same query text mutually inconsistent.
Fix: the StartQuery handler's query-compiler error reporting — the offset computation that renders the `[first,last]` span must report the enclosing command's span (measured in the expanded SOURCE-prefixed text) uniformly, not the span of whichever sub-expression raised.
Traces: logs.insights-datefloor-without-a-period-rejected.

----------------------------------------------------------------
Cause 3 of 5: `sort`, `fields` and `filter` after `dedup` are refused with a compile-rule sentence instead of AWS's parse error naming the unexpected symbol and its position.
Failing check: logs.insights-dedup-followed-by-a-command-other-than-limit-rejected

AWS: documented in the Insights `dedup` reference (CWL_QuerySyntax-Dedup) — `limit` is the only command allowed after `dedup`. The refusals are not all one shape. For `stats` after `dedup` AWS returns code MalformedQueryException with detail `Compile Error - Dedup cannot be used before stats` (fixed text, no variable parts). For `sort`, `fields` and `filter` after `dedup` AWS instead returns a PARSE error: code MalformedQueryException, detail `unexpected symbol found <command> at line 1 and position <N>` — fixed text `unexpected symbol found `, ` at line 1 and position `; variable parts: `<command>`, the offending keyword from the request, and `<N>`, the 1-based position of that keyword in the service's own rewritten query text, so that two queries differing only in how far their offending token sits apart report positions differing by exactly that many characters, and the three commands occupying the same position in the same query text all report the same `<N>`. Both forms carry the envelope ` (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)`.
Emulator: `stats` after `dedup` is correct and that assertion passes. `sort` after `dedup` is refused with code MalformedQueryException and detail `Compile Error - Dedup cannot be used before sort` — the compile-rule sentence generalised to every following command — where AWS answers `unexpected symbol found sort at line 1 and position <N>`. The envelope itself is present and well-formed. The `fields` and `filter` variants sit behind the same assertion and are refused the same (wrong) way.
Why: the message text and its embedded position are the contract for this refusal class. A client that surfaces the parse position to a user, or matches on `unexpected symbol found` to distinguish a grammar error from a semantic compile rule, sees neither the keyword/position pair nor a message it can classify; a tool that relocates its caret by the reported position has nothing to read at all.
Fix: the StartQuery handler's Insights query compiler — the post-`dedup` command check must keep the semantic sentence only for `stats` and let `sort`/`fields`/`filter` fall through to the grammar/parse path that emits `unexpected symbol found <token> at line 1 and position <N>` with the position measured in the rewritten query text.
Traces: logs.insights-dedup-followed-by-a-command-other-than-limit-rejected.

----------------------------------------------------------------
Cause 4 of 5: a `pattern @message | diff` row omits the diff verdict fields `@findingType`, `@diffCount` and `@baselinePattern` entirely.
Failing check: logs.insights-diff-without-a-preceding-pattern-rejected

AWS: documented in the Insights compare/diff reference (CWL_AnalyzeLogData_Compare). `diff` compares the queried period with the equal-length period immediately preceding it, and each returned row carries, alongside `@timelinePattern`, the verdict fields `@findingType` (`NEW` for a pattern present only in the current period, `MISSING` for one present only in the baseline, `CHANGE_IN_COUNT` otherwise), `@diffCount` (the count delta as a string) and `@baselinePattern` (the baseline period's pattern object, the empty string when the baseline holds no such pattern). For a single planted shape of 3 events in the current period against an empty baseline the row reads `@findingType` = `NEW`, `@diffCount` = `3`, `@baselinePattern` = `""`. Fixed text: the field names and the `NEW`/`MISSING`/`CHANGE_IN_COUNT` enumeration; variable parts: the count, taken from the ingested events, and the pattern objects, derived from state.
Emulator: the refusal leg of this check passes — `fields @message | diff` with no preceding `pattern` is correctly refused 400 MalformedQueryException with `Compile Error - Diff compilation Failed : Diff operation has to be used after Pattern` in the envelope — and `pattern @message | diff` then runs to `Complete` and returns exactly one row. But that row carries none of the three verdict fields: `(row.get('@findingType'), row.get('@diffCount'), row.get('@baselinePattern'))` read `(None, None, None)` where the rule gives `('NEW', '3', '')`.
Why: without `@findingType`/`@diffCount` a `diff` result is indistinguishable from a plain `pattern` result — the whole point of the command is to say which shapes appeared, vanished or changed and by how much. A client reading absent fields as "no change" concludes nothing is new in a period where every pattern is new, and the `Complete` status asserts the answer is authoritative.
Fix: the Insights query engine's `diff` command — it must compute the baseline period, classify each pattern against it, and serialise `@findingType`, `@diffCount` and `@baselinePattern` into the result rows. Note the open issue 20261213T152638Z-logs-4-net-new-causes-a-startquery-on.md (Cause 2) covers the missing pattern TEXT in `@timelinePattern`/`@baselinePattern` for a different check; closing that one does not add these three verdict fields, and this check does not appear in its replay key list.
Traces: logs.insights-diff-without-a-preceding-pattern-rejected.

----------------------------------------------------------------
Cause 5 of 5: the refusal for a sixth `SOURCE logGroups(namePrefix: [...])` value is worded differently from AWS's.
Failing check: logs.insights-source-sixth-name-prefix-rejected

AWS: documented in the Insights SOURCE reference (CWL_QuerySyntax-Source) — `logGroups()` takes at most five `namePrefix` values. A sixth is refused at StartQuery with HTTP 400, code MalformedQueryException and detail `Compile Error - Compilation Failed: Only up to 5 namePrefixes are allowed`, carried in the envelope ` (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)`. The detail is entirely fixed text — it names the limit, not the submitted prefixes — and only the request id varies per call.
Emulator: the status and code are right (400 / MalformedQueryException) and the envelope is well-formed, but the detail reads `Compile Error - Maximum 5 prefixes are allowed` instead of `Compile Error - Compilation Failed: Only up to 5 namePrefixes are allowed`. The accepted five-prefix leg passes: five prefixes select the named group and count its events, and the refused query is correctly left out of DescribeQueries.
Why: the error message is a requirement. Clients and test suites that match this refusal on its documented sentence — the only way to distinguish the namePrefix cap from the other compile failures that share the MalformedQueryException code — do not match, and a message that drops the `Compilation Failed:` prefix and renames `namePrefixes` to `prefixes` reads as a different error class to anything parsing it.
Fix: the StartQuery handler's SOURCE-clause validation — the namePrefix cap check's message text.
Traces: logs.insights-source-sixth-name-prefix-rejected.

## Evidence
Suite: simparity-behavioral-aws-v1 — 1317/1457 passed (90.4%); mismatched 106, errored 34. 121 failing check entries were listed; 116 are marked OWNED by an open issue and were skipped. The five below are the only failures in the whole run that are neither ALREADY FILED nor OWNED, and all five sit under the `### logs` heading.

Cause 1 — [mismatch] logs.insights-bin-ten-second-buckets-agree-across-unit-spellings
  check_logs_insights_bin_ten_second_buckets_agree_across_unit_spellings.py line 149 -> _refusal line 45:
    raise AssertionError(f"expected StartQuery to be refused, it returned {out!r}")
    AssertionError: expected StartQuery to be refused, it returned {'queryId': '...', 'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'application/x-amz-json-1.1', ...}}}
  Call under test: logs.start_query(logGroupNames=[<g>], startTime=<s>, endTime=<e>, queryString="stats count(*) as n by bin(10000ms) as b").
  Expected: ClientError, HTTP 400, Code MalformedQueryException, Message "Compile Error - Invalid bin(10000ms): value exceeds the maximum for ms (1000). Use bin(10s) instead. (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <rid>; Proxy: null)".
  Actual:   HTTP 200 with a queryId; no error.
  Passed before it on the same emulator: bin(10s)/bin(10sec)/bin(10secs) agree with hand bucketing (3 buckets, no row for the empty one), the unaliased bin(10s) form, and bin(1000ms) bucketing by the second.

Cause 2 — [mismatch] logs.insights-datefloor-without-a-period-rejected
  check_logs_insights_datefloor_without_a_period_rejected.py line 139:
    assert (code, message) == ("MalformedQueryException", text)
    AssertionError: 'fields datefloor(@timestamp, 1x) as floored' was refused with ('MalformedQueryException', 'Too Few Arguments ([86,110]) (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <rid>; Proxy: null)'), expected MalformedQueryException 'Too Few Arguments ([79,121]) (... same envelope, same rid ...)'
  Span rule: first = 50 (SOURCE clause) + len(logGroupName); last = first + len(queryString) - 1. Here len(group)=29 -> [79,121] for the 43-character query.
  Actual [86,110] = offset of the `datefloor` token (79+7) spanning the 25 characters of `datefloor(@timestamp, 1x)` — the function call, not the command.
  Passed before it: the sibling query `fields datefloor(@timestamp) as floored` is refused with the correct command span, and `fields @message, datefloor(@timestamp, 1m) as floored` returns the minute floor.

Cause 3 — [mismatch] logs.insights-dedup-followed-by-a-command-other-than-limit-rejected
  check_logs_insights_dedup_followed_by_a_command_other_than_limit_rejected.py line 107:
    AssertionError: sort after dedup in "parse @message 'zone=* seq=*' as zone, seq | sort seq desc | dedup zone | sort zone asc" was refused with ('MalformedQueryException', 'Compile Error - Dedup cannot be used before sort')
  Expected: ('MalformedQueryException', 'unexpected symbol found sort at line 1 and position <N>'), with <N> the 1-based position of the offending keyword in the service's rewritten query text — verified by comparing two queries whose sort tokens sit a known number of characters apart, and reused for the `fields` and `filter` variants at the same position.
  Actual:   the semantic compile sentence 'Compile Error - Dedup cannot be used before sort' (envelope present and stripped by the harness before comparison).
  Passed before it: `stats` after dedup -> 'Compile Error - Dedup cannot be used before stats', which is exactly right.
  Left unverified behind the failure: the `fields`/`filter` refusals, that a refused query leaves no DescribeQueries record, and that `dedup zone | limit 10` keeps one row per zone.

Cause 4 — [mismatch] logs.insights-diff-without-a-preceding-pattern-rejected
  check_logs_insights_diff_without_a_preceding_pattern_rejected.py line 150:
    assert verdict == ("NEW", "3", "")
    AssertionError: the pattern absent from the empty baseline read (None, None, None); expected ('NEW', '3', '')
  verdict = (row['@findingType'], row['@diffCount'], row['@baselinePattern']) on the single row returned by logs.start_query(logGroupNames=[<g>], startTime=<s>, endTime=<s>+10, queryString="pattern @message | diff") after it reaches Complete, with 3 events of one shape planted in the window and an empty baseline period.
  Expected: @findingType 'NEW', @diffCount '3', @baselinePattern ''.
  Actual:   none of the three fields is present on the row.
  Passed before it: `fields @message | diff` (no preceding pattern) correctly refused 400 MalformedQueryException with 'Compile Error - Diff compilation Failed : Diff operation has to be used after Pattern' in the AWSLogs envelope, and the accepted query returns exactly 1 row.

Cause 5 — [mismatch] logs.insights-source-sixth-name-prefix-rejected
  check_logs_insights_source_sixth_name_prefix_rejected.py line 125:
    assert (code, message) == ("MalformedQueryException", expected)
    AssertionError: six namePrefix values answered 'MalformedQueryException' 'Compile Error - Maximum 5 prefixes are allowed (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <rid>; Proxy: null)'
  Query: "SOURCE logGroups(namePrefix: ['<g>', '<g>-unused1'..'<g>-unused5']) | stats count(*) as hits".
  Expected detail: 'Compile Error - Compilation Failed: Only up to 5 namePrefixes are allowed' in the same envelope.
  Actual detail:   'Compile Error - Maximum 5 prefixes are allowed'.
  Passed before it: the five-prefix form selects the group and counts its 4 events, and the refused query is not listed by DescribeQueries.

## Steps to Reproduce
Boot the emulator from this checkout and replay the five `logs` checks named in trace_ids. Each cause reproduces on its own:

Cause 1 (bin(10000ms) accepted):
  1. logs.CreateLogGroup(<g>); logs.CreateLogStream(<g>, 'ticks').
  2. logs.PutLogEvents(<g>, 'ticks', events at a 10-second boundary +0/+4000/+9999/+10000/+10001/+30500 ms) and poll `stats count(*) as n` until all are indexed.
  3. StartQuery(logGroupNames=[<g>], queryString="stats count(*) as n by bin(1000ms) as b | sort b asc") -> expect per-second buckets (this passes).
  4. StartQuery(logGroupNames=[<g>], queryString="stats count(*) as n by bin(10000ms) as b") -> expect 400 MalformedQueryException with detail "Compile Error - Invalid bin(10000ms): value exceeds the maximum for ms (1000). Use bin(10s) instead."; observe HTTP 200 and a queryId.

Cause 2 (datefloor error span):
  1. logs.CreateLogGroup(<g>) + CreateLogStream(<g>, 'tick') + one PutLogEvents event.
  2. StartQuery(logGroupName=<g>, queryString="fields datefloor(@timestamp) as floored") -> note the reported [first,last]; it equals [50+len(<g>), 50+len(<g>)+38-1] (correct).
  3. StartQuery(logGroupName=<g>, queryString="fields datefloor(@timestamp, 1x) as floored") -> expect [50+len(<g>), 50+len(<g>)+43-1]; observe the span of the `datefloor(@timestamp, 1x)` sub-expression instead (start shifted by 7, length 25).

Cause 3 (dedup-before-sort/fields/filter wording):
  1. logs.CreateLogGroup(<g>) + CreateLogStream(<g>, 'edge') + 6 events "zone=<z> seq=<i>".
  2. head = "parse @message 'zone=* seq=*' as zone, seq | sort seq desc | dedup zone".
  3. StartQuery(<head> | stats count(*) as n by zone) -> 'Compile Error - Dedup cannot be used before stats' (passes).
  4. StartQuery(<head> | sort zone asc) -> expect 'unexpected symbol found sort at line 1 and position <N>'; observe 'Compile Error - Dedup cannot be used before sort'.
  5. Repeat with `| fields zone, seq` and `| filter zone = 'red'` -> expect the same parse-error shape naming `fields`/`filter` at the same <N>.
  6. Compare step 4 against StartQuery("dedup @logStream | sort @timestamp desc") -> the two reported positions must differ by exactly the distance between the two `| sort` tokens.
  7. DescribeQueries(logGroupName=<g>) -> no refused query is recorded; then StartQuery(<head> | limit 10) -> one row per zone: ('blue','4'), ('green','3'), ('red','5').

Cause 4 (diff verdict fields):
  1. logs.CreateLogGroup(<g>) + CreateLogStream(<g>, 'app'); read creationTime from DescribeLogGroups.
  2. Choose a 10-second window starting 20 s after creation so the equally long baseline period also post-dates creation; wait for the window to close.
  3. PutLogEvents 3 events "job <i> finished in 3ms" inside the window, nothing in the baseline period.
  4. StartQuery(logGroupNames=[<g>], startTime/endTime = that window, queryString="fields @message | diff") -> expect 400 MalformedQueryException 'Compile Error - Diff compilation Failed : Diff operation has to be used after Pattern' (passes).
  5. StartQuery(... queryString="pattern @message | diff") and poll to Complete -> expect the single row to carry @findingType 'NEW', @diffCount '3', @baselinePattern ''; observe all three absent.

Cause 5 (sixth namePrefix wording):
  1. logs.CreateLogGroup(<g>) + CreateLogStream(<g>, 'audit') + 4 JSON events.
  2. StartQuery(queryString="SOURCE logGroups(namePrefix: ['<g>','<g>-unused1'..'<g>-unused4']) | stats count(*) as hits") -> completes with hits=4 (passes).
  3. StartQuery with a sixth prefix '<g>-unused5' added -> expect 400 MalformedQueryException with detail 'Compile Error - Compilation Failed: Only up to 5 namePrefixes are allowed'; observe 'Compile Error - Maximum 5 prefixes are allowed'.
  4. DescribeQueries -> the accepted query is listed, the refused one is not.
