Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: groundstation__s3.s3-recording-config-create-writes-access-check-object-under-expanded-prefix groundstation__s3.s3-recording-config-bucket-policy-deny-rejected
Issue-Key: groundstation__s3.s3-recording-config-create-writes-access-check-object-under-expanded-prefix|run#29|AssertionError|assert time.monotonic() < deadline, "no access-check object appeared in the bucket"
Issue-Key: groundstation__s3.s3-recording-config-bucket-policy-deny-rejected|run#28|AssertionError|assert _keys(s3, bucket, "open/"), "the control config under open/ wrote no access-check object"
Issue-Finder-Service: com.amazonaws.groundstation#GroundStation
Issue-Trace-Services: com.amazonaws.groundstation#GroundStation com.amazonaws.s3#AmazonS3
Issue-Commit: 1153b5df512c3c95c5b10cc883246fcd85e2148a

# groundstation CreateConfig for s3-recording writes no access-check object into the bucket and ignores a bucket policy denying s3:PutObject on the prefix

> _Note: this issue was identified against the code base at commit `1153b5df512c3c95c5b10cc883246fcd85e2148a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfig

## Description
Cause 1 of 1 — CreateConfig for configType `s3-recording` does not run Ground Station's synchronous S3 access check, so it neither writes the probe object nor refuses a prefix the bucket policy denies. Failing checks: groundstation__s3.s3-recording-config-create-writes-access-check-object-under-expanded-prefix, groundstation__s3.s3-recording-config-bucket-policy-deny-rejected. (Same root cause as the groundstation__iam__s3 issue filed in this run; recorded under a different service heading.)

AWS: Smithy: CreateConfig (POST /config, output ConfigIdResponse) takes S3RecordingConfig{bucketArn required, roleArn required, prefix @length 1..900 @pattern ^([a-zA-Z0-9_\-=/]|\{satellite_id\}|\{config\-name}|\{s3\-config-id}|\{year\}|\{month\}|\{day\}){1,900}$}; modeled error InvalidParameterException (client, httpError 431). The access check is recorded behavior only (documented at https://docs.aws.amazon.com/ground-station/latest/ug/how-it-works.config.html): before accepting the config Ground Station assumes `roleArn` and PUTs one EMPTY (0-byte) object into `bucketArn`'s bucket under the config's prefix, with the prefix's template keys expanded — {year}/{month}/{day} to today's UTC date zero-padded, {config-name} to `test-config-name`, {satellite_id} to `test-satellite-id` — a '/' appended, then the fixed text `test-contact-id_YYYYMMDDThhmmssZ_test-data-Uuid.pcap.groundstation_access_check_` and the epoch SECOND of the create. Only the expanded prefix (from the request) and the epoch second (from the clock) are variable; the rest of the key is fixed text. If the PutObject is denied — including by a bucket policy that Denies the role s3:PutObject on `arn:aws:s3:::<bucket>/<prefix>/*` while the role's own policy allows it — the call is refused with HTTP 431 InvalidParameterException and the wholly fixed message `Unable to create new S3 endpoint config - unable to write to the given bucket. Ensure that Ground Station has s3:PutObject permissions for the given bucket and prefix.`, no object is written under that prefix, and the config does not appear in ListConfigs. Deleting the bucket policy makes the same request succeed.

Emulator: CreateConfig returns 200 with a UUID `configId`, `configType` 's3-recording' and the matching `arn:aws:groundstation:<region>:<account>:config/s3-recording/<configId>`, and GetConfig echoes the stored s3RecordingConfig, but nothing is ever written to the bucket: ListObjectsV2 returns no Contents, so replay fails with `AssertionError: no access-check object appeared in the bucket` and `the control config under open/ wrote no access-check object`. Consequently the bucket-policy Deny path is unreachable: a config whose prefix the bucket policy denies is accepted with 200 instead of 431 InvalidParameterException with the message quoted above.

Why: a client treats CreateConfig as proof that Ground Station can actually write downlinked data to the bucket. Against the emulator a config pointing at a bucket (or prefix) the role may not write is accepted, so the misconfiguration is only discovered at contact time — and tooling that lists or expects the 0-byte access-check marker, or that asserts a denied prefix is rejected, behaves the opposite way it does on AWS.

Fix: the groundstation CreateConfig handler's s3-recording validation path and its cross-service hook into the emulator's S3 state: expand the prefix template, evaluate the role policy AND the bucket policy for s3:PutObject on the expanded prefix, write the 0-byte probe object on success, and on denial return InvalidParameterException (431) with the fixed PutObject message while persisting no config and no object.

Traces: the two groundstation__s3 checks listed above.

## Evidence
Expected (AWS): CreateConfig with prefix 'passes/{config-name}/{year}/{month}/{day}/{satellite_id}' -> 200, and ListObjectsV2(Bucket=<bucket>) returns one 0-byte object keyed 'passes/test-config-name/<YYYY>/<MM>/<DD>/test-satellite-id/test-contact-id_YYYYMMDDThhmmssZ_test-data-Uuid.pcap.groundstation_access_check_<epoch-second-of-the-create>' (HeadObject ContentLength 0). With a bucket policy Denying the role s3:PutObject on arn:aws:s3:::<bucket>/quarantine/*: CreateConfig(prefix='quarantine') -> HTTP 431 InvalidParameterException 'Unable to create new S3 endpoint config - unable to write to the given bucket. Ensure that Ground Station has s3:PutObject permissions for the given bucket and prefix.', nothing under 'quarantine/', and the name absent from ListConfigs; after DeleteBucketPolicy the same request succeeds and writes the probe object under 'quarantine/'.

Actual (emulator): CreateConfig 200 with a well-formed configId/configArn, but ListObjectsV2(Bucket=<bucket>) stays empty for up to the full poll deadline -> 'AssertionError: no access-check object appeared in the bucket'; the control config under 'open/' likewise wrote nothing -> 'the control config under open/ wrote no access-check object'. The bucket-policy-denied prefix is accepted with 200 rather than refused.

## Steps to Reproduce
1. s3:CreateBucket aws-groundstation-<unique>; iam:CreateRole trusting groundstation.amazonaws.com; iam:PutRolePolicy allowing s3:GetBucketLocation on the bucket and s3:PutObject on <bucket>/*.
2. groundstation:CreateConfig(name=<unique>, configData={'s3RecordingConfig': {'bucketArn': 'arn:aws:s3:::<bucket>', 'roleArn': <role>, 'prefix': 'passes/{config-name}/{year}/{month}/{day}/{satellite_id}'}}).
3. s3:ListObjectsV2(Bucket=<bucket>) -> expected exactly one 0-byte key under the expanded prefix ending '.groundstation_access_check_<epoch>'; the emulator returns no Contents.
4. s3:PutBucketPolicy denying Principal {AWS: <role>} s3:PutObject on arn:aws:s3:::<bucket>/quarantine/*, then CreateConfig with prefix 'quarantine' -> expected HTTP 431 InvalidParameterException with the PutObject message; the emulator returns 200 and creates the config.
