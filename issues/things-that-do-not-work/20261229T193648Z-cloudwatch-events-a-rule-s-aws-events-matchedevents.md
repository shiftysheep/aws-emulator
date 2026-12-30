Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__events.eventbridge-matched-events-non-minute-period-beyond-three-hours-rejected
Issue-Key: cloudwatch__events.eventbridge-matched-events-non-minute-period-beyond-three-hours-rejected|_settle#17|AssertionError|raise AssertionError(f"MatchedEvents never held one value for {hold_s}s; last read {last!r}")
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.eventbridge#AWSEvents
Issue-Commit: d95cdeb24cda3ce896cc2b3570a11e56d1c955e9

# cloudwatch__events: a rule's AWS/Events MatchedEvents series never settles — GetMetricStatistics reads of the same window never hold one value, so the Period multiple-of-60 scenario reaches no verdict

> _Note: this issue was identified against the code base at commit `d95cdeb24cda3ce896cc2b3570a11e56d1c955e9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStatistics

## Description
Cause 1 of 1: the AWS/Events MatchedEvents series published for an EventBridge rule is not stable under repeated reads of the SAME time window, so a client polling it never observes a settled total. Failing check: cloudwatch__events.eventbridge-matched-events-non-minute-period-beyond-three-hours-rejected.

AWS: EventBridge publishes AWS/Events MatchedEvents for each rule, dimensioned EventBusName + RuleName, about a minute after the match, as one or more datapoints whose timestamps sit at the minute of the match (recorded behavior only for the publication delay; the metric itself is documented at https://docs.aws.amazon.com/eventbridge/latest/userguide/eb-monitoring.html). Once published, the datapoints are immutable: GetMetricStatistics over a FIXED StartTime/EndTime window with a fixed Period returns the same Sum on every subsequent call, so a client that polls the series reads a value that stops changing (here: Sum == 3 for the 3 matching entries PutEvents accepted). Smithy (GetMetricStatistics): Namespace @required @length 1..255 @pattern ^[^:], MetricName @required, Period @required @range min 1, output Datapoints; modeled errors InvalidParameterValueException (awsQueryError InvalidParameterValue, HTTP 400), InvalidParameterCombinationException, MissingRequiredParameterException, InternalServiceFault. The AWS behavior the rest of the check asserts — Period=90 on the same series refused 400 InvalidParameterValue with the message "The parameter Period must be a multiple of 60." (fixed text, no variable parts), for both a StartTime 4 hours back and 1 hour back, while Period=60/120/30 are served — is NEVER REACHED and is therefore not claimed to be broken here.

Emulator: after PutEvents reports FailedEntryCount=0 on the check's own bus for 3 entries matching the rule's pattern {"source": [<source>]}, GetMetricStatistics(Namespace=AWS/Events, MetricName=MatchedEvents, Dimensions=[EventBusName=<bus>, RuleName=<rule>], StartTime=now-1h, EndTime=now+2m, Period=60, Statistics=[Sum]) is polled every 2 s and the summed Sum of the returned Datapoints never holds a single value for 60 consecutive seconds within the check's settle budget. The run ends with: AssertionError: MatchedEvents never held one value for 60.0s; last read 3.0. The final read carries the correct total (3.0), so the series is produced but keeps changing between reads of the same window — either it is absent/partial and only reaches 3.0 too late to hold, or the Sum moves (points added, replaced or dropped) while the window is re-read. Hypothesis: the datapoints for a matched event are (re)published on a repeating timer or on read, or are written with timestamps/retention that make them enter and leave a fixed StartTime/EndTime window, instead of being written once at the minute of the match and then left immutable.

Why: a client that polls MatchedEvents to confirm a rule matched — which is the documented way to verify EventBridge rule delivery, and what dashboards, alarms and the AWS console do — never sees the series converge. Any consumer that waits for the metric to stop changing (an alarm evaluating consecutive periods, a test that polls until stable, a dashboard refresh) reads a different Sum each time and either never fires, fires on a transient value, or double-counts the same matches. It also masks every later behavior on the same series, including the Period multiple-of-60 refusal.

Fix: the AWS/Events MatchedEvents publication in the events rule-matching path (the PutEvents/rule-match handler that emits the per-rule metric) together with the metric store's datapoint timestamping and retention that cloudwatch's GetMetricStatistics handler aggregates — one datapoint per match, stamped at the match minute, written once and never re-emitted or expired out of a window that still contains it.

Traces: cloudwatch__events.eventbridge-matched-events-non-minute-period-beyond-three-hours-rejected (the only failing check in this service not already owned by an open issue; no existing open issue mentions MatchedEvents).

## Evidence
Expected (AWS): with 3 entries accepted by PutEvents on a custom bus whose rule matches all of them, repeated GetMetricStatistics(Namespace=AWS/Events, MetricName=MatchedEvents, Dimensions=[EventBusName,RuleName], Period=60, Statistics=[Sum]) over a StartTime=now-1h / EndTime=now+2m window converges to a Sum of 3.0 and then returns that same total on every further call — unchanged across reads 2 s apart for at least 60 s. Only then does the check exercise the real assertion: GetMetricStatistics with Period=90 on that series is refused HTTP 400 InvalidParameterValue with the message "The parameter Period must be a multiple of 60." (entirely fixed text) for both a 4-hour-back and a 1-hour-back StartTime, while Period=60, 120 and 30 are served.

Actual (emulator): the poll never stabilises. Replay output:
  File "check_cloudwatch__events_eventbridge_matched_events_non_minute_period_beyond_three_hours_rejected.py", line 97, in run
    settled = _settle(ctx, lambda: total(_INSIDE, 60), hold_s=60.0)
  File "...", line 159, in _settle
    raise AssertionError(f"MatchedEvents never held one value for {hold_s}s; last read {last!r}")
  AssertionError: MatchedEvents never held one value for 60.0s; last read 3.0
The last read is the correct total (3.0), so the metric is served but the summed value of the fixed window differs between successive reads. The run aborts at that point, so the Period=90 refusal, its message, and the Period=30/60/120 reads on the same window are never exercised.

## Steps to Reproduce
1. events.CreateEventBus(Name=<bus>) on a fresh custom bus.
2. events.PutRule(Name=<rule>, EventBusName=<bus>, EventPattern={"source": [<source>]}, State=ENABLED).
3. events.PutEvents with 3 entries on <bus> carrying Source=<source>; assert FailedEntryCount == 0.
4. Poll cloudwatch.GetMetricStatistics(Namespace="AWS/Events", MetricName="MatchedEvents", Dimensions=[{EventBusName:<bus>},{RuleName:<rule>}], StartTime=now-1h, EndTime=now+2m, Period=60, Statistics=["Sum"]) every 2 s and sum the Datapoints' Sum on each read.
5. Observe that the summed value does not stay unchanged across reads for 60 consecutive seconds, although the final read is the correct 3.0. On AWS the total reaches 3.0 and then never moves.
6. (Not reached on the emulator) Re-issue the same call with Period=90 and a StartTime 4 hours back, then 1 hour back: AWS refuses both with HTTP 400 InvalidParameterValue, message "The parameter Period must be a multiple of 60.", and still serves Period=60, 120 and 30.
