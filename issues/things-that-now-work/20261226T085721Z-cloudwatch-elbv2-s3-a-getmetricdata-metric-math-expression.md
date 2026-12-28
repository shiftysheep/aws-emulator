Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__elbv2__s3.metric-math-5xx-rate-derives-from-alb-target-counts
Issue-Key: cloudwatch__elbv2__s3.metric-math-5xx-rate-derives-from-alb-target-counts|run#21|AssertionError|assert sorted(got["rate"]) == both, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.s3#AmazonS3
Issue-Commit: d04184312a1180e3fd0bef8acc497e331c88c61c

# cloudwatch__elbv2__s3: a GetMetricData metric-math expression yields a datapoint at a minute its operand series do not share

> _Note: this issue was identified against the code base at commit `d04184312a1180e3fd0bef8acc497e331c88c61c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricData

## Description
Cause 1 of 1: GetMetricData's metric-math evaluator answers the arithmetic expression `100 * m1 / m2` with MORE timestamps than the two operand series share, so the derived series is longer than the data it is derived from. Failing check: cloudwatch__elbv2__s3.metric-math-5xx-rate-derives-from-alb-target-counts.

AWS:      Smithy (cloudwatch 2010-08-01, com.amazonaws.cloudwatch#GraniteServiceVersion20100801): GetMetricData takes MetricDataQueries (required) with StartTime/EndTime and returns MetricDataResults; MetricDataQuery$Expression is documented as "either a Metrics Insights query, or a metric math expression to be performed on the returned data", and the only modelled error is InvalidNextToken (400). The model states no evaluation rule for an expression, so this is recorded behavior only: for a binary arithmetic expression over two MetricStat operands at the same Period, the recording shows the result carrying a datapoint at exactly the periods that BOTH operand series report, and at each such period the value the operator gives for that period's two operand values. A period that only one of the two operands reports does not appear in the expression's series. The two operands here are AWS/ApplicationELB HTTPCode_Target_5XX_Count (LoadBalancer dimension) and RequestCount (TargetGroup dimension), both Period=60, Stat=Sum, over the window the requests were sent in.
Emulator: the expression's series has a period the operands do not share. In the replayed run the two operand series shared exactly one minute (set(m1) & set(m2)), while the `rate` expression returned two minutes — one extra minute that is not in the intersection. The operand series themselves summed to the expected totals (the 5XX count and the request count assertions ahead of this one passed), so the divergence is in how the expression is aligned/filled per timestamp, not in the operand sums. Which operand is absent at the extra minute is not visible in the replay output; either it is a minute only one operand reports (so the absent side is being read as a value and the bucket kept) or a minute neither reports (so the bucket is invented).
Why:      the timestamp SET and the point count of a math result are what dashboards, Metrics-Insights panels and math-expression alarms evaluate. An extra bucket lengthens the derived series, so an N-of-M math alarm evaluates a window AWS never filled, and a ratio panel shows a 0 %/0-valued minute (or an invented minute) where AWS shows nothing at all. A client computing an error RATE cannot tell a minute with no traffic from a minute with no errors.
Fix:      the CloudWatch metric-math expression evaluator in the cloudwatch crate (the per-timestamp operand alignment used by GetMetricData), not the ALB metric publisher. NOTE the tension a fixer must reconcile: resolved issue 20261215T044239Z-cloudwatch-5-net-new-causes-percentile-alarms-statereasondata.md (Cause 2) changed this very alignment to "a bucket at least one operand reports is answered, with the absent side read as 0" for every binary operator, citing a recording in which one operand was a never-written metric. This check's recording shows the opposite for two series that both HAVE data in the window: the expression's timestamps are the intersection. The alignment rule must satisfy both recordings (e.g. an operand series that is entirely absent in the window versus a hole inside a reported series), so this is not a matter of re-reverting that change.
Hypothesis: the extra minute is the warm-up request minute, in which RequestCount reports but HTTPCode_Target_5XX_Count does not, and the emulator reads the absent 5XX operand as 0 and keeps the bucket. The replay output does not state this, so it is labelled a hypothesis.
Traces:   cloudwatch__elbv2__s3.metric-math-5xx-rate-derives-from-alb-target-counts.

## Evidence
Check cloudwatch__elbv2__s3.metric-math-5xx-rate-derives-from-alb-target-counts [mismatch]:
  File "check_cloudwatch__elbv2__s3_metric_math_5xx_rate_derives_from_alb_target_counts.py", line 87, in run
    assert sorted(got["rate"]) == both
  AssertionError: the expression should yield exactly the minutes both series have: [datetime.datetime(2026, 12, 26, 8, 27, tzinfo=tzlocal()), datetime.datetime(2026, 12, 26, 8, 28, tzinfo=tzlocal())] vs [datetime.datetime(2026, 12, 26, 8, 28, tzinfo=tzlocal())]

Expected: the `rate` MetricDataResult's Timestamps == sorted(set(m1 timestamps) & set(m2 timestamps)) — the expression reports exactly the periods both operands report (one minute in this run).
Actual:   the `rate` result reported two minutes, one of them a minute outside the operands' intersection.
The two preceding assertions passed, so (sum(m1), sum(m2)) equalled the 5XX count and the total routed request count, and the two series shared at least one minute. The concrete minute stamps above are per-run values; the requirement is the timestamp SET relation, not those instants.

## Steps to Reproduce
1. PutMetricData is not involved: drive real AWS/ApplicationELB metrics — create an internet-facing ALB with a Lambda target, send a warm-up request that answers 200, then in a later minute send requests that make the target answer 500 as well as 200.
2. cloudwatch.GetMetricData(StartTime=<10 min before>, EndTime=<now+1 min>, MetricDataQueries=[
     {Id: 'm1', MetricStat: {Metric: AWS/ApplicationELB HTTPCode_Target_5XX_Count with the LoadBalancer dimension, Period: 60, Stat: 'Sum'}},
     {Id: 'm2', MetricStat: {Metric: AWS/ApplicationELB RequestCount with the LoadBalancer+TargetGroup dimensions, Period: 60, Stat: 'Sum'}},
     {Id: 'rate', Expression: '100 * m1 / m2'}]).
3. Compare sorted(rate.Timestamps) with sorted(set(m1.Timestamps) & set(m2.Timestamps)) — AWS returns the same set; the emulator returns a superset containing a minute only one operand (or neither) reports.
4. Then check each shared minute's value: rate[t] == 100 * m1[t] / m2[t].

## Resolution

FIXED. A binary operator over two series aligned them over the UNION of their time stamps, reading
an operand with no datapoint at a time stamp as 0 there
(`src/state/metric_math.rs`, `Evaluation::zip_indexed`), so a rate carried a datapoint in a period
only its denominator reported. The alignment is now bounded by what each operand COVERS — the closed
span between its first and its last reported datapoint (`reported_span`/`covers`) — so:

* two operands that both report in the window answer exactly the periods they SHARE, which is this
  check's recording;
* a HOLE between two reported periods is still inside both spans, so it is answered with the absent
  side read as 0 and the bucket kept, which is the hole recording of
  `issues/things-that-now-work/20261215T044239Z-cloudwatch-5-net-new-causes-percentile-alarms-statereasondata.md`
  (Cause 2);
* an operand that reports NOTHING over the window spans nothing and so bounds nothing, which is the
  same issue's never-written-operand recording: an additive expression is the other operand's own
  series and a multiplicative one is that series valued 0;
* a covered period whose two values leave the operator no finite number is still counted among the
  result's dropped points, while a period outside a span is not dropped — no arithmetic was owed
  there.

The two suites that had pinned the union rule now pin this one, each with rows for the recorded
shapes beside the new ones (`tests/all/metric_math_operand_alignment.rs`,
`tests/all/metric_data_plane_identity.rs`).
