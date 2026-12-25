Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfig__s3.s3-profile-through-a-role-without-get-bucket-location-rejected
Issue-Key: appconfig__s3.s3-profile-through-a-role-without-get-bucket-location-rejected|run#26|AssertionError|assert refused == ("BadRequestException", _DENIAL.format(**known, **_ids_in(refused[1]))), (
Issue-Finder-Service: com.amazonaws.appconfig#AmazonAppConfig
Issue-Trace-Services: com.amazonaws.appconfig#AmazonAppConfig com.amazonaws.s3#AmazonS3
Issue-Commit: cdbd9ca9281abf719ce2c7cff156083b5a742b08

# appconfig: the relayed S3 GetBucketLocation denial on an S3-backed configuration profile names the wrong AppConfig role session (AppConfigRetrieval instead of AwsAppConfig-ConfigurationRetriever)

> _Note: this issue was identified against the code base at commit `cdbd9ca9281abf719ce2c7cff156083b5a742b08`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConfigurationProfile

## Description
Cause 1 of 1: CreateConfigurationProfile with an `s3://<bucket>/<key>` LocationUri and a RetrievalRoleArn whose role lacks `s3:GetBucketLocation` is correctly refused, but the refusal message names a role session the AppConfig service does not use, so the relayed S3 AccessDenied sentence does not match AWS's.

AWS: Smithy (services/service-com-amazonaws-appconfig-amazonappconfig) models CreateConfigurationProfile with LocationUri (required, @length 1..2048) and RetrievalRoleArn (@length 20..2048, pattern `^((arn):(aws|aws-cn|...):(iam)::\d{12}:role[/].*)$`), and BadRequestException (httpError 400) among its errors. The model does not state the probe AppConfig performs, so the message itself is recorded behavior only: AppConfig validates an S3 source at profile-creation time by assuming RetrievalRoleArn and calling S3 GetBucketLocation, and when the role has no grant for that action it returns 400 BadRequestException whose Message relays S3's own 403 AccessDenied verbatim. The recorded AWS message is, with its FIXED text exactly as given here:

  "An error occurred when calling the S3 GetBucketLocation operation: User: arn:{partition}:sts::{account}:assumed-role/{role}/AwsAppConfig-ConfigurationRetriever is not authorized to perform: s3:GetBucketLocation on resource: \"arn:{partition}:s3:::{bucket}\" because no identity-based policy allows the s3:GetBucketLocation action (Service: Amazon S3; Status Code: 403; Error Code: AccessDenied; Request ID: {rid}; S3 Extended Request ID: {xid}; Proxy: null)"

