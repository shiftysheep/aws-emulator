Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__route53.update-health-check-naming-a-missing-alarm-rejected cloudwatch__route53.update-health-check-with-same-alarm-refreshes-alarm-settings
Issue-Key: cloudwatch__route53.update-health-check-naming-a-missing-alarm-rejected|_refusal#11|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: cloudwatch__route53.update-health-check-with-same-alarm-refreshes-alarm-settings|run#18|AssertionError|assert got == first, f"after the alarm changed the health check reads {got!r}, expected {first!r}"
Issue-Finder-Service: com.amazonaws.route53#AWSDnsV20130401
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.route53#AWSDnsV20130401
Issue-Commit: 8e81846a28a05691222aa1525cff8231fe278632

# cloudwatch__route53: 2 net-new causes — UpdateHealthCheck accepts a CloudWatch alarm that does not exist, and the health check's copied alarm settings follow the live alarm

> _Note: this issue was identified against the code base at commit `8e81846a28a05691222aa1525cff8231fe278632`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateHealthCheck

## Description
Two net-new root causes under the cloudwatch__route53 heading. Each cause is numbered with its own failing check ids; both must be closed before submitting.

Cause 1 of 2: UpdateHealthCheck naming a CloudWatch alarm that does not exist is accepted.
AWS: UpdateHealthCheck resolves AlarmIdentifier against CloudWatch; naming an alarm that does not exist in that Region is refused, the health check's HealthCheckVersion and its copied alarm settings are left exactly as they were, and naming the real alarm succeeds (bumping the version and copying the alarm's settings).
Emulator: the call succeeds with 200 and returns a HealthCheck whose HealthCheckConfig.AlarmIdentifier names the nonexistent alarm ({'Region': 'us-west-2', 'Name': 'sim2real-xsvc-hcnone-<id>'}) with HealthCheckVersion bumped to 2 and InsufficientDataHealthStatus defaulted — a health check bound to an alarm that is not there.
Why: the health check silently monitors nothing; failover driven by it can never flip, and the caller gets a success for a configuration AWS rejects, so a typo in an alarm name becomes a silent outage instead of a 400.
Fix: the UpdateHealthCheck handler's validation of AlarmIdentifier — the alarm must be resolved in the named Region before any state change.
Traces: cloudwatch__route53.update-health-check-naming-a-missing-alarm-rejected.

Cause 2 of 2: a CLOUDWATCH_METRIC health check's CloudWatchAlarmConfiguration tracks the live alarm instead of the snapshot it copied.
AWS: per the health-checks-updating-cloudwatch-alarm-settings documentation, a health check copies its alarm's ComparisonOperator, Threshold, EvaluationPeriods, Period, Statistic, MetricName and Namespace when the alarm is named, and KEEPS that copy when the alarm is retuned; only an UpdateHealthCheck naming the alarm again copies CloudWatch's current threshold, periods and operator.
Emulator: after the alarm alone is changed, GetHealthCheck already reports the alarm's new settings — (25.0, 2, 'GreaterThanOrEqualToThreshold', 60, 'Average', 'Sim2Real/AlarmBackedHealth', 'QueueBacklog') where the copied (10.0, 1, 'GreaterThanThreshold', 60, 'Average', 'Sim2Real/AlarmBackedHealth', 'QueueBacklog') is due.
Why: the snapshot is what makes health-check behaviour stable while an alarm is being edited; a client reading the health check cannot tell what the check is actually evaluating, and the re-copy semantics of UpdateHealthCheck are unobservable. The same defect is reported for the route53 heading as cause 9 of the route53 record-protection/health-check bundle (route53.update-health-check-with-its-current-alarm-picks-up-changed-alarm-settings); fixing the shared state closes both.
Fix: the health-check state — the alarm configuration must be stored as a snapshot on the health check and refreshed only in the UpdateHealthCheck path, never read through to the alarm.
Traces: cloudwatch__route53.update-health-check-with-same-alarm-refreshes-alarm-settings.

## Evidence
Behavioral suite simparity-behavioral-aws-v1 replayed against the emulator built from this checkout (242/352 passed, bootstrap_signal=false). Heading cloudwatch__route53: 0/2 passed, both failing checks net-new (no ALREADY FILED / OWNED marker).

Cause 1 — "AssertionError: expected a refusal, but the call succeeded: {'ResponseMetadata': {'HTTPStatusCode': 200, 'HTTPHeaders': {'content-type': 'text/xml', 'content-length': '587'...}}, 'HealthCheck': {'Id': '4789b504-...', 'CallerReference': 'sim2real-xsvc-hcmiss-<id>', 'HealthCheckConfig': {'Type': 'CLOUDWATCH_METRIC', 'Inverted': False, 'Disabled': False, 'AlarmIdentifier': {'Region': 'us-west-2', 'Name': 'sim2real-xsvc-hcnone-<id>'}, 'InsufficientDataHealthStatus': 'Healthy'}, 'HealthCheckVersion': 2}}" — the alarm named was never created.
Cause 2 — "AssertionError: after the alarm changed the health check reads (25.0, 2, 'GreaterThanOrEqualToThreshold', 60, 'Average', 'Sim2Real/AlarmBackedHealth', 'QueueBacklog'), expected (10.0, 1, 'GreaterThanThreshold', 60, 'Average', 'Sim2Real/AlarmBackedHealth', 'QueueBacklog')" — the tuple is (Threshold, EvaluationPeriods, ComparisonOperator, Period, Statistic, Namespace, MetricName) read from GetHealthCheck's CloudWatchAlarmConfiguration.

## Steps to Reproduce
1. git clone the project repository and boot the emulator built from that checkout.
2. Replay behavioral suite simparity-behavioral-aws-v1 and look under '### cloudwatch__route53'.
3. Cause 1: create a CloudWatch alarm and a CLOUDWATCH_METRIC health check on it, then call UpdateHealthCheck with AlarmIdentifier naming an alarm that does not exist — it must be refused and leave HealthCheckVersion and CloudWatchAlarmConfiguration unchanged; naming the real alarm must succeed.
4. Cause 2: with the health check bound to the alarm, change the alarm's Threshold, EvaluationPeriods and ComparisonOperator in CloudWatch and call GetHealthCheck — CloudWatchAlarmConfiguration must still report the values copied earlier; only UpdateHealthCheck naming the same alarm again may pick up the new ones (with a new HealthCheckVersion).
