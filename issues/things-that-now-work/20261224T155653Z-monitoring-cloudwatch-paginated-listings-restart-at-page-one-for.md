Issue-Source: trace-sweep-divergence
Issue-Trace: cwp-describe-alarms-prefix-pagination
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: cwp-describe-alarms-prefix-pagination cwp-list-alarm-mute-rules-pagination
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: monitoring|DescribeAlarms|2xx->2xx|$.MetricAlarms[*]
Issue-Key: monitoring|ListAlarmMuteRules|2xx->2xx|$.AlarmMuteRuleSummaries[*]
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 1de6b5de5af2315fb6b30878f96aba218db6c46c

# CloudWatch paginated listings restart at page one for a continuation token they cannot place

> _Note: this issue was identified against the code base at commit `1de6b5de5af2315fb6b30878f96aba218db6c46c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeAlarms

## Description
2 causes, one shared fault: a listing of this service that is handed a continuation token it cannot place a cursor for reads the member as ABSENT and serves the FIRST page of the selection, so a walk that should have ended with an empty page instead gets the whole listing again. Both listings go through the one shared cursor rule (`crate::state::ResumedAt::of`), which is why they fail the same way.

Cause 1 of 2: DescribeAlarms continued past the end of a prefix walk. AWS: Smithy (cloudwatch 2010-08-01) marks DescribeAlarms @paginated(inputToken NextToken, outputToken NextToken, pageSize MaxRecords) and declares InvalidNextToken as its only error; a walk carried to or past the last alarm of the selection answers 200 with an EMPTY page — MetricAlarms (and CompositeAlarms/LogAlarms) present and empty, and no NextToken, which is what terminates the walk. Emulator: 200, but the page carries the alarms the earlier pages already served — in the recorded run both prefix-matching alarms come back again, with the same AlarmArn/StateValue the first page reported. The handler documents this as policy: a token it can place no cursor of its own in 'is IGNORED: the member is read exactly as an absent one and the first page of the selection the request's other members describe is served' (src/ops/describe_alarms.rs:245-253). Why: a client paging alarms either double-counts them or never terminates — every continuation returns a full page and a fresh token, so a standard paginator loops forever, and an inventory built from the walk reports each alarm several times. A token that really is foreign (minted elsewhere, or from a previous run) is also silently served page one where AWS answers InvalidNextToken, so a client never learns its cursor was lost. Open issue 20261029T203422Z-monitoring-cloudwatch-alarm-writes-and-pagination-skip-validation-or.md records an EARLIER form of this same step as its cause 6 (then a 400 on the continuation token); its replay key is bound to that 2xx->4xx divergence and the step now diverges as a 200 carrying extra items, so that issue does not cover this. Fix: the shared continuation-cursor placement in the CloudWatch crate's page-token state (`ResumedAt::of` / `ResumedAt::page_of`) and this read's use of it — an exhausted walk must resolve to the empty remainder with no token, and an unplaceable token must earn InvalidNextToken rather than restarting the enumeration. Traces: cwp-describe-alarms-prefix-pagination#task#7.

Cause 2 of 2: ListAlarmMuteRules continued past the end of a mute-rule walk. AWS: Smithy marks ListAlarmMuteRules @paginated(inputToken NextToken, outputToken NextToken, items AlarmMuteRuleSummaries, pageSize MaxRecords) with errors InvalidNextToken and ResourceNotFoundException; 'The token to use when requesting the next set of results. If this field is absent, there are no more results to retrieve.' — so the exhausted page is an empty AlarmMuteRuleSummaries with no token. Emulator: 200 with the mute rules the walk already served listed again (both rules of the Region, with their ARNs, Status and MuteType). Same documented policy, same shared helper (src/ops/list_alarm_mute_rules.rs:182-188 and :268-272). Why: identical to cause 1 for mute rules — duplicated summaries and a walk that does not terminate, which matters more here because a mute rule suppresses alarm actions and a double-counted listing misreports what is muted. Fix: the same shared cursor placement; this listing already cuts and orders its page correctly, so only the resolution of an inbound token changes. Traces: cwp-list-alarm-mute-rules-pagination#task#9.

## Evidence
Replay (simparity-wire-aws-v1), 2 clusters, both status 200 -> 200 with items present where the page was expected empty.
1. DescribeAlarms, cwp-describe-alarms-prefix-pagination#task#7: $.MetricAlarms[0] and $.MetricAlarms[1] 'extra' (expected None) — the response repeats both prefix-matching alarms ('...-a' and '...-b', each with AlarmArn, StateValue INSUFFICIENT_DATA, Period 60, EvaluationPeriods 1, ComparisonOperator GreaterThanThreshold) on a page that AWS answers empty. The alarm names, ARNs and timestamps in the payload are this run's; the requirement is that the page carry NO alarm.
2. ListAlarmMuteRules, cwp-list-alarm-mute-rules-pagination#task#9: $.AlarmMuteRuleSummaries[0] and [1] 'extra' (expected None) — both mute rules of the Region are listed again (AlarmMuteRuleArn, Status SCHEDULED, MuteType, LastUpdatedTimestamp) where AWS answers an empty list with no token.
Both handlers state the ignore-and-restart policy in source: describe_alarms.rs:245-253 and list_alarm_mute_rules.rs:182-188, each delegating to crate::state::ResumedAt::of.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the simparity-wire-aws-v1 corpus.
2. Create two alarms sharing a name prefix, then walk DescribeAlarms with that AlarmNamePrefix and MaxRecords until the walk is exhausted, passing each NextToken back (cwp-describe-alarms-prefix-pagination#task#7). Observe 200 with both alarms listed again instead of an empty MetricAlarms.
3. Create two alarm mute rules in one Region, walk ListAlarmMuteRules with MaxRecords until exhausted, passing each NextToken back (cwp-list-alarm-mute-rules-pagination#task#9). Observe 200 with both summaries listed again instead of an empty AlarmMuteRuleSummaries with no token.
4. Repeat either walk with a NextToken this service never issued and observe the first page is served rather than InvalidNextToken.
