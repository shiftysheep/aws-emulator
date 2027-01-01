Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: personalize__s3.metric-attribution-destination-in-missing-bucket-rejected
Issue-Key: personalize__s3.metric-attribution-destination-in-missing-bucket-rejected|run#45|AssertionError|assert got == ("InvalidInputException", _NO_BUCKET), (
Issue-Finder-Service: com.amazonaws.personalize#AmazonPersonalize
Issue-Trace-Services: com.amazonaws.personalize#AmazonPersonalize com.amazonaws.s3#AmazonS3
Issue-Commit: 32de6078702d9d41887913797e51926bf98fef8b

# UpdateMetricAttribution refuses an s3DataDestination in a non-existent bucket with emulator-authored wording instead of AWS's "The specified bucket does not exist."

> _Note: this issue was identified against the code base at commit `32de6078702d9d41887913797e51926bf98fef8b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
UpdateMetricAttribution

## Description
Cause 1 of 1: the message Amazon Personalize words a metric-attribution S3 destination in a bucket that does not exist with is wrong.

AWS: UpdateMetricAttribution resolves metricsOutputConfig.s3DataDestination.path against Amazon S3 while the call is served, and a path naming a bucket that does not exist is refused with the operation's modelled InvalidInputException (Smithy: UpdateMetricAttribution errors InvalidInputException, errorKind client, httpError 400; input member metricsOutputConfig targets MetricAttributionOutput). The error message for that class is recorded behavior only — the model does not state it — and the recording shows it as the single fixed sentence "The specified bucket does not exist.": the WHOLE sentence is fixed text and it has NO variable part, it names neither the bucket, the path nor the role. It is a distinct class from the "Insufficient privileges for writing data in S3. ..." sentence that words a destination whose documents withhold the write (that class is already tracked, for CreateMetricAttribution, by the open issue 20261230T191846Z-personalize-s3-metric-attribution-s3-output-a-bucket-whose-policy.md — a DIFFERENT cause, about the accept/refuse decision, which does not cover this message). The refused update must also leave the attribution's stored metricsOutputConfig untouched, and the identical request must be accepted once the bucket exists with a policy admitting personalize.amazonaws.com.

Emulator: the refusal class and status are right (InvalidInputException, HTTP 400), but the sentence is emulator-authored: "The Amazon S3 bucket <bucket> does not exist." — different fixed text AND an extra variable part (the bucket name parsed from the destination path) that AWS's sentence does not carry. The wording is produced by state::metric_attribution::bucket_absent_message, which documents itself as EMULATOR-AUTHORED ("this crate holds no copy of Amazon Personalize's own sentence for the missing bucket ... Replace it with the service's text once a recording shows it"). This sweep's recording supplies that text.

Why: an error message is part of the contract. A client that branches on, logs, or asserts the refusal text — including the retry loops written around the S3/bucket-policy propagation window, which tolerate exactly the missing-bucket and bucket-policy sentences while they settle — does not recognise the emulator's sentence, so it either gives up on a condition AWS says is transient or surfaces a message no AWS console/support flow shows. Code paths keyed on the message diverge even though the code and status match.

Fix: the metric-attribution destination-resolution wording in the Personalize state layer — the bucket-absent sentence returned when the object store answers that the destination's bucket is not held (services/service-com-amazonaws-personalize-amazonpersonalize/src/state/metric_attribution.rs, bucket_absent_message, and the BucketAnswer::Absent arm of the destination check that calls it); the same sentence must be used by CreateMetricAttribution, which resolves the same destination.

Traces: personalize__s3.metric-attribution-destination-in-missing-bucket-rejected.

## Evidence
Check personalize__s3.metric-attribution-destination-in-missing-bucket-rejected, assertion at line 218:
  assert got == ("InvalidInputException", _NO_BUCKET)
with _NO_BUCKET = "The specified bucket does not exist."

Expected (AWS): ("InvalidInputException", "The specified bucket does not exist."), HTTP 400 — whole sentence fixed text, no variable part.
Actual (emulator): AssertionError: a destination in a bucket that does not exist was refused with ('InvalidInputException', 'The Amazon S3 bucket sim2real-xsvc-pzmb-6d51b4f5e98a does not exist.') — the bucket shown is this run's generated name and is NOT part of the requirement; the requirement is the fixed sentence with no name interpolated at all.

Source: services/service-com-amazonaws-personalize-amazonpersonalize/src/state/metric_attribution.rs lines 671-685 — `pub fn bucket_absent_message(bucket: &str) -> String { format!("The Amazon S3 bucket {bucket} does not exist.") }`, whose own doc comment marks the wording EMULATOR-AUTHORED pending a recording.

## Steps to Reproduce
1. Create an S3 bucket A (with a LocationConstraint outside us-east-1) and put a bucket policy on it granting Principal {Service: personalize.amazonaws.com} s3:GetObject/s3:PutObject/s3:ListBucket on arn:aws:s3:::A and arn:aws:s3:::A/*.
2. Pick a second bucket name B and do NOT create it (HeadBucket on B must answer 404).
3. Create an IAM role trusting personalize.amazonaws.com with an inline policy allowing cloudwatch:PutMetricData on * and s3:GetObject/s3:PutObject/s3:ListBucket on both buckets and their objects.
4. Create a dataset group, an Interactions schema and an Interactions dataset; wait for both to be ACTIVE.
5. CreateMetricAttribution(name=..., datasetGroupArn=..., metrics=[{eventType:'click', metricName:'clicks', expression:'SAMPLECOUNT()'}], metricsOutputConfig={roleArn:<role>, s3DataDestination:{path:'s3://A/reports/'}}); wait ACTIVE.
6. UpdateMetricAttribution(metricAttributionArn=..., metricsOutputConfig={roleArn:<role>, s3DataDestination:{path:'s3://B/reports/'}}).
   AWS answers InvalidInputException "The specified bucket does not exist."; the emulator answers InvalidInputException "The Amazon S3 bucket B does not exist.".
7. DescribeMetricAttribution still reads the s3://A/reports/ destination; create B with the same personalize-admitting policy and repeat step 6 — the update is then accepted.