The VARIABLE parts are {partition} and {account} (from the caller's partition/account), {role} (the role name taken from the request's RetrievalRoleArn), {bucket} (the bucket parsed out of the request's LocationUri), and {rid}/{xid} (the per-run S3 request id and extended request id — these are per-run values and are NOT part of the requirement; the check accepts whatever the emulator emits for them). The session-name segment `AwsAppConfig-ConfigurationRetriever` after the role name is FIXED text: it is the role-session name the AppConfig service itself uses when it assumes a retrieval role, not a per-run value.

Emulator: the code (BadRequestException), the status, and every other segment of the sentence are produced correctly, but the assumed-role ARN is rendered with the session name `AppConfigRetrieval`, i.e. `arn:aws:sts::{account}:assumed-role/{role}/AppConfigRetrieval`, where AWS renders `arn:aws:sts::{account}:assumed-role/{role}/AwsAppConfig-ConfigurationRetriever`. Replay output: the refusal came back as ('BadRequestException', 'An error occurred when calling the S3 GetBucketLocation operation: User: arn:aws:sts::<account>:assumed-role/<role>/AppConfigRetrieval is not authorized to perform: s3:GetBucketLocation on resource: "arn:aws:s3:::<bucket>" because no identity-based policy allows the s3:GetBucketLocation action (Service: Amazon S3; Status Code: 403; Error Code: AccessDenied; Request ID: ...; S3 Extended Request ID: ...; Proxy: null)').

Why: the session-name segment is the only way a client can tell which AppConfig principal was denied. Permission-troubleshooting tooling, IAM policy generators and tests that parse the denied principal out of the message (or that scope a trust/identity policy to the `AwsAppConfig-ConfigurationRetriever` session) read a principal that does not exist in AWS, so the remediation they derive from the emulator does not apply against real AppConfig, and any assertion on the exact refusal sentence fails.

Fix: belongs in the AppConfig CreateConfigurationProfile S3-source validation path — the component that assumes RetrievalRoleArn and composes the relayed S3 denial must use the role-session name `AwsAppConfig-ConfigurationRetriever` when building the assumed-role ARN in the message (and when minting the session it attributes the probe to), rather than `AppConfigRetrieval`.

Traces: appconfig__s3.s3-profile-through-a-role-without-get-bucket-location-rejected (mismatch).

## Evidence
Check: appconfig__s3.s3-profile-through-a-role-without-get-bucket-location-rejected [mismatch]

Assertion that failed (check line 180):
    assert refused == ("BadRequestException", _DENIAL.format(**known, **_ids_in(refused[1])))

Expected (AWS), fixed text with request/account-derived values substituted:
  code:    BadRequestException  (HTTP 400)
  message: An error occurred when calling the S3 GetBucketLocation operation: User: arn:{partition}:sts::{account}:assumed-role/{role}/AwsAppConfig-ConfigurationRetriever is not authorized to perform: s3:GetBucketLocation on resource: "arn:{partition}:s3:::{bucket}" because no identity-based policy allows the s3:GetBucketLocation action (Service: Amazon S3; Status Code: 403; Error Code: AccessDenied; Request ID: {rid}; S3 Extended Request ID: {xid}; Proxy: null)

Actual (emulator):
  code:    BadRequestException  (HTTP 400)  <- correct
  message: An error occurred when calling the S3 GetBucketLocation operation: User: arn:aws:sts::000000000000:assumed-role/sim2real-xsvc-aclocr-507cf9bd9637/AppConfigRetrieval is not authorized to perform: s3:GetBucketLocation on resource: "arn:aws:s3:::sim2real-xsvc-acloc-b1202483a752" because no identity-based policy allows the s3:GetBucketLocation action (Service: Amazon S3; Status Code: 403; Error Code: AccessDenied; Request ID: 00017UDEU8U4POOS; S3 Extended Request ID: bTwOV9isGi4+PpFVR+0/eTNAkJVfLB7T5L/TxVn0C5SZyraqE4e64YGTV6Wt1PEB; Proxy: null)

Sole difference: the role-session segment after the role name.
  expected (fixed text): .../AwsAppConfig-ConfigurationRetriever
  actual:                .../AppConfigRetrieval

The account id, role name, bucket name, request id and extended request id shown above are this run's values filling the template; only the session name is a fixed-text divergence. The check normalises Request ID / S3 Extended Request ID out of the comparison (_ids_in), so those per-run values are not what failed.

## Steps to Reproduce
1. Create an S3 bucket, enable versioning on it, and PUT an object at key `app/feature-gates.json`.
2. Create an IAM role whose trust policy allows `sts:AssumeRole` to the service principal `appconfig.amazonaws.com`, and attach an inline policy granting ONLY `s3:GetObject` and `s3:GetObjectVersion` on `arn:aws:s3:::<bucket>/app/feature-gates.json` — deliberately no `s3:GetBucketLocation`.
3. Create an AppConfig application.
4. Call CreateConfigurationProfile(ApplicationId=<app>, Name='feature-gates', LocationUri='s3://<bucket>/app/feature-gates.json', Type='AWS.Freeform', RetrievalRoleArn=<role arn>).
5. Observe the refusal: code BadRequestException / HTTP 400 (correct), but the relayed S3 denial names the assumed-role session `AppConfigRetrieval` instead of AWS's `AwsAppConfig-ConfigurationRetriever`.
6. Re-run the behavioral check appconfig__s3.s3-profile-through-a-role-without-get-bucket-location-rejected to confirm.
