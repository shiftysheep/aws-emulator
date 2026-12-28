Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config__s3__ssm.config-remediation-execution-without-configuration-rejected-and-resource-untouched
Issue-Key: config__s3__ssm.config-remediation-execution-without-configuration-rejected-and-resource-untouched|_await_history_items#13|TimeoutError|raise TimeoutError(f"{description}: the run budget ended first; not graded")
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService com.amazonaws.s3#AmazonS3 com.amazonaws.ssm#AmazonSSM
Issue-Commit: 2396f6455a10da867f6627dcb8dc4f0da5d4ada9

# config__s3__ssm: AWS Config never produces a configuration item for a recorded S3 bucket, so remediation-without-configuration can never be evaluated

> _Note: this issue was identified against the code base at commit `2396f6455a10da867f6627dcb8dc4f0da5d4ada9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceConfigHistory

## Description
1 net-new root cause in this service, grounded in 1 failing check.

Cause 1 of 1: with a configuration recorder started and recording AWS::S3::Bucket, the emulator never records a configuration item for a bucket that was created, so every wait for one ends at the budget.
AWS: once a configuration recorder is started with a recording group that covers AWS::S3::Bucket, creating a bucket produces a configuration item for resourceType AWS::S3::Bucket and resourceId <bucket-name>; GetResourceConfigHistory (and ListDiscoveredResources / GetResourceConfigHistory's configurationItems) returns it, and a config rule scoped to that resource can then be evaluated and a remediation attempted against it. Recorded behavior only: nothing in the configservice model states how fast an item appears, so the requirement is that one appears at all.
Emulator: no configuration item for the bucket is ever returned; the check ends with 'TimeoutError: a configuration item for bucket <name>: the run budget ended first; not graded', so the behavior under test — that StartRemediationExecution against a rule with no remediation configuration is refused and leaves the resource untouched — is never reached.
Why: a client that waits for its resource to be recorded before evaluating a rule or triggering a remediation waits forever; every Config-driven workflow built on configuration items (rule evaluation, compliance queries, remediation) is unreachable even though StartConfigurationRecorder succeeded.
Fix: the Config configuration-recorder path — the recording of a configuration item when a covered resource is created, and the GetResourceConfigHistory / configuration-item state it is read from.
Traces: config__s3__ssm.config-remediation-execution-without-configuration-rejected-and-resource-untouched

## Evidence
config__s3__ssm.config-remediation-execution-without-configuration-rejected-and-resource-untouched:
  expected: a configuration item for the created bucket appears in the recorder's history, then StartRemediationExecution for a rule with no remediation configuration is refused and the bucket is untouched
  actual:   TimeoutError: a configuration item for bucket 'sim2real-behav-cfg-remed-<id>': the run budget ended first; not graded

## Steps to Reproduce
PutConfigurationRecorder with a recording group covering AWS::S3::Bucket and StartConfigurationRecorder; CreateBucket; then poll GetResourceConfigHistory for resourceType AWS::S3::Bucket and resourceId = that bucket name. No configuration item is ever returned, so the subsequent StartRemediationExecution assertion cannot be made.
