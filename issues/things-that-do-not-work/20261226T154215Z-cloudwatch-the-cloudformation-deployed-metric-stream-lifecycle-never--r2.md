Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle
Issue-Shape-Id: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Key: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle|_drain#6|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Commit: f2daa9206387f5d1426ee3fe21060bbb4a3d6432

# cloudwatch: the CloudFormation-deployed metric-stream lifecycle never settles — the exclude/include MetricStream deploy, read-back and stop/drain walk reaches no verdict

> _Note: this issue was identified against the code base at commit `f2daa9206387f5d1426ee3fe21060bbb4a3d6432`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetMetricStream

## Description
Cause 1 of 1: the end-to-end AWS::CloudWatch::MetricStream lifecycle never completes. Failing check: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle (verdict: mismatch, "Check timed out after 60.0s").

AWS: Smithy (com.amazonaws.cloudwatch) — GetMetricStream answers Arn/Name/IncludeFilters/ExcludeFilters/FirehoseArn/RoleArn/State/CreationDate/LastUpdateDate/OutputFormat, with State a MetricStreamState ('running' after creation, 'stopped' after StopMetricStreams); a stream that carries ExcludeFilters carries no IncludeFilters and vice versa; ListMetricStreams returns an Entries list of the account's streams; StopMetricStreams(Names) answers an empty 200 body; GetMetricStream for an absent stream answers ResourceNotFoundException (404). After the stack is deleted the streams are gone and DescribeStackResources answers ValidationError "Stack with id <stack-name> does not exist" (fixed text, with the stack name taken from the request). The settling of a stack and the drain of the Firehose bucket are recorded behavior only.

Emulator: the whole walk — deploy the two streams via CloudFormation, GetMetricStream on each, ListMetricStreams + GetMetricStream to derive the exclude stream, StopMetricStreams, drain the bucket, delete the stack — never reaches any assertion: the check is killed by its budget with no response recorded, so nothing in the sequence settles. Hypothesis: one of the polled steps never progresses (the stack never reaches CREATE_COMPLETE, a stream's State never reads 'running'/'stopped', or the stack delete never reaches DELETE_COMPLETE), so the harness blocks rather than failing an assertion. Every other check in this service's lifecycle group completes inside the same budget.

Why: a client that provisions metric streams through CloudFormation and then drives them through the API cannot complete the lifecycle at all — it blocks on a resource that never settles instead of reading back its filters, stopping the streams, or seeing them removed with the stack. Nothing downstream (stream state, filter read-back, deleted-stream ResourceNotFoundException) can be observed.

Fix: the metric-stream lifecycle in the cloudwatch service — the state behind PutMetricStream/GetMetricStream/ListMetricStreams/StopMetricStreams and the CloudFormation AWS::CloudWatch::MetricStream resource handler that creates and deletes it, including whatever step currently never reaches its settled condition.

Traces: cloudwatch.mstrx-e2e-find-metric-streams-excluding-namespace-lifecycle.

## Evidence
Expected (AWS): after the stack deploys, GetMetricStream(Name=<exclude stream>) reports ExcludeFilters [{Namespace: 'AWS/EC2', MetricNames: [CPUUtilization, NetworkIn, NetworkOut, DiskReadBytes, DiskWriteBytes]}] in template order, FirehoseArn equal to the stack's delivery stream, and State 'running'; the include stream reports only IncludeFilters [{Namespace: 'AWS/EC2'}, {Namespace: 'AWS/Lambda'}] with no ExcludeFilters; StopMetricStreams leaves both at State 'stopped'; after stack delete, GetMetricStream answers ResourceNotFoundException and DescribeStackResources answers ValidationError 'Stack with id <stack> does not exist'.

Actual (emulator): no step of the walk returns a verdict — the check is terminated by its time budget ("Check timed out after 60.0s") with no assertion reached, i.e. the lifecycle blocks on a resource that never settles. (The 60 s figure is the harness budget, not a requirement; the requirement is that each of these calls settles.)

## Steps to Reproduce
1. Deploy a CloudFormation stack containing two AWS::CloudWatch::MetricStream resources — one with an ExcludeFilter for namespace AWS/EC2 listing five metric names, one with two IncludeFilters (AWS/EC2, AWS/Lambda) — plus the Firehose delivery stream, S3 bucket and IAM role they need.
2. Wait for the stack to reach CREATE_COMPLETE, then call GetMetricStream on each stream name and ListMetricStreams.
3. Call StopMetricStreams on both names and re-read State.
4. Delete the stack and call GetMetricStream on the exclude stream and DescribeStackResources on the deleted stack.
Observed: the sequence never settles; the check is killed by its budget before any assertion is evaluated.
