Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3.cfn-s3-bucket-name-prefix-change-replaces-the-bucket cloudformation__s3.cfn-s3-bucket-name-prefix-names-the-bucket-but-is-never-read-back cloudformation__s3.deploy-access-point-bucket-account-id-of-thirteen-digits-rejected cloudformation__s3.deploy-access-point-declared-alias-is-ignored-and-the-minted-alias-serves-the-bucket cloudformation__s3.deploy-access-point-getatt-arn-routes-object-writes-and-an-unknown-point-rejected cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration cloudformation__s3.deploy-s3-access-point-declared-network-origin-vpc-is-ignored-and-serves-from-the-internet
Issue-Key: cloudformation__s3.cfn-s3-bucket-name-prefix-change-replaces-the-bucket|_settle#8|AssertionError|assert status == goal, f"stack settled at {status!r}, expected {goal!r}"
Issue-Key: cloudformation__s3.cfn-s3-bucket-name-prefix-names-the-bucket-but-is-never-read-back|run#8|AssertionError|assert stack["StackStatus"] == "CREATE_COMPLETE", (
Issue-Key: cloudformation__s3.deploy-access-point-bucket-account-id-of-thirteen-digits-rejected|run#17|AssertionError|assert failed == ["Point"], f"CREATE_FAILED resources were {failed!r}, expected ['Point']"
Issue-Key: cloudformation__s3.deploy-access-point-declared-alias-is-ignored-and-the-minted-alias-serves-the-bucket|run#23|AssertionError|assert got == _NOT_AN_ALIAS, (
Issue-Key: cloudformation__s3.deploy-access-point-getatt-arn-routes-object-writes-and-an-unknown-point-rejected|run#17|EgressRefused|s3.put_object(Bucket=arn, Key="via-door.txt", Body=body)
Issue-Key: cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control|run#12|EgressRefused|before = s3c.get_access_point(AccountId=ctx.account, Name=point)
Issue-Key: cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration|run#18|EgressRefused|open_ap = s3c.get_access_point(AccountId=ctx.account, Name=open_point)
Issue-Key: cloudformation__s3.deploy-s3-access-point-declared-network-origin-vpc-is-ignored-and-serves-from-the-internet|run#22|EgressRefused|fetched = s3.get_object(Bucket=point_arn, Key="doc/report.txt")["Body"].read()
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: ffc006cb70d9890ca2b728b4fd1e43b307699abb

# cloudformation__s3: 5 causes — AWS::S3::Bucket BucketNamespace/BucketNamePrefix is unsupported, the CREATE_FAILED event names the stack instead of the refused resource, a non-alias is answered NoSuchBucket, and neither the s3control {AccountId}. host nor the access-point virtual host is served

