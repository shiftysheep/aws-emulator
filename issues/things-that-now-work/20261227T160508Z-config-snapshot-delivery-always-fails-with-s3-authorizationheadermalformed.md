Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: config.deliver-config-snapshot config.delivery-channel-snapshot-frequency-bounds-the-next-delivery-time config.delivery-channel-bucket-policy-statement-required config.deploy-configuration-recorder-cloudformation-actually-records
Issue-Shape-Id: com.amazonaws.configservice#StarlingDoveService
Issue-Key: config.deliver-config-snapshot|run#19|AssertionError|assert info.get("lastStatus") == "SUCCESS", info
Issue-Key: config.delivery-channel-snapshot-frequency-bounds-the-next-delivery-time|_deliver_and_settle#12|AssertionError|assert info.get("lastStatus") == "SUCCESS", (
Issue-Key: config.delivery-channel-bucket-policy-statement-required|_poll_until#25|Timeout|time.sleep(interval_s)
Issue-Key: config.deploy-configuration-recorder-cloudformation-actually-records|_poll_recorder_exists#10|AssertionError|raise AssertionError(f"stack {stack_name} failed before recorder appeared: {failure}")
Issue-Finder-Service: com.amazonaws.configservice#StarlingDoveService
Issue-Trace-Services: com.amazonaws.configservice#StarlingDoveService
Issue-Commit: 3f8859bc68d1cba372f8f31cedb5d9c8566159d7

# config: snapshot delivery always fails with S3 AuthorizationHeaderMalformed, PutDeliveryChannel never refuses an insufficient bucket policy, and a CloudFormation-provisioned Config bucket cannot be created (3 causes)

