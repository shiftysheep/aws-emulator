Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config.deploy-configuration-recorder-cloudformation-actually-records
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config.deploy-configuration-recorder-cloudformation-actually-records|_poll_resource_history_tagged#28|Timeout|time.sleep(5)
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 488afa3e40fa1cf31c2517e7cda7aaf4f63652b9

# config: a CloudFormation-deployed configuration recorder that reports recording=true records nothing — a tag change on the stack's own S3 bucket never appears in GetResourceConfigHistory

> _Note: this issue was identified against the code base at commit `488afa3e40fa1cf31c2517e7cda7aaf4f63652b9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetResourceConfigHistory

## Description
1 net-new root cause in the AWS Config (StarlingDoveService) emulator. ONE CAUSE must be closed before submitting.

Cause 1 of 1: a configuration recorder deployed through CloudFormation (AWS::Config::ConfigurationRecorder + AWS::Config::DeliveryChannel + bucket/bucket policy/role) comes up and reports recording=true, but never records a real configuration change: after PutBucketTagging adds a marker tag to the stack's own S3 bucket, GetResourceConfigHistory for that bucket never returns a ConfigurationItem carrying the tag, and the check is killed at the harness ceiling.
AWS: Smithy (com.amazonaws.configservice#StarlingDoveService) — GetResourceConfigHistory(resourceType, resourceId required) returns configurationItems and models only InvalidLimitException / InvalidNextTokenException / InvalidTimeRangeException / NoAvailableConfigurationRecorderException / ResourceNotDiscoveredException / ValidationException. There is no modelled outcome for "recorded but no item": once DescribeConfigurationRecorderStatus reports recording=true for an allSupported recorder, a configuration change to a resource in the account must produce a new ConfigurationItem whose resourceId/resourceType match the changed resource and whose tags include the tag that was just written; conversely a resource id that was never discovered is refused ResourceNotDiscoveredException with the message "Resource <resourceId> of resourceType:<resourceType> is unknown or has not been discovered" (fixed text: "Resource ", " of resourceType:", " is unknown or has not been discovered"; the variable parts are the resourceId and resourceType taken from the request). Recorded behavior only for the latency: the recording shows the new item appearing well inside the check's 150 s wait.
Emulator: the check never settles — the replay reports `Check timed out after 60.0s` (verdict mismatch). The recorder, delivery channel and bucket are created and the recorder reports running, the PutBucketTagging succeeds, but the poll of GetResourceConfigHistory for the stack's bucket never yields an item carrying the marker tag (the read succeeds and answers an empty configurationItems list, so nothing is refused and the negative control about ResourceNotDiscoveredException is indistinguishable from the positive case).
Why: a client that provisions Config through CloudFormation and then relies on Config's core promise — that a change to a recorded resource becomes a configuration item it can read back — sees an account in which nothing ever changes and nothing was ever recorded. Because the read is a success with an empty list, drift-detection and change-tracking clients cannot tell "no change yet" from "recording is not implemented", and they hang instead of failing.
Fix: the Config service's recorder pipeline — whatever StartConfigurationRecorder (and the CloudFormation AWS::Config::ConfigurationRecorder resource) arms must subscribe to mutations in the emulator's other services (here S3 PutBucketTagging) and append a ConfigurationItem, with the resource's tags projected onto the item, to the store the GetResourceConfigHistory handler reads.
Related open issue, named for overlap but NOT relied on as cover (it carries neither this check id nor its replay key): 20261227T160508Z-config-the-configuration-recorder-records-nothing-no-configuration.md, which covers the directly-provisioned recorder's history/discovery/aggregation reads; this check drives the CloudFormation-deployed recorder and the tag-change path and the replay report marks it neither 'ALREADY FILED' nor 'OWNED by'.
Traces: config.deploy-configuration-recorder-cloudformation-actually-records.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator serving, bootstrap_signal false; 197/237 checks passed, 29 mismatched, 11 errored). The check id below is listed under '### config' in the failing list and is marked neither 'ALREADY FILED' nor 'OWNED by'.

[mismatch] config.deploy-configuration-recorder-cloudformation-actually-records:
  Error: Check timed out after 60.0s

  Check shape (from the replayed source): CreateStack with AWS::S3::Bucket + AWS::S3::BucketPolicy (config.amazonaws.com GetBucketAcl/ListBucket/PutObject with AWS:SourceAccount conditions) + recorder role + AWS::Config::ConfigurationRecorder + AWS::Config::DeliveryChannel; poll DescribeConfigurationRecorders for the recorder, StartConfigurationRecorder, poll DescribeConfigurationRecorderStatus until recording=true; assert GetResourceConfigHistory on a never-created bucket name is refused ResourceNotDiscoveredException with "Resource <id> of resourceType:AWS::S3::Bucket is unknown or has not been discovered"; PutBucketTagging the stack's own bucket with a sim2real-marker tag; then poll GetResourceConfigHistory(resourceType='AWS::S3::Bucket', resourceId=<stack bucket>) for up to 150 s for an item whose tags['sim2real-marker'] equals the marker.
  expected: the poll returns a ConfigurationItem with resourceId == the stack bucket, resourceType == 'AWS::S3::Bucket' and tags['sim2real-marker'] == the marker written by PutBucketTagging.
  actual:   no configuration item is ever produced; the check is killed at the 60 s harness ceiling with the history read still answering empty.
  (bucket names, role/recorder/channel names and the marker value are per-run generated values, not requirements.)

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; replay simparity-behavioral-aws-v1 and re-replay the check id in trace_ids.
2. With no customer-managed recorder present, CreateStack (Capabilities=CAPABILITY_NAMED_IAM) a template containing an AWS::S3::Bucket, an AWS::S3::BucketPolicy granting config.amazonaws.com s3:GetBucketAcl / s3:ListBucket / s3:PutObject on it, a recorder IAM role, an AWS::Config::ConfigurationRecorder (allSupported) and an AWS::Config::DeliveryChannel naming the bucket.
3. Wait for `config describe-configuration-recorders --configuration-recorder-names <recorder>` to return it, call `config start-configuration-recorder --configuration-recorder-name <recorder>`, and confirm `config describe-configuration-recorder-status` reports recording=true.
4. `aws s3api put-bucket-tagging --bucket <stack bucket> --tagging 'TagSet=[{Key=sim2real-marker,Value=<marker>}]'`.
5. Poll `config get-resource-config-history --resource-type AWS::S3::Bucket --resource-id <stack bucket>` — configurationItems stays empty, so no item carrying the sim2real-marker tag ever appears.
6. For contrast, `config get-resource-config-history --resource-type AWS::S3::Bucket --resource-id <never-created-bucket>` must answer ResourceNotDiscoveredException "Resource <id> of resourceType:AWS::S3::Bucket is unknown or has not been discovered".
