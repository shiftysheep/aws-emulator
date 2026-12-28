Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.anomaly-band-alarm-cites-band-high-recreates-its-deleted-detector-and-fires-out-of-band cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.anomaly-band-alarm-cites-band-high-recreates-its-deleted-detector-and-fires-out-of-band|run#30|AssertionError|assert "X" not in gone and "Y" not in gone, (
Issue-Key: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle|phase#4|AssertionError|raise AssertionError(f"[phase {i}/{len(self.phases)} {name}] {exc}") from exc
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: 7eb41f2d50c5fac9c1e2886826dea6e49096a683

# cloudwatch: 2 causes — DeleteAnomalyDetector leaves an alarm-referenced detector listed by DescribeAnomalyDetectors, and the metric-stream lifecycle stack rolls back

> _Note: this issue was identified against the code base at commit `7eb41f2d50c5fac9c1e2886826dea6e49096a683`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeleteAnomalyDetector

## Description
Cause 1 of 2: DeleteAnomalyDetector returns 200 for a SingleMetricAnomalyDetector that an ANOMALY_DETECTION_BAND alarm references, but the very next DescribeAnomalyDetectors(Namespace=...) still lists that detector (StateValue PENDING_TRAINING), while the control detector on the second metric — deleted in the same way with no alarm referencing it — is correctly gone.
  AWS: DeleteAnomalyDetector removes the named detector immediately; a DescribeAnomalyDetectors issued right after it no longer lists it. A live alarm that cites the band then re-creates the model separately and asynchronously (about a minute later in real AWS), so there is an observable window in which the detector is absent, and the re-created detector is a new model that starts untrained. Smithy: DeleteAnomalyDetector(SingleMetricAnomalyDetector) -> empty output, errors InvalidParameterValueException/InvalidParameterCombinationException/MissingRequiredParameterException/ResourceNotFoundException; DescribeAnomalyDetectors -> AnomalyDetectors[].{SingleMetricAnomalyDetector, StateValue}. The asynchronous re-creation by a referencing alarm is recorded behavior only.
  Emulator: after a 200 from DeleteAnomalyDetector on metric X, DescribeAnomalyDetectors still returns X with StateValue PENDING_TRAINING (Y is absent) — the alarm-referenced detector is either never removed or re-created inside the same call, so the deletion is never observable.
  Why: a client cannot tell a successful delete from a no-op; any code that deletes a detector and confirms via DescribeAnomalyDetectors, or that deletes and re-puts a detector with a different configuration, reads stale state and can never observe the gap AWS exposes.
  Fix: the DeleteAnomalyDetector handler and the anomaly-detector state it mutates (the delete must take effect before the read path sees it), plus the alarm-driven re-creation, which belongs on the alarm evaluator's own schedule rather than inside the delete call.
  Traces: cloudwatch.anomaly-band-alarm-cites-band-high-recreates-its-deleted-detector-and-fires-out-of-band

Cause 2 of 2: the metric-stream monitoring lifecycle cannot deploy — its CloudFormation stack reaches ROLLBACK_COMPLETE in phase 1 of 4 instead of CREATE_COMPLETE, so no metric stream with an exclude filter is ever created and nothing in the lifecycle (the excluded-metric contract, the drain, the cleanup and the destroy phases) is graded.
  AWS: CreateStack on the monitoring-streams template (a Firehose-backed metric stream with its S3 destination bucket and roles) reaches CREATE_COMPLETE in the caller's own region, and the stream then streams every metric except the declared ExcludeFilters metric names (CPUUtilization, NetworkIn, NetworkOut, DiskReadBytes, DiskWriteBytes). Smithy: GetMetricStream -> {State, ExcludeFilters, FirehoseArn, RoleArn, CreationDate, LastUpdateDate}.
  Emulator: the stack ends ROLLBACK_COMPLETE. Sibling checks in this same run that print their failed resources show the stack's AWS::S3::Bucket as CREATE_FAILED with the S3 refusal 'The authorization header is malformed; the region <caller region> is wrong; expecting <us-east-1>' (HandlerErrorCode: InvalidRequest) on both the create and the rollback delete — the bucket handler's own S3 calls are pinned to a us-east-1 credential scope. The fixed text of that message is "The authorization header is malformed; the region '<signed>' is wrong; expecting '<expected>'"; only the two region names vary, and in AWS it is reachable only on a genuine region mismatch.
  Why: any CloudWatch deployment whose template carries an S3 bucket (every Firehose-backed metric stream) cannot be stood up outside us-east-1, so the metric-stream feature is unreachable from CloudFormation.
  Fix: the AWS::S3::Bucket resource handler's internal S3 client signing region / S3's request-authorization region gate.
  Traces: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle

## Evidence
Cause 1 — Expected (AWS): DescribeAnomalyDetectors issued immediately after the two DeleteAnomalyDetector calls lists neither X nor Y; X reappears (untrained) only after the referencing alarm re-creates it.
Cause 1 — Actual (emulator): AssertionError: DeleteAnomalyDetector returned but DescribeAnomalyDetectors still lists {'X': 'PENDING_TRAINING'} (Y is correctly gone).

Cause 2 — Expected (AWS): the deploy phase reaches CREATE_COMPLETE and the metric stream exists with ExcludeFilters [CPUUtilization, NetworkIn, NetworkOut, DiskReadBytes, DiskWriteBytes].
Cause 2 — Actual (emulator): AssertionError: [phase 1/4 deploy] stack ... reached 'ROLLBACK_COMPLETE', not CREATE_COMPLETE; the bucket resource in sibling stacks of this run fails with 'The authorization header is malformed; the region \'us-west-2\' is wrong; expecting \'us-east-1\' (Service: S3, Status Code: 400 ...)'.

## Steps to Reproduce
Cause 1:
1. PutMetricData a baseline series for two metrics X and Y in one namespace.
2. PutAnomalyDetector(SingleMetricAnomalyDetector={Namespace, MetricName: X, Stat: Maximum}) and the same for Y.
3. PutMetricAlarm with Metrics=[m1 over X, ad1 = ANOMALY_DETECTION_BAND(m1, 2)], ThresholdMetricId=ad1, ComparisonOperator=GreaterThanUpperThreshold.
4. DeleteAnomalyDetector for X and for Y, then immediately DescribeAnomalyDetectors(Namespace=...): X is still listed (PENDING_TRAINING).

Cause 2:
1. In a non-us-east-1 region, CreateStack from the monitoring-streams template (S3 bucket + roles + Firehose delivery stream + AWS::CloudWatch::MetricStream with ExcludeFilters).
2. Poll DescribeStacks: the stack ends ROLLBACK_COMPLETE; DescribeStackEvents names the AWS::S3::Bucket CREATE_FAILED with the S3 AuthorizationHeaderMalformed 'expecting us-east-1' message.
