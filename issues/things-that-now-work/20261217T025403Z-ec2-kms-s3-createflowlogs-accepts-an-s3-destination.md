Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__kms__s3.flow-log-to-a-bucket-whose-default-kms-key-is-a-key-id-rejected
Issue-Key: ec2__kms__s3.flow-log-to-a-bucket-whose-default-kms-key-is-a-key-id-rejected|run#28|AssertionError|assert refused.get("FlowLogIds", []) == [], (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.kms#TrentService com.amazonaws.s3#AmazonS3
Issue-Commit: 7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e

# ec2__kms__s3: CreateFlowLogs accepts an S3 destination whose default SSE-KMS key is given as a bare key id instead of reporting it undeliverable

> _Note: this issue was identified against the code base at commit `7555e8e8d74db4ce09ac6ebbdc10e94411ce8d0e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFlowLogs

## Description
Cause 1 of 1: a flow log is created into a bucket whose default encryption names its KMS key by key id.
AWS: Smithy (ec2): CreateFlowLogs answers 200 with FlowLogIds for what it accepted and an Unsuccessful list for what it refused, each entry carrying ResourceId and an Error {Code, Message}. When the destination bucket's default SSE-KMS configuration names KMSMasterKeyID as a bare key id (rather than the key ARN), the delivery target cannot be validated and AWS returns an empty FlowLogIds with Unsuccessful = [{ResourceId: <vpc-id>, Error: {Code: '400', Message: 'LogDestination: <bucket> is undeliverable'}}] — the fixed text is 'LogDestination: ' and ' is undeliverable', with <bucket> the destination bucket name and <vpc-id> the resource from the request. DescribeFlowLogs for that VPC then lists nothing. The identical call is accepted once the bucket's default key is given as the key ARN.
Emulator: answers with FlowLogIds = ['fl-00000000000000098'] and an empty Unsuccessful list — the flow log is created and listed for the VPC.
Why: a client that reads Unsuccessful to detect an undeliverable destination gets a flow log it believes is delivering, while AWS would have told it the destination is unusable; the misconfigured bucket is never surfaced.
Fix: the CreateFlowLogs handler's destination validation — resolve the bucket's default SSE-KMS configuration and reject a non-ARN KMSMasterKeyID into the per-resource Unsuccessful list instead of creating the flow log.
Traces: ec2__kms__s3.flow-log-to-a-bucket-whose-default-kms-key-is-a-key-id-rejected

## Evidence
Expected (AWS): CreateFlowLogs -> FlowLogIds [] and Unsuccessful [( <vpc-id>, '400', 'LogDestination: <bucket> is undeliverable')]; DescribeFlowLogs for the VPC lists none.
Actual (emulator): AssertionError: a flow log was created into the key-id bucket: ['fl-00000000000000098'] (FlowLogIds non-empty, Unsuccessful empty).

## Steps to Reproduce
1. Create a bucket and PutBucketEncryption with ApplyServerSideEncryptionByDefault SSEAlgorithm=aws:kms and KMSMasterKeyID set to the bare key id (not the ARN); confirm GetBucketEncryption echoes the bare id.
2. ec2:CreateFlowLogs(ResourceIds=[<vpc-id>], ResourceType='VPC', LogDestinationType='s3', LogDestination=<bucket arn>) -> the emulator returns a FlowLogId; AWS returns an empty FlowLogIds and an Unsuccessful entry with Code '400' and Message 'LogDestination: <bucket> is undeliverable'.