> _Note: this issue was identified against the code base at commit `3f8859bc68d1cba372f8f31cedb5d9c8566159d7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DeliverConfigSnapshot

## Description
THREE net-new root causes in the AWS Config (StarlingDoveService) emulator, each grounded in a failing behavioral check of simparity-behavioral-aws-v1 that is marked neither 'ALREADY FILED' nor 'OWNED by'. THREE CAUSES must be closed before submitting.

Cause 1 of 3: every configuration-snapshot delivery fails — DescribeDeliveryChannelStatus reports configSnapshotDeliveryInfo.lastStatus FAILURE with the S3 error AuthorizationHeaderMalformed, because Config's internal write to the delivery bucket is signed/addressed for a region the emulator's S3 does not accept.
AWS: Smithy — DeliverConfigSnapshot(deliveryChannelName required) returns configSnapshotId and models only NoAvailableConfigurationRecorder / NoRunningConfigurationRecorder / NoSuchDeliveryChannel; DescribeDeliveryChannelStatus returns DeliveryChannelStatus.configSnapshotDeliveryInfo whose lastStatus is a DeliveryStatus (documented valid values Success | Failure) with lastErrorCode/lastErrorMessage/lastSuccessfulTime/nextDeliveryTime. Recorded behavior: with a running recorder and a bucket carrying the documented Config delivery policy, DeliverConfigSnapshot is accepted and the snapshot leg settles lastStatus SUCCESS with lastSuccessfulTime set and no lastErrorCode/lastErrorMessage.
Emulator: the leg settles FAILURE. config.deliver-config-snapshot fails on `assert info.get("lastStatus") == "SUCCESS"` with {'lastStatus': 'FAILURE', 'lastErrorCode': 'AuthorizationHeaderMalformed', 'lastErrorMessage': "The authorization header is malformed; the region '<request region>' is wrong; expecting 'us-east-1'", ...}, and config.delivery-channel-snapshot-frequency-bounds-the-next-delivery-time fails identically on its One_Hour leg. The error text is AWS S3's AuthorizationHeaderMalformed wording — fixed text 'The authorization header is malformed; the region ' + the signed region + ' is wrong; expecting ' + the region S3 expects — i.e. the emulator's own S3 refused Config's PutObject because the delivery is signed for the caller's region while that S3 only accepts us-east-1. The same S3 refusal is filed for other service combinations in open issues 20261227T121157Z-cloudformation-ivs-s3-both-ivs-recording-configuration-stacks.md and 20261227T092519Z-cloudformation-wafv2-a-stack-carrying-an-aws-s3.md — named for overlap, NOT relied on as cover, since neither carries these check ids and neither is in this service.
Why: delivery is the only way Config state leaves the service; a client that polls DescribeDeliveryChannelStatus for SUCCESS before reading the snapshot object from S3 never proceeds, and every downstream consumer (snapshot/history objects, SNS notification) gets nothing. The surfaced error blames the caller's credentials for an internal signing defect.
Fix: the snapshot/history delivery path of the Config service — the internal S3 write must be made in (and signed for) the delivery bucket's region, and lastStatus/lastSuccessfulTime must reflect the real outcome; the companion defect is the emulator's S3 accepting only us-east-1 signatures.
Traces: config.deliver-config-snapshot, config.delivery-channel-snapshot-frequency-bounds-the-next-delivery-time.

Cause 2 of 3: PutDeliveryChannel never refuses a bucket whose policy is missing the s3:GetBucketAcl grant for config.amazonaws.com, so InsufficientDeliveryPolicyException is unreachable.
AWS: Smithy — PutDeliveryChannel models InsufficientDeliveryPolicyException (errorKind client, httpError 400), documented 'Your Amazon S3 bucket policy does not allow Config to write to it.' Recorded behavior: with the complete delivery policy the put is accepted; with exactly the s3:GetBucketAcl statement removed and everything else byte-identical, the same put is refused 400 InsufficientDeliveryPolicyException with the message 'Insufficient delivery policy to s3 bucket: <bucket>, unable to get s3 bucket acl.' — fixed text 'Insufficient delivery policy to s3 bucket: ' + the request's s3BucketName + ', unable to get s3 bucket acl.' — no delivery channel is created, and DescribeDeliveryChannels(DeliveryChannelNames=[name]) then answers NoSuchDeliveryChannelException "Cannot find delivery channel with specified name '<name>'." Restoring the statement makes the identical request succeed again.
Emulator: the refusal never happens — the check's bounded poll 'PutDeliveryChannel refused once s3:GetBucketAcl is gone from the policy' never sees a ClientError (each attempt is accepted and the channel deleted again), so the check is killed at the harness ceiling ('Check timed out after 60.0s') before the code/message assertions. Related open issue, named for overlap but NOT relied on as cover (it does not carry this check id): 20261022T190340Z-config-putconfigrule-and-putdeliverychannel-are-overly-permissive-inconsistent.md.
Why: a client that depends on Config validating the bucket policy up-front gets a channel that looks healthy and then silently delivers nothing; infrastructure tests that assert the InsufficientDeliveryPolicyException guardrail can never observe it.
Fix: the PutDeliveryChannel handler's pre-check in the Config service — it must read the target bucket's policy and refuse with InsufficientDeliveryPolicyException and the message above when the config.amazonaws.com s3:GetBucketAcl (or s3:PutObject) grant is absent, creating no channel.
Traces: config.delivery-channel-bucket-policy-statement-required.

Cause 3 of 3: a CloudFormation stack that provisions a Config recorder together with its delivery bucket cannot be created — the plain AWS::S3::Bucket resource fails, so the stack rolls back before the recorder exists.
AWS: recorded behavior only. A stack declaring an AWS::S3::Bucket (the Config delivery bucket) plus the recorder/channel resources reaches CREATE_COMPLETE, and DescribeConfigurationRecorders then lists the recorder the stack created.
Emulator: the stack rolls back. config.deploy-configuration-recorder-cloudformation-actually-records fails with 'AssertionError: stack sim2real-recorder-stack-<id> failed before recorder appeared: ROLLBACK_IN_PROGRESS: The following resource(s) failed to create: [ConfigBucket].' Hypothesis: the same S3 refusal as Cause 1 — the emulator's S3 rejects a CreateBucket made for a non-us-east-1 region — which is what open issues 20261227T121157Z-cloudformation-ivs-s3-both-ivs-recording-configuration-stacks.md and 20261227T073111Z-cloudformation-ivs-realtime-a-plain-aws-s3-bucket.md describe for other stacks (named for overlap, NOT relied on as cover: neither carries this check id and neither is in this service).
Why: the documented way to stand up AWS Config — one CloudFormation stack with the bucket, the recorder and the channel — cannot be deployed at all, so no client can bring Config up as code.
Fix: the AWS::S3::Bucket provisioning path used by stacks in this emulator (the CreateBucket call the resource provider makes, and the region it targets), so a Config bring-up stack reaches CREATE_COMPLETE and its recorder is listed.
Traces: config.deploy-configuration-recorder-cloudformation-actually-records.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator built from this checkout (emulator serving, bootstrap_signal false; 197/237 checks passed, 29 mismatched, 11 errored). All four check ids are in the failing list under '### config', marked neither 'ALREADY FILED' nor 'OWNED by'.

Cause 1 — [mismatch] config.deliver-config-snapshot:
  File "check_config_deliver_config_snapshot.py", line 390, in run
    assert info.get("lastStatus") == "SUCCESS", info
  AssertionError: {'lastStatus': 'FAILURE', 'lastErrorCode': 'AuthorizationHeaderMalformed', 'lastErrorMessage': "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'", 'lastAttemptTime': ..., 'nextDeliveryTime': ...}
  (the region names and timestamps are this run's values; the requirement is lastStatus SUCCESS with no lastErrorCode)
Cause 1 — [mismatch] config.delivery-channel-snapshot-frequency-bounds-the-next-delivery-time:
  File "...snapshot_frequency_bounds_the_next_delivery_time.py", line 575 -> _deliver_and_settle (line 537)
  AssertionError: the snapshot delivery did not succeed (One_Hour leg): expected lastStatus SUCCESS, got 'FAILURE' / 'AuthorizationHeaderMalformed' "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1'"

Cause 2 — [mismatch] config.delivery-channel-bucket-policy-statement-required: Error: Check timed out after 60.0s. Check shape: create bucket (LocationConstraint=<region>), put_bucket_policy with the full Config delivery policy, poll put_delivery_channel until accepted, assert the channel is described, delete it; put_bucket_policy again with only the s3:GetBucketAcl statement removed; poll put_delivery_channel until it raises (timeout 120 s, 5 s interval) — it never raises, so the assertions `code == "InsufficientDeliveryPolicyException"` (line 9943) and `message == f"Insufficient delivery policy to s3 bucket: {bucket}, unable to get s3 bucket acl."` (9947) and the NoSuchDeliveryChannelException effect-absent assertion (9956) are never reached.

Cause 3 — [mismatch] config.deploy-configuration-recorder-cloudformation-actually-records:
  File "check_config_deploy_configuration_recorder_cloudformation_actually_records.py", line 106, in run -> _poll_recorder_exists (line 293)
  AssertionError: stack sim2real-recorder-stack-a97358224c97 failed before recorder appeared: ROLLBACK_IN_PROGRESS: The following resource(s) failed to create: [ConfigBucket].

## Steps to Reproduce
1. Clone the repo, build and boot the emulator; replay simparity-behavioral-aws-v1 and re-replay the four check ids in trace_ids.
2. Cause 1: create an S3 bucket in the client's region with the documented Config delivery policy; `config put-configuration-recorder` + `config put-delivery-channel --delivery-channel name=<n>,s3BucketName=<bucket>` + `config start-configuration-recorder`; `config deliver-config-snapshot --delivery-channel-name <n>`; then `config describe-delivery-channel-status` — configSnapshotDeliveryInfo.lastStatus is FAILURE with lastErrorCode AuthorizationHeaderMalformed and the S3 region-mismatch message instead of SUCCESS with lastSuccessfulTime.
3. Cause 2: put the full Config delivery policy on the bucket and confirm `config put-delivery-channel` is accepted; delete the channel; re-put the policy with only the s3:GetBucketAcl statement for config.amazonaws.com removed; call `config put-delivery-channel` with the identical body — it is accepted again instead of being refused 400 InsufficientDeliveryPolicyException 'Insufficient delivery policy to s3 bucket: <bucket>, unable to get s3 bucket acl.'
4. Cause 3: `cloudformation create-stack` with a template declaring an AWS::S3::Bucket (logical id ConfigBucket) plus the Config recorder/delivery-channel resources — the stack goes to ROLLBACK because ConfigBucket fails to create, and `config describe-configuration-recorders` never lists the stack's recorder.
