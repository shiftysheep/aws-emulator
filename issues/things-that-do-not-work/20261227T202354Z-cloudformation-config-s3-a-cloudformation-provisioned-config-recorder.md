Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__config__s3.deploy-config-delivery-channel-by-cloudformation-delivers-a-snapshot-containing-the-recorded-item
Issue-Key: cloudformation__config__s3.deploy-config-delivery-channel-by-cloudformation-delivers-a-snapshot-containing-the-recorded-item|_await_history_items#24|TimeoutError|raise TimeoutError(f"{description}: the run budget ended first; not graded")
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.configservice#StarlingDoveService com.amazonaws.s3#AmazonS3
Issue-Commit: 488afa3e40fa1cf31c2517e7cda7aaf4f63652b9

# cloudformation__config__s3: a CloudFormation-provisioned Config recorder + delivery channel never produces a configuration item, so the snapshot-delivery scenario never reaches DeliverConfigSnapshot

> _Note: this issue was identified against the code base at commit `488afa3e40fa1cf31c2517e7cda7aaf4f63652b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceConfigHistory

## Description
1 net-new root cause in this service combination (cloudformation__config__s3). ONE CAUSE must be closed before submitting.

Cause 1 of 1: with a CloudFormation-deployed delivery bucket/bucket policy/recorder role, a PutConfigurationRecorder + PutDeliveryChannel + StartConfigurationRecorder sequence that reports the recorder running never produces a ConfigurationItem for an S3 bucket created afterwards, so GetResourceConfigHistory stays empty until the run budget ends and the scenario never gets to DeliverConfigSnapshot / DescribeDeliveryChannelStatus / the snapshot object in the bucket.
AWS: Smithy (com.amazonaws.configservice#StarlingDoveService) — GetResourceConfigHistory(resourceType, resourceId required) returns configurationItems and models only InvalidLimitException / InvalidNextTokenException / InvalidTimeRangeException / NoAvailableConfigurationRecorderException / ResourceNotDiscoveredException / ValidationException; there is no modelled outcome for "the resource is recorded but has no item", i.e. a resource created while an allSupported recorder is running must eventually be returned with at least one ConfigurationItem whose arn ends in the resource id. DeliverConfigSnapshot(deliveryChannelName required) returns configSnapshotId and models only NoAvailableConfigurationRecorderException / NoRunningConfigurationRecorderException / NoSuchDeliveryChannelException, so with a running recorder and an existing channel it must succeed and the delivery must reach configSnapshotDeliveryInfo.lastStatus = SUCCESS with a gzipped object under AWSLogs/<account>/Config/<region>/ keyed by the returned snapshot id. The rest is recorded behavior only: the recording shows the configuration item appearing within the check's wait and the snapshot containing the created bucket among its configurationItems.
Emulator: the stack itself now reaches CREATE_COMPLETE and the recorder/channel calls are accepted, but GetResourceConfigHistory for the newly created bucket answers an empty configurationItems list forever. The check aborts with `TimeoutError: a configuration item for bucket '<bucket-name>': the run budget ended first; not graded` raised from its _await_history_items helper. Nothing is refused — the read succeeds and is simply empty, so DeliverConfigSnapshot and the snapshot-content assertions are never exercised.
Why: a client that stands up Config delivery infrastructure through CloudFormation and then waits for its resources to be recorded waits forever, and can never distinguish "nothing in this account" from "recording is not implemented", because the read is a success with an empty list rather than an error. No snapshot is ever produced to S3, so any consumer of the delivery bucket sees nothing.
Fix: the Config service's recorder/discovery pipeline (what StartConfigurationRecorder arms must enumerate the emulator's other services' resources and write a ConfigurationItem per resource and per subsequent change), plus the state the GetResourceConfigHistory handler reads and the delivery-channel snapshot writer that DeliverConfigSnapshot drives.
Related open issue, named for overlap but NOT relied on as cover: 20261227T121157Z-cloudformation-config-s3-three-config-delivery-evaluation-checks.md lists this check id, but its recorded key for it is a DescribeStacks ValidationError ("Stack with id <name> does not exist") — that symptom no longer reproduces; the stack deploys and the check now dies waiting for a configuration item, which that issue's keys do not carry (the replay report marks this check neither 'ALREADY FILED' nor 'OWNED by').
Traces: cloudformation__config__s3.deploy-config-delivery-channel-by-cloudformation-delivers-a-snapshot-containing-the-recorded-item.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator serving, bootstrap_signal false; 197/237 checks passed, 29 mismatched, 11 errored). The check id below is listed under '### cloudformation__config__s3' in the failing list and is marked neither 'ALREADY FILED' nor 'OWNED by'.

[error] cloudformation__config__s3.deploy-config-delivery-channel-by-cloudformation-delivers-a-snapshot-containing-the-recorded-item:
  File "check_cloudformation__config__s3_deploy_config_delivery_channel_by_cloudformation_delivers_a_snapshot_containing_the_recorded_item.py", line 498, in run -> items = _await_history_items(...)
  File same, line 341, in _await_history_items -> raise TimeoutError(f"{description}: the run budget ended first; not graded")
  TimeoutError: a configuration item for bucket 'sim2real-behav-cfg-observed-788fa8d89984': the run budget ended first; not graded
  (the bucket name is a per-run generated value; the requirement is that SOME configuration item for the created bucket appears)

  expected: after CreateStack reaches CREATE_COMPLETE, PutConfigurationRecorder(role from the stack) + PutDeliveryChannel(stack bucket) + StartConfigurationRecorder, a bucket created afterwards yields at least one ConfigurationItem from GetResourceConfigHistory(resourceType='AWS::S3::Bucket', resourceId=<bucket>) whose arn ends in the bucket name; then DeliverConfigSnapshot(deliveryChannelName=<channel>) returns a configSnapshotId, DescribeDeliveryChannelStatus reports configSnapshotDeliveryInfo.lastStatus == 'SUCCESS', and a gzipped object keyed by that snapshot id under AWSLogs/<account>/Config/<region>/ lists the bucket among its configurationItems.
  actual:   GetResourceConfigHistory keeps answering with an empty configurationItems list; the check never reaches DeliverConfigSnapshot.

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; replay simparity-behavioral-aws-v1 and re-replay the check id in trace_ids.
2. CreateStack with a template holding an AWS::S3::Bucket, an AWS::S3::BucketPolicy granting config.amazonaws.com s3:GetBucketAcl/s3:ListBucket/s3:PutObject, and an AWS::IAM::Role for the recorder; wait for CREATE_COMPLETE and read BucketName/RoleArn from the Outputs.
3. `config put-configuration-recorder` (allSupported, roleARN = the stack role), `config put-delivery-channel --delivery-channel name=<channel>,s3BucketName=<stack bucket>`, `config start-configuration-recorder`.
4. Create an S3 bucket, then poll `config get-resource-config-history --resource-type AWS::S3::Bucket --resource-id <bucket>` — configurationItems is empty indefinitely, with no error.
5. The subsequent legs are never reached: `config deliver-config-snapshot --delivery-channel-name <channel>` and `config describe-delivery-channel-status` should reach configSnapshotDeliveryInfo.lastStatus SUCCESS and write a gzipped snapshot object under AWSLogs/<account>/Config/<region>/ that contains the created bucket.
