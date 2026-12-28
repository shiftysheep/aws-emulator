Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__config__s3.config-delivery-denied-when-bucket-policy-is-removed cloudformation__config__s3.config-rule-scoped-to-one-resource-id-evaluates-only-that-resource cloudformation__config__s3.config-managed-rule-verdict-flips-to-compliant-after-resource-is-fixed cloudformation__config__s3.deploy-config-delivery-channel-by-cloudformation-delivers-a-snapshot-containing-the-recorded-item
Issue-Key: cloudformation__config__s3.config-delivery-denied-when-bucket-policy-is-removed|_poll_until#28|Timeout|time.sleep(interval_s)
Issue-Key: cloudformation__config__s3.config-rule-scoped-to-one-resource-id-evaluates-only-that-resource|_poll_until#7|Timeout|time.sleep(interval_s)
Issue-Key: cloudformation__config__s3.config-managed-rule-verdict-flips-to-compliant-after-resource-is-fixed|_await_history_items#9|TimeoutError|raise TimeoutError(f"{description}: the run budget ended first; not graded")
Issue-Key: cloudformation__config__s3|DescribeStacks|ValidationError
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.configservice#StarlingDoveService com.amazonaws.s3#AmazonS3
Issue-Commit: 61c973124ff047bf7dd07b9795fe5276b500a665

# cloudformation__config__s3: three Config delivery/evaluation checks never answer within the run budget and a fourth loses its stack mid-scenario (2 causes)

> _Note: this issue was identified against the code base at commit `61c973124ff047bf7dd07b9795fe5276b500a665`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeliverConfigSnapshot

## Description
2 net-new root causes in this service.

Cause 1 of 3 (2 causes total; this is cause 1 of 2): AWS Config never produces a configuration item or an evaluation result, so three checks exhaust the run budget instead of observing a verdict.
AWS: once a recorder and delivery channel are active, Config writes a configuration item for a recorded resource and a managed rule produces a ComplianceByResource verdict (and flips it when the resource is fixed) within the service's normal latency; an S3 delivery whose bucket policy is removed is reported as a failed delivery. Each of these calls answers.
Emulator: config-delivery-denied-when-bucket-policy-is-removed, config-rule-scoped-to-one-resource-id-evaluates-only-that-resource and config-managed-rule-verdict-flips-to-compliant-after-resource-is-fixed never settle — the first two report `Check timed out after 60.0s` and the third raises `TimeoutError: a configuration item for bucket '<bucket>': the run budget ended first; not graded` (recorded behavior only; the replay records that no answer arrived, not a wrong answer).
Why: a client that records a resource and waits for its configuration item or a rule verdict waits forever; nothing in the Config recorder/evaluator loop ever emits.
Fix: the Config recorder's configuration-item emission, the managed-rule evaluation loop and the delivery-channel S3 delivery path.
Traces: cloudformation__config__s3.config-delivery-denied-when-bucket-policy-is-removed, cloudformation__config__s3.config-rule-scoped-to-one-resource-id-evaluates-only-that-resource, cloudformation__config__s3.config-managed-rule-verdict-flips-to-compliant-after-resource-is-fixed

Cause 2 of 2: a stack created earlier in the delivery-channel scenario is no longer known to CloudFormation when the scenario describes it.
AWS: DescribeStacks on a stack the caller created in the same session returns it until it is deleted; it never answers ValidationError "Stack with id <name> does not exist" for a live stack.
Emulator: DescribeStacks answers `ValidationError: Stack with id sim2real-behav-cfg-stack-<id> does not exist` part-way through the scenario, so the snapshot-contains-the-recorded-item assertion is never reached.
Why: a client cannot track a stack it just created — the stack vanishes from the control plane.
Fix: CloudFormation's stack state (the store DescribeStacks reads) and whatever removes an entry without a DeleteStack.
Traces: cloudformation__config__s3.deploy-config-delivery-channel-by-cloudformation-delivers-a-snapshot-containing-the-recorded-item

## Evidence
config-delivery-denied-when-bucket-policy-is-removed:
  expected: the delivery is reported as failed after the bucket policy is removed
  actual:   Error: Check timed out after 60.0s

config-rule-scoped-to-one-resource-id-evaluates-only-that-resource:
  expected: a ComplianceByResource verdict for exactly the scoped resource
  actual:   Error: Check timed out after 60.0s

config-managed-rule-verdict-flips-to-compliant-after-resource-is-fixed:
  expected: a configuration item for the bucket, then a NON_COMPLIANT→COMPLIANT flip
  actual:   TimeoutError: a configuration item for bucket 'sim2real-behav-cfg-vers-02fc836ebcb8': the run budget ended first; not graded

deploy-config-delivery-channel-by-cloudformation-delivers-a-snapshot-containing-the-recorded-item:
  expected: DescribeStacks returns the stack created earlier in the scenario
  actual:   botocore ClientError (ValidationError) on DescribeStacks: Stack with id sim2real-behav-cfg-stack-b15eda30e0c1 does not exist

## Steps to Reproduce
Cause 1: with region us-west-2, PutConfigurationRecorder + PutDeliveryChannel against an S3 bucket, StartConfigurationRecorder, then create an S3 bucket and poll GetResourceConfigHistory / GetComplianceDetailsByConfigRule for it — no configuration item or evaluation result ever appears.
Cause 2: CreateStack the delivery-channel stack, then DescribeStacks(StackName=<name>) later in the same session — it answers ValidationError 'Stack with id <name> does not exist'.
