Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: logs__redshift.enable-logging-rejected-while-provisioning-then-cloudwatch-log-group-created
Issue-Key: logs__redshift.enable-logging-rejected-while-provisioning-then-cloudwatch-log-group-created|_code_and_message#13|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.cloudwatchlogs#Logs_20140328
Issue-Trace-Services: com.amazonaws.cloudwatchlogs#Logs_20140328 com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 12bd91930609551ed0126f4bdf353dbd595e6c3c

# redshift: EnableLogging is accepted while the cluster is still provisioning instead of being refused with InvalidClusterState

> _Note: this issue was identified against the code base at commit `12bd91930609551ed0126f4bdf353dbd595e6c3c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
EnableLogging

## Description
Cause 1 of 1: the cluster-state precondition on EnableLogging is not applied.
AWS: EnableLogging against a cluster that is not yet available is refused with the error code `InvalidClusterState`, HTTP 400, and the message `Logging cannot be enabled at this time. Please try again later.` (entirely fixed text), and DescribeLoggingStatus still reports LoggingEnabled=false. Once the cluster reaches available the identical call succeeds and Redshift itself creates the CloudWatch Logs log group for the exported log type.
Emulator: the call made while the cluster is still provisioning answers HTTP 200 with {'LoggingEnabled': True, 'LogDestinationType': 'cloudwatch', 'LogExports': ['connectionlog']}, so logging is turned on in a state AWS refuses and the refusal branch never happens.
Why: a client that handles InvalidClusterState by retrying never sees it, and audit logging is reported as enabled on a cluster that is not yet serving — the subsequent DescribeLoggingStatus and log-group expectations are evaluated against state AWS would not have produced.
Fix: the cluster-state precondition in the EnableLogging handler (reject unless the cluster is available).
Traces: logs__redshift.enable-logging-rejected-while-provisioning-then-cloudwatch-log-group-created.

## Evidence
AssertionError: "expected the call to be refused, but it succeeded: {'LoggingEnabled': True, 'LogDestinationType': 'cloudwatch', 'LogExports': ['connectionlog'], 'ResponseMetadata': {... 'HTTPStatusCode': 200 ...}}" — expected code 'InvalidClusterState' with message 'Logging cannot be enabled at this time. Please try again later.'

## Steps to Reproduce
1. redshift:CreateCluster (single node, e.g. dc2.large) and do NOT wait for it to become available.
2. Immediately call redshift:EnableLogging with LogDestinationType='cloudwatch' and LogExports=['connectionlog'] — it answers 200 with LoggingEnabled True instead of 400 InvalidClusterState.
3. DescribeLoggingStatus then reports LoggingEnabled True where AWS reports false until the cluster is available.
