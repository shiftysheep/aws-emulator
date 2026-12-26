Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs.insights-bin-ten-second-buckets-agree-across-unit-spellings logs.insights-isvalidip-judges-address-notations-and-groups-by-verdict logs.insights-sortslast-in-filter-or-sort-rejected
Issue-Shape-Id: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Key: logs.insights-bin-ten-second-buckets-agree-across-unit-spellings|run#25|AssertionError|assert (code, msg) == ("MalformedQueryException", expected_msg), (
Issue-Key: logs.insights-isvalidip-judges-address-notations-and-groups-by-verdict|run#19|AssertionError|assert rows == want, f"{per_event!r} returned {rows!r}; expected {want!r}"
Issue-Key: logs.insights-sortslast-in-filter-or-sort-rejected|_refused_with#22|AssertionError|raise AssertionError(f"StartQuery should refuse this query, it answered {answer!r}")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Commit: 8b7c65753c7b6e2f26e5d47d8d7f4b72bd0bebfc

# logs: 3 net-new Insights causes — bin() ms-cap refusal names no equivalent bin, isValidIp() over an absent field yields no value, and stats sortsLast(*) is accepted instead of refused

> _Note: this issue was identified against the code base at commit `8b7c65753c7b6e2f26e5d47d8d7f4b72bd0bebfc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartQuery

## Description
Three independent CloudWatch Logs Insights defects, all reached through StartQuery/GetQueryResults. None is covered by an open issue: the closest, 20261217T032104Z-logs-5-net-new-causes-malformedqueryexception-messages-for.md, carries other queries' replay keys and not these checks.

Cause 1 of 3: the bin() millisecond-cap refusal does not name the equivalent bin.
AWS: Smithy: StartQuery declares MalformedQueryException (client error, httpError 400) and takes queryString (@length 0..10000). The query language caps the ms unit at 1000, and a larger millisecond bin is refused at compile time with MalformedQueryException / HTTP 400 and a message whose fixed text is "Compile Error - Invalid bin(<expr>): value exceeds the maximum for ms (1000). Use bin(<same duration in the next larger unit>) instead." followed by the service envelope " (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <request id>; Proxy: null)". The variable parts are the bin expression exactly as the request wrote it, the equivalent expression the service computes from it, and the per-request request id; the remainder is fixed text. (Reference: CWL_QuerySyntax-Stats.)
Emulator: the code, status and the first sentence match, but the remedy sentence is emulator-authored: it answers "...value exceeds the maximum for ms (1000). Use a larger time unit to express this duration." instead of "...Use bin(10s) instead." for a request writing bin(10000ms) — it never computes or names the equivalent bin.
Why: a client (or a console/CLI user) matching or displaying the documented remedy gets a different sentence, and any tooling that parses the suggested replacement expression out of the message finds none.
Fix: the Insights query compiler's bin()/time-unit validation message construction in the logs crate — it must render the equivalent larger-unit bin for the duration it rejected.
Traces: logs.insights-bin-ten-second-buckets-agree-across-unit-spellings.

Cause 2 of 3: isValidIp() returns no value at all for an event that lacks the field.
AWS: recorded behavior only (the query language's scalar functions are not in the Smithy model). For `fields label, isValidIp(src) as ok | sort label asc`, every result row carries the `ok` column, and an event whose JSON document has no `src` member gets ok = "0" — an absent field is simply not a valid IP, exactly like an empty string or a number, which the same run shows as "0".
Emulator: the row for the event with no `src` member is returned with the `ok` field omitted entirely (the row is {'label': 'e13-no-field'} where every other row has both columns). The twelve rows whose field is present are judged correctly, so only the absent-field case diverges.
Why: a client reading results positionally or by column count sees a short row and either crashes or silently treats the event as unjudged; a `stats ... by isValidIp(src)` grouping over the same data loses the bucket the event belongs to.
Fix: the Insights evaluator's isValidIp() implementation (and the null/absent-field path of the scalar-function evaluation it shares) in the logs crate — an absent operand must evaluate to the boolean 0, not to "no value".
Traces: logs.insights-isvalidip-judges-address-notations-and-groups-by-verdict.

Cause 3 of 3: `stats sortsLast(*)` is accepted instead of refused.
AWS: Smithy: StartQuery -> MalformedQueryException, client error, httpError 400. sortsLast takes a field, not `*`; a query whose stats clause is `stats sortsLast(*) as last` is refused at compile time with MalformedQueryException and the statement "Query cannot be compiled" (fixed text, no variable part) ahead of the service envelope, and nothing is run or recorded by DescribeQueries.
Emulator: StartQuery answers HTTP 200 and mints a queryId for that query instead of refusing it. (The sibling refusals in the same check — sortsLast inside `filter` and inside `sort` — are produced correctly, so the gap is specific to the `*` argument.)
Why: a client that relies on the compile-time refusal gets a query id for a query AWS never admits, then polls a query that can only disagree with AWS, and the refused query is wrongly recorded in DescribeQueries history.
Fix: the Insights query compiler's aggregate-argument validation in the logs crate — sortsLast (and the other field-only aggregates) must reject `*` with MalformedQueryException "Query cannot be compiled".
Traces: logs.insights-sortslast-in-filter-or-sort-rejected.

## Evidence
Cause 1 — expected: MalformedQueryException, "Compile Error - Invalid bin(10000ms): value exceeds the maximum for ms (1000). Use bin(10s) instead. (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <id>; Proxy: null)". Actual: MalformedQueryException, "Compile Error - Invalid bin(10000ms): value exceeds the maximum for ms (1000). Use a larger time unit to express this duration. (Service: AWSLogs; Status Code: 400; Error Code: MalformedQueryException; Request ID: <id>; Proxy: null)".

Cause 2 — query 'fields label, isValidIp(src) as ok | sort label asc'. Expected last row {'label': 'e13-no-field', 'ok': '0'}; actual {'label': 'e13-no-field'} (no 'ok' column). All twelve rows whose event carries a src value matched, including '0' for a CIDR suffix, a leading space, a host:port, an IPv6 zone id, an empty string and a number.

Cause 3 — StartQuery(queryString="stats sortsLast(*) as last"). Expected: ClientError MalformedQueryException with statement "Query cannot be compiled" (HTTP 400). Actual: HTTP 200 with {'queryId': '...'} — the check's assertion reads "StartQuery should refuse this query, it answered {'queryId': ..., 'HTTPStatusCode': 200 ...}".

## Steps to Reproduce
1. logs.CreateLogGroup + CreateLogStream, PutLogEvents with JSON documents.
2. Cause 1: StartQuery(logGroupNames=[g], queryString="stats count(*) as n by bin(10000ms) as b") and read Error.Message of the MalformedQueryException.
3. Cause 2: plant one event whose JSON document omits `src` alongside events that carry it, then StartQuery("fields label, isValidIp(src) as ok | sort label asc") and inspect the row for the event with no `src`.
4. Cause 3: StartQuery(logGroupName=g, queryString="stats sortsLast(*) as last") and observe that a queryId comes back instead of MalformedQueryException.
5. Re-replay the three checks named in trace_ids.
