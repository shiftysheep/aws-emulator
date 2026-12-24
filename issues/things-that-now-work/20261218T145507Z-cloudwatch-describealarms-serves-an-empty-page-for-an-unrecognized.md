Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.describe-alarms-invalid-next-token-is-ignored cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored cloudwatch.op-contract-describeAlarms-dup
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.describe-alarms-invalid-next-token-is-ignored|run#10|AssertionError|assert token_names == baseline_names, (
Issue-Key: cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored|run#18|AssertionError|assert names_token == {alarm_ok, alarm_in_alarm}, (
Issue-Key: cloudwatch.op-contract-describeAlarms-dup|run#18|AssertionError|assert names_token == {alarm_ok, alarm_in_alarm}, (
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 58c8b3cb7440d1d34a37befe776a1eb88c60812a

# DescribeAlarms serves an EMPTY page for an unrecognized NextToken instead of ignoring the token and returning the first page

> _Note: this issue was identified against the code base at commit `58c8b3cb7440d1d34a37befe776a1eb88c60812a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
Cause 1 of 1: `DescribeAlarms` treats any `NextToken` value it cannot place in its own in-process cursor space as naming the END of the enumeration, and answers an empty final page (empty `MetricAlarms`/`CompositeAlarms`/`LogAlarms`, no `NextToken`). Real CloudWatch ignores such a token and answers the FIRST page of the selection the request's other selectors describe. Failing checks: cloudwatch.describe-alarms-invalid-next-token-is-ignored, cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored, cloudwatch.op-contract-describeAlarms-dup.

AWS: Smithy model `DescribeAlarms` — input members `AlarmNames` (@length 0..100), `AlarmNamePrefix`, `AlarmTypes`, `StateValue`, `MaxRecords` (@range 1..100), `NextToken`; output `MetricAlarms`/`CompositeAlarms`/`LogAlarms` + `NextToken`; @paginated {inputToken: NextToken, outputToken: NextToken, pageSize: MaxRecords}; the single modeled error is `InvalidNextToken` (HTTP 400, awsQueryError code `InvalidNextToken`). Recorded behavior only for the token-handling rule itself: all three checks exercise `DescribeAlarms` with a token that was never minted by the service ("not-a-real-token-xyz-123", "garbage-not-a-real-token") and record that AWS neither raises `InvalidNextToken` (HTTP 200, no error code in the recording) nor consumes the token — it returns the same first page that the identical call without `NextToken` returns, still scoped by `AlarmNames`/`MaxRecords`/`StateValue`. In other words, for this read an unrecognized cursor is equivalent to no cursor; it is never equivalent to a cursor positioned past the end.

Emulator: `services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/ops/describe_alarms.rs` resolves the inbound token with `crate::state::ResumedAt::of(LISTING, input.next_token.as_deref())` and documents the intent in the comment right above it — "a value it can place no cursor of its own in … names no position of the enumeration this process holds, so it names its END and the empty final page is answered". `ResumedAt::page_of` then cuts an empty slice, so the response carries `MetricAlarms: []` with no `NextToken` and HTTP 200. The replays show exactly this: the baseline call returns the check's alarm(s), and the same call plus a garbage token returns `set()` — "expected the garbage NextToken to be ignored and the same first page returned, got set() vs baseline {'sim2real-behav-cwprobe-alarm-…'}" and "expected the garbage NextToken to be ignored and both alarms returned, got set()".

Why: a client that replays a stale or externally-persisted cursor — a retry after a process restart, a token carried across a paginator rebuild, a token minted by a different region/endpoint — is told, with a 200 and no error, that the account holds no alarms matching its selectors. That is silent data loss rather than a refusal: nothing distinguishes "no alarms" from "your cursor was not understood", so alarm-inventory, drift-detection and dashboard code concludes alarms were deleted and may take remediation action on an empty inventory. The same empty answer also breaks the botocore paginator contract, since the first page of a fresh walk can come back empty while alarms plainly exist.

Fix: the inbound-token resolution in the `DescribeAlarms` handler (and the shared cursor helper it calls, `ResumedAt::of` in this crate's state module): an inbound token that resolves to no position of the current enumeration must fall back to the START of the selection (identical to an absent `NextToken`), not to its end. If a refusal is ever introduced for this read it must be the modeled `InvalidNextToken` with HTTP 400 and error code `InvalidNextToken` — fixed text as AWS words it, with no request-derived values — never a 200 with an empty page; but the recordings here show AWS answering 200 with the first page, so the fallback-to-start behavior is what these checks require. Both the `ChildrenOfAlarmName`/`ParentsOfAlarmName` path and the general filter path go through the same resolution, so one change covers both.

Traces: cloudwatch.describe-alarms-invalid-next-token-is-ignored; cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored; cloudwatch.op-contract-describeAlarms-dup. Code citations: services/service-com-amazonaws-cloudwatch-graniteserviceversion20100801/src/ops/describe_alarms.rs lines 245-252 (token resolution and the comment stating the end-of-enumeration intent), lines 443-448 and 466-471 (page cut and response assembly), lines 291-296 (the relationship path's identical cut); crate state module `ResumedAt::of` / `ResumedAt::page_of`.

## Evidence
Check cloudwatch.describe-alarms-invalid-next-token-is-ignored:
  put_metric_alarm(AlarmName=<unique>, ...); describe_alarms(AlarmNames=[name], MaxRecords=5) -> {name}  (baseline OK)
  describe_alarms(AlarmNames=[name], MaxRecords=5, NextToken="not-a-real-token-xyz-123")
    expected (AWS): HTTP 200, MetricAlarms = the same first page = {name}
    actual (emulator): HTTP 200, MetricAlarms = []
    AssertionError: expected the garbage NextToken to be ignored and the same first page returned, got set() vs baseline {'sim2real-behav-cwprobe-alarm-d247129c1e6b'}

Checks cloudwatch.describe-alarms-state-filter-and-invalid-next-token-ignored and cloudwatch.op-contract-describeAlarms-dup:
  two alarms created, set_alarm_state OK / ALARM; StateValue filtering passes (so the selection itself is correct)
  describe_alarms(AlarmNames=[alarm_ok, alarm_in_alarm], NextToken="garbage-not-a-real-token")
    expected (AWS): HTTP 200, MetricAlarms = both named alarms (token ignored, no InvalidNextToken)
    actual (emulator): HTTP 200, MetricAlarms = []
    AssertionError: expected the garbage NextToken to be ignored and both alarms returned, got set()

Emulator source confirming the cause (describe_alarms.rs):
  "This read refuses no token: ... a value it can place no cursor of its own in — one minted elsewhere, kept from another walk or from a previous run of this process, or rewritten in transit — names no position of the enumeration this process holds, so it names its END and the empty final page is answered."
  let start_at = crate::state::ResumedAt::of(LISTING, input.next_token.as_deref());

Model: DescribeAlarms is @paginated (inputToken/outputToken NextToken, pageSize MaxRecords) and declares exactly one error, InvalidNextToken (HTTP 400). Neither a 400 nor an empty 200 page matches the recorded AWS answer, which is the first page.

## Steps to Reproduce
1. cloudwatch.PutMetricAlarm with a unique AlarmName (Namespace unique, MetricName CPUUtilization, Statistic Average, Period 60, EvaluationPeriods 1, Threshold 80.0, ComparisonOperator GreaterThanThreshold, ActionsEnabled false).
2. cloudwatch.DescribeAlarms(AlarmNames=[<that name>], MaxRecords=5) — note the alarm is returned (baseline first page).
3. cloudwatch.DescribeAlarms(AlarmNames=[<that name>], MaxRecords=5, NextToken="not-a-real-token-xyz-123").
   Expected: HTTP 200 with the same MetricAlarms list as step 2 (the unrecognized token is ignored).
   Actual: HTTP 200 with MetricAlarms = [] and no NextToken.
4. Variant: create two alarms, SetAlarmState one to OK and one to ALARM, then DescribeAlarms(AlarmNames=[both], NextToken="garbage-not-a-real-token"). Expected both alarms; actual an empty list. (StateValue=ALARM / StateValue=OK filtering on the same pair passes, isolating the cause to token resolution.)
