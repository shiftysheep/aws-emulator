Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: kms__personalize.metric-attribution-s3-output-unknown-kms-key-rejected
Issue-Key: kms__personalize.metric-attribution-s3-output-unknown-kms-key-rejected|run#47|AssertionError|assert head.get("ServerSideEncryption") == "aws:kms", (
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.kms#TrentService com.amazonaws.personalize#AmazonPersonalize
Issue-Commit: edcf8e6c84c95973629e17fa23e50107e6d39f0b

# A metric attribution report written to an s3DataDestination carrying a kmsKeyArn is stored with AES256 instead of SSE-KMS under that key

> _Note: this issue was identified against the code base at commit `edcf8e6c84c95973629e17fa23e50107e6d39f0b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateMetricAttribution

## Description
Cause 1 of 1: Personalize writes the metric-attribution report under the configured S3 path but ignores the destination's kmsKeyArn, so the object is stored with the bucket's default AES256 server-side encryption instead of SSE-KMS under the customer managed key.
AWS: Smithy — MetricAttributionOutput.s3DataDestination targets S3DataConfig, whose kmsKeyArn member is documented as "The Amazon Resource Name (ARN) of the Key Management Service (KMS) key that Amazon Personalize uses to encrypt or decrypt the input and output files" (@pattern "^arn:aws.*:kms:.*:[0-9]{12}:key/"). Accordingly, every object Personalize writes under that destination is encrypted with that key: an S3 HeadObject on the written report answers ServerSideEncryption "aws:kms" and SSEKMSKeyId equal to the key ARN configured on the attribution (https://docs.aws.amazon.com/personalize/latest/dg/granting-personalize-key-access.html). The key ARN is a value from the request's metricsOutputConfig; "aws:kms" is the fixed header value.
Emulator: after UpdateMetricAttribution sets metricsOutputConfig={roleArn, s3DataDestination:{path:'s3://<bucket>/reports/', kmsKeyArn:<CMK ARN>}} and DescribeMetricAttribution reads that config back verbatim, the object the emulator leaves under that prefix heads as ServerSideEncryption 'AES256' with no SSEKMSKeyId — the configured CMK is recorded in the attribution's state but is never used to seal what is written. (The key itself is healthy: DescribeKey reads Enabled, and the key policy and role policy both grant personalize.amazonaws.com and the role kms:GenerateDataKey/kms:Decrypt on it.)
Why: a client that configures a customer managed key on a metric attribution to satisfy an encryption-at-rest requirement is told the destination is KMS-encrypted — the config reads back with the key — while the data is actually written under S3-managed keys. Anything auditing the output (HeadObject SSE headers, S3 Inventory, a bucket policy or SCP requiring s3:x-amz-server-side-encryption=aws:kms, or a CloudTrail trail watching kms:GenerateDataKey on that key) sees no KMS usage at all, and a bucket policy that DENIES non-KMS writes would make the real write fail where the emulator's succeeds.
Fix: the metric-attribution report writer — the component that puts the report object for an attribution's s3DataDestination (the Personalize metric-attribution output/state path) must request SSE-KMS with the destination's kmsKeyArn (going through KMS for the data key under the attribution's role) instead of falling back to the bucket default, and the stored object must report ServerSideEncryption aws:kms with SSEKMSKeyId equal to that key ARN.
Traces: kms__personalize.metric-attribution-s3-output-unknown-kms-key-rejected (fails on the HeadObject of the written report, before the check's later refusal assertions are reached). Related but DIFFERENT open issue: 20261230T191846Z-personalize-s3-metric-attribution-s3-output-a-bucket-whose-policy.md covers the bucket-policy admission decision and the missing AggregatedAttributionMetrics report on a publishAttributionMetricsToS3 import; it says nothing about the encryption of what IS written, so it does not cover this cause.

## Evidence
Sequence: CreateKey (CMK, key policy allowing personalize.amazonaws.com kms:Decrypt/GenerateDataKey/DescribeKey/CreateGrant/ListGrants) -> role trusting personalize.amazonaws.com with s3:PutObject/GetObject/ListBucket on the bucket and kms:Decrypt/GenerateDataKey/DescribeKey/ListGrants on the key -> bucket whose policy admits personalize.amazonaws.com -> CreateMetricAttribution -> UpdateMetricAttribution(metricsOutputConfig={roleArn, s3DataDestination:{path:'s3://<bucket>/reports/', kmsKeyArn:<key ARN>}}).
DescribeMetricAttribution then reads metricsOutputConfig back exactly as sent (asserted and passing), and ListObjectsV2 under 'reports/' returns one object.
  expected (AWS): HeadObject(Bucket=<bucket>, Key=<report key>) -> ServerSideEncryption 'aws:kms' and SSEKMSKeyId == the kmsKeyArn configured on the attribution.
  actual (emulator): ServerSideEncryption 'AES256', no SSEKMSKeyId.
Failing assertion: "'reports/_CHECK' is stored with 'AES256', not aws:kms" (the object key and the bucket name are this run's generated values; the requirement is that whatever object the attribution writes under its path is sealed with the configured key).
Model facts used: smithy_query shape S3DataConfig -> members {path (required), kmsKeyArn @pattern '^arn:aws.*:kms:.*:[0-9]{12}:key/', doc: the KMS key Amazon Personalize uses to encrypt or decrypt the input and output files}; MetricAttributionOutput -> {s3DataDestination: S3DataConfig, roleArn (required)}.

## Steps to Reproduce
1. kms:CreateKey and put a key policy allowing the account root kms:* and Principal {Service: personalize.amazonaws.com} kms:Decrypt/GenerateDataKey/DescribeKey/CreateGrant/ListGrants (Condition aws:SourceAccount = the account).
2. iam:CreateRole trusting personalize.amazonaws.com, with an inline policy allowing cloudwatch:PutMetricData on *, s3:GetObject/PutObject/ListBucket on the bucket and its objects, and kms:Decrypt/GenerateDataKey/DescribeKey/ListGrants on the key ARN.
3. s3:CreateBucket and PutBucketPolicy admitting personalize.amazonaws.com s3:GetObject/PutObject/ListBucket on the bucket and its objects.
4. personalize:CreateDatasetGroup, CreateSchema (Interactions), CreateDataset (Interactions); wait ACTIVE.
5. personalize:CreateMetricAttribution(metrics=[{eventType:'purchase', metricName:'purchases', expression:'SAMPLECOUNT()'}], metricsOutputConfig={roleArn:<role>}); wait ACTIVE.
6. personalize:UpdateMetricAttribution(metricAttributionArn=..., metricsOutputConfig={roleArn:<role>, s3DataDestination:{path:'s3://<bucket>/reports/', kmsKeyArn:<key ARN>}}); wait until DescribeMetricAttribution reads that config back.
7. s3:ListObjectsV2(Bucket=<bucket>, Prefix='reports/') and s3:HeadObject each key: the emulator reports ServerSideEncryption 'AES256' with no SSEKMSKeyId; AWS reports 'aws:kms' with SSEKMSKeyId equal to the configured key ARN.