> _Note: this issue was identified against the code base at commit `ffc006cb70d9890ca2b728b4fd1e43b307699abb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
This bundle carries FIVE net-new root causes on the CloudFormation/S3 deploy surface, grounded in eight failing checks that the replay reported neither ALREADY FILED nor OWNED by an open issue. Open issues 20261214T162018Z-cloudformation-s3-cloudformation-aws-s3-bucket-fn-getatt-websiteurl-cannot.md, 20261202T023459Z-cloudformation-s3-3-net-new-causes-a-template.md and 20261109T220008Z-cloudformation-s3-7-net-new-causes-s3express-types.md cover other AWS::S3::Bucket/S3Express causes under the same heading and carry none of the replay keys below; open issues 20261127T121521Z-cloudformation-s3-s3control-s3control-accountid-host-prefix-unserved.md and 20261216T221148Z-cloudformation-s3-s3control-the-modeled-s3control-accountid-host.md describe the same unserved s3control host but are filed under the cloudformation__s3__s3control heading and carry none of these cloudformation__s3 checks, so a fix closing them would leave causes 4 and 5 here unreplayed.

Cause 1 of 5: an AWS::S3::Bucket declared with BucketNamespace/BucketNamePrefix instead of BucketName is refused by S3 and the stack rolls back.
AWS: recorded behavior only (these are CloudFormation resource properties, not Smithy members). AWS::S3::Bucket accepts the write-only pair BucketNamespace: "account-regional" + BucketNamePrefix: <prefix>, and CloudFormation mints the bucket name itself as <prefix>-<accountId>-<region>-an — the prefix from the template, the account id of the owning account and the region of the serving endpoint. Ref on the resource returns that minted name, the bucket answers HeadBucket 200 and serves objects, and because BucketNamePrefix is write-only DetectStackResourceDrift reports StackResourceDriftStatus IN_SYNC with BucketNamePrefix absent from BOTH ExpectedProperties and ActualProperties. Changing the prefix is a replacement update that creates a new bucket under the new minted name.
Emulator: the resource's create is refused by S3 and the stack settles at ROLLBACK_COMPLETE. The recorded CREATE_FAILED reason is: Resource handler returned message: "The specified bucket is not valid. (Service: S3, Status Code: 400, ...)" (HandlerErrorCode: InvalidRequest). The fixed text of that S3 refusal is "The specified bucket is not valid." with HTTP 400; the request id and extended request id in the reason are per-run values. Hypothesis: the AWS::S3::Bucket handler passes the BucketNamePrefix value (or an empty/absent name) straight through as the CreateBucket Bucket name instead of minting <prefix>-<accountId>-<region>-an from the namespace.
Why: a template that names its buckets by prefix — the pattern that avoids global-namespace collisions across accounts and regions — cannot be deployed at all; no bucket is created, no Ref value is produced, and the write-only drift contract cannot be observed.
Failing checks: cloudformation__s3.cfn-s3-bucket-name-prefix-names-the-bucket-but-is-never-read-back, cloudformation__s3.cfn-s3-bucket-name-prefix-change-replaces-the-bucket.
Fix: the AWS::S3::Bucket resource handler in the CloudFormation crate — name minting for BucketNamespace/BucketNamePrefix, and the drift reader that must omit the write-only property from both sides.

Cause 2 of 5: when a resource's create is refused, the CREATE_FAILED stack event is recorded against the stack instead of the failing resource's logical id.
AWS: recorded behavior only. A stack whose single resource is refused ends ROLLBACK_COMPLETE and DescribeStackEvents carries a CREATE_FAILED event whose LogicalResourceId is the RESOURCE's logical id (here "Point") with the service refusal as its ResourceStatusReason. The stack's own events use the stack name as LogicalResourceId but carry CREATE_IN_PROGRESS, then ROLLBACK_IN_PROGRESS with the reason "The following resource(s) failed to create: [<logical ids>].", then ROLLBACK_COMPLETE — never CREATE_FAILED. So the set of LogicalResourceIds with ResourceStatus == CREATE_FAILED is exactly the set of refused resources.
Emulator: the stack does reach ROLLBACK_COMPLETE, but the only CREATE_FAILED event carries the STACK's name as its LogicalResourceId and there is no CREATE_FAILED event for the refused resource at all. The replay observed the CREATE_FAILED LogicalResourceId set as [<stack name>] where it must be ["Point"]; the stack name itself is a per-run value.
Why: every client and tool that locates a deployment failure by scanning DescribeStackEvents for CREATE_FAILED gets the stack back instead of the resource, so it cannot report which resource was refused or why.
Failing check: cloudformation__s3.deploy-access-point-bucket-account-id-of-thirteen-digits-rejected.
Fix: the CloudFormation crate's stack-event recorder on the create-failure/rollback path — emit the per-resource CREATE_FAILED event under the resource's logical id and keep the stack-level event at ROLLBACK_IN_PROGRESS.

Cause 3 of 5: an S3 object call addressed to a string that is not a real access-point alias is answered NoSuchBucket instead of InvalidAccessPointAlias.
AWS: recorded behavior only (S3's error shapes are unmodeled in the Smithy model). Alias is a read-only attribute of AWS::S3::AccessPoint: an Alias declared in the template is ignored and S3 mints its own alias, of the form <access-point-name>-<random>-s3alias. Addressing an S3 object operation with a Bucket value that has the shape of an alias but is not one is refused with HTTP 400, Code "InvalidAccessPointAlias", Message "The specified access point alias is not valid " — that whole sentence, including its trailing space, is fixed text with no variable part.
Emulator: the same call is refused with Code "NoSuchBucket" and Message "The specified bucket does not exist" (HTTP 404), i.e. the alias namespace is not distinguished from the bucket namespace at all.
Why: a client cannot tell a mistyped or stale access-point alias from a missing bucket; retry and provisioning logic keyed on InvalidAccessPointAlias never fires, and the 404-vs-400 difference misclassifies the failure as a not-found rather than a bad request.
Failing check: cloudformation__s3.deploy-access-point-declared-alias-is-ignored-and-the-minted-alias-serves-the-bucket.
Fix: the S3 crate's bucket-name resolution in front of the object handlers — recognise the -s3alias form and refuse an unresolvable one with InvalidAccessPointAlias rather than falling through to NoSuchBucket.

Cause 4 of 5: the modeled s3control {AccountId}. host prefix is not served, so no s3control call can be made at all.
AWS: s3control's operations are bound to the host prefix "{AccountId}." — the SDK sends them to <accountId>.s3-control.<region>.amazonaws.com, and that host answers. Against an emulator the equivalent host is <accountId>.<endpoint>.
Emulator: the endpoint refuses that host outright — "CapabilityNotOffered: the target serves no address for 000000000000.<endpoint>" / "egress refused: '000000000000.<endpoint>' is not the endpoint under test". The account id and endpoint host in that message are per-run values; the defect is that the account-id-prefixed host is not served at all.
Why: every s3control operation is unreachable, so an access point cannot be created, read, listed or tagged directly, and the CloudFormation-created access point cannot be cross-checked against s3control.
Failing checks: cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control, cloudformation__s3.deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration.
Fix: the emulator's host/virtual-host routing for the s3control crate — accept and strip the {AccountId}. prefix on the serving endpoint.

Cause 5 of 5: the S3 access-point virtual host <access-point-name>-<accountId>.<endpoint> is not served, so an access point cannot be addressed by ARN or alias.
AWS: an S3 object call whose Bucket is an access point ARN (arn:aws:s3:<region>:<accountId>:accesspoint/<name>) is sent by the SDK to the access-point host <name>-<accountId>.s3-accesspoint.<region>.amazonaws.com, and that host serves the underlying bucket's objects; a call naming an access point that does not exist is refused NoSuchAccessPoint with "The specified accesspoint does not exist".
Emulator: the endpoint serves no address for the access-point host — "CapabilityNotOffered: the target serves no address for <access-point-name>-<accountId>.<endpoint>". The access-point name, account id and endpoint host are per-run values; the defect is that the <name>-<accountId>. virtual host form is not served.
Why: an access point cannot be used for its purpose. Object reads and writes routed through an access-point ARN or alias — the whole point of Fn::GetAtt Arn/Alias on AWS::S3::AccessPoint — never reach the emulator, and the NoSuchAccessPoint refusal for an unknown point is unobservable.
Failing checks: cloudformation__s3.deploy-access-point-getatt-arn-routes-object-writes-and-an-unknown-point-rejected, cloudformation__s3.deploy-s3-access-point-declared-network-origin-vpc-is-ignored-and-serves-from-the-internet.
Fix: the emulator's host routing for the s3 crate — resolve the access-point virtual host to the access point's underlying bucket, and refuse an unknown point with NoSuchAccessPoint.

Traces: the eight check ids in trace_ids.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 3442/3774 checks passed (91.2%); 272 mismatched, 60 errored. cloudformation__s3 scored 102/125 with 19 failures; all but these eight are OWNED or ALREADY FILED.

Cause 1 — cloudformation__s3.cfn-s3-bucket-name-prefix-names-the-bucket-but-is-never-read-back:
  Expected: CreateStack of {"Store": {"Type": "AWS::S3::Bucket", "Properties": {"BucketNamespace": "account-regional", "BucketNamePrefix": "<prefix>", "Tags": [...]}}} reaches CREATE_COMPLETE; Ref Store == the physical name == "<prefix>-<accountId>-<region>-an"; HeadBucket 200; PutObject/GetObject round-trip; DetectStackResourceDrift IN_SYNC with "BucketNamePrefix" in neither ExpectedProperties nor ActualProperties.
  Actual: AssertionError: stack ended 'ROLLBACK_COMPLETE', expected CREATE_COMPLETE; CREATE_FAILED reason ['Resource handler returned message: "The specified bucket is not valid. (Service: S3, Status Code: 400, Request ID: ..., Extended Request ID: ...) (SDK Attempt Count: 1)" (RequestToken: ..., HandlerErrorCode: InvalidRequest)'].
  cfn-s3-bucket-name-prefix-change-replaces-the-bucket fails identically at its first deploy: AssertionError: stack settled at 'ROLLBACK_COMPLETE', expected 'CREATE_COMPLETE'.

Cause 2 — cloudformation__s3.deploy-access-point-bucket-account-id-of-thirteen-digits-rejected:
  Expected: after the 13-digit BucketAccountId stack settles ROLLBACK_COMPLETE, sorted({e["LogicalResourceId"] for e in DescribeStackEvents if e["ResourceStatus"] == "CREATE_FAILED"}) == ["Point"].
  Actual: AssertionError: CREATE_FAILED resources were ['sim2real-xsvc-apown-bad-bd37e5b9f578'] (the stack name), expected ['Point'] — no CREATE_FAILED event exists for the refused resource.

Cause 3 — cloudformation__s3.deploy-access-point-declared-alias-is-ignored-and-the-minted-alias-serves-the-bucket:
  Expected: GetObject(Bucket=<the alias string declared in the template, which S3 ignored>, Key=...) -> HTTP 400 Code "InvalidAccessPointAlias", Message "The specified access point alias is not valid ".
  Actual: AssertionError: ... got ('NoSuchBucket', 'The specified bucket does not exist').

Cause 4 — cloudformation__s3.deploy-access-point-name-held-by-a-stack-rejected-by-s3-control and deploy-access-point-network-origin-is-set-by-s3-from-its-vpc-configuration:
  Expected: the s3control call reaches the service on the {AccountId}.-prefixed host.
  Actual: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1 / simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1).

Cause 5 — cloudformation__s3.deploy-access-point-getatt-arn-routes-object-writes-and-an-unknown-point-rejected and deploy-s3-access-point-declared-network-origin-vpc-is-ignored-and-serves-from-the-internet:
  Expected: GetObject/PutObject with Bucket set to the access point ARN reach the underlying bucket over the access-point virtual host.
  Actual: CapabilityNotOffered: the target serves no address for sim2real-xsvc-ap-5f95620e1e40-000000000000.127.0.0.1 (and ...-apno-6052e0ea5c58-000000000000.127.0.0.1) / EgressRefused on that host. The names, account id and endpoint host are per-run values.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running the eight cloudformation__s3 check ids in trace_ids.
2. Cause 1: CreateStack with Resources {"Store": {"Type": "AWS::S3::Bucket", "Properties": {"BucketNamespace": "account-regional", "BucketNamePrefix": "<prefix>"}}} and Outputs {"Name": {"Value": {"Ref": "Store"}}}. Poll DescribeStacks: it must reach CREATE_COMPLETE, and DescribeStackResource must report PhysicalResourceId == "<prefix>-<accountId>-<region>-an". Against the emulator it reaches ROLLBACK_COMPLETE with the S3 400 "The specified bucket is not valid." reason. Then DetectStackResourceDrift on that resource must be IN_SYNC with BucketNamePrefix absent from both ExpectedProperties and ActualProperties.
3. Cause 2: CreateStack with one AWS::S3::AccessPoint whose BucketAccountId is thirteen digits (the owning account id with a digit appended). After it settles ROLLBACK_COMPLETE, call DescribeStackEvents and collect the LogicalResourceIds of events whose ResourceStatus is CREATE_FAILED — that set must be exactly the resource's logical id, not the stack name, and the resource event must carry the s3control refusal as its ResourceStatusReason.
4. Cause 3: deploy an AWS::S3::AccessPoint declaring an Alias property; S3 ignores it and mints its own <name>-<random>-s3alias. GetObject with Bucket set to the DECLARED (ignored) alias must be refused HTTP 400 InvalidAccessPointAlias "The specified access point alias is not valid "; the emulator answers 404 NoSuchBucket "The specified bucket does not exist".
5. Cause 4: issue any s3control call (e.g. GetAccessPoint/ListAccessPoints) with AccountId set to the serving account — the SDK addresses <accountId>.<endpoint> and the emulator must answer there; today the host is not served at all.
6. Cause 5: PutObject/GetObject with Bucket set to arn:aws:s3:<region>:<accountId>:accesspoint/<name> — the SDK addresses <name>-<accountId>.<endpoint>; the emulator must serve that host from the access point's underlying bucket and must refuse an unknown point with NoSuchAccessPoint "The specified accesspoint does not exist".
