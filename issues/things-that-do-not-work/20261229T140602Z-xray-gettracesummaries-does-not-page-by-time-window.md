Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: xray.get-trace-summaries-walk-returns-older-hours-on-later-pages-each-trace-once
Issue-Shape-Id: com.amazonaws.xray#AWSXRay
Issue-Key: xray.get-trace-summaries-walk-returns-older-hours-on-later-pages-each-trace-once|run#16|AssertionError|assert positions[0] < positions[1] < positions[2], (
Issue-Finder-Service: com.amazonaws.xray#AWSXRay
Issue-Trace-Services: com.amazonaws.xray#AWSXRay
Issue-Commit: 94dbd04fac4549311ed1db249de9cd50eeecff6c

# xray: GetTraceSummaries does not page by time window — traces from different clock hours share one page, so the walk is not ordered newest-page-first

> _Note: this issue was identified against the code base at commit `94dbd04fac4549311ed1db249de9cd50eeecff6c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetTraceSummaries

## Description
Cause 1 of 1: GetTraceSummaries paginates by an arbitrary item count instead of by time window, so traces recorded in different clock hours are returned together on the same page and the newest-to-oldest page ordering AWS guarantees is lost. Failing check: xray.get-trace-summaries-walk-returns-older-hours-on-later-pages-each-trace-once.

AWS: Smithy (services/service-com-amazonaws-xray-awsxray/smithy-model) models GetTraceSummaries with required StartTime/EndTime, an optional NextToken, and paginated {inputToken: NextToken, outputToken: NextToken, items: TraceSummaries}; the output member ApproximateTime is documented as "The start time of this page of results." — i.e. each page of a walk is one time window of the requested range, not an arbitrary slice of a flat result list. AWS walks the range in reverse chronological order: the page covering the newest window comes first and each subsequent page covers an older window, so a trace whose start time falls in an older clock hour than another trace is never returned on an earlier page than it, and every trace in the range appears exactly once across the walk. Each page but the last carries a NextToken; the last page carries none. (Ordering/window semantics: recorded behavior plus the ApproximateTime documentation; the model itself does not state the window size.)

Emulator: with one closed root segment put in each of three consecutive clock hours (current hour, previous hour, the hour before that) and a single walk over a range spanning all three with FilterExpression service("<name>"), the emulator returned the two newest-hour traces together on page 0 and the oldest on page 1 across a 3-page walk. The check's page index per trace, newest-to-oldest, was [0, 0, 1] of 3, where AWS yields strictly increasing indices. The walk did list each trace exactly once, so the defect is purely in how pages are cut: pages are not bounded by a time window and ApproximateTime does not advance one window per page.

Why: a client that paginates GetTraceSummaries and relies on reverse-chronological page ordering — stopping the walk once it reaches a page whose ApproximateTime is older than the window it cares about, or merging pages assuming each page covers one time window — silently drops or mis-buckets traces. Console-style "most recent traces first" views and incremental tailers that checkpoint on page boundaries read traces out of order or re-read them.

Fix: the GetTraceSummaries handler's pagination in the xray service crate — the NextToken cursor and page assembly must partition [StartTime, EndTime) into time windows and emit one window per page, newest window first, setting ApproximateTime to that page's window start, rather than slicing a flat, count-bounded list of matching summaries. The state/index that backs trace-summary lookup must be queryable by window so a resumed walk returns the same pages (the check also re-walks the identical query and requires identical pages).

No open issue covers this: 20261025T043615Z-xray-3-net-new-behavioral-root-causes-getservicegraph.md concerns GetTraceSummaries ResponseTimeRoot derivation and 20261121T160051Z-cloudwatch-ecs-ssm-xray-2-net-new-causes.md concerns segments from a Fargate task never being indexed at all — neither touches page partitioning.

Traces: xray.get-trace-summaries-walk-returns-older-hours-on-later-pages-each-trace-once.

## Evidence
Expected (AWS): a GetTraceSummaries walk over a range spanning three clock hours returns each hour's trace on a successively later page — page indices for the newest-to-oldest traces strictly increasing (e.g. [0, 1, 2]) — with ApproximateTime on each page equal to that page's window start, every page but the last carrying a NextToken, and a re-walk of the same query returning identical pages.

Actual (emulator): AssertionError from check_xray_get_trace_summaries_walk_returns_older_hours_on_later_pages_each_trace_once.py line 102: "each older hour's trace must come on a later page than the newer ones; pages for the newest-to-oldest traces were [0, 0, 1] of 3". The two newest-hour traces were emitted on the same page; pages are cut by count, not by time window. HTTP status was 200 on every page and all three traces were listed exactly once, so this is an ordering/partitioning divergence, not a refusal or a loss of data.

## Steps to Reproduce
1. Pick now = current time and hour_start = now - now % 3600.
2. PutTraceSegments three times, once per moment in [hour_start + (now-hour_start)/2, hour_start - 1800, hour_start - 5400]; each document is a closed root segment {id, name: <unique service name>, trace_id: "1-<hex epoch of the moment>-<24 hex>", start_time: at, end_time: at+0.25}. Each call must return UnprocessedTraceSegments == [].
3. Walk GetTraceSummaries with StartTime = hour_start - 7200, EndTime = now + 60, FilterExpression = 'service("<unique service name>")', following NextToken to the end.
4. Record the page index of each of the three trace ids. AWS gives strictly increasing indices newest-to-oldest; the emulator gives [0, 0, 1] of 3 pages.
5. Repeat the walk from the start and compare page contents — they must be identical.
