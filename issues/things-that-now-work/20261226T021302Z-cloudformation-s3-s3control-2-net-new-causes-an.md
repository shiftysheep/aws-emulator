Issue-Severity: CRITICAL
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__s3__s3control.cfn-s3-access-point-bucket-change-replaces-it-and-routes-writes-to-the-new-bucket cloudformation__s3__s3control.deploy-access-point-alias-delete-bucket-rejected cloudformation__s3__s3control.deploy-access-point-bucket-account-id-change-replaces-while-tags-update-in-place cloudformation__s3__s3control.deploy-access-point-alias-of-longest-name-serves-bucket-objects cloudformation__s3__s3control.deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket
Issue-Key: cloudformation__s3__s3control.cfn-s3-access-point-bucket-change-replaces-it-and-routes-writes-to-the-new-bucket|_settle#11|AssertionError|assert status == goal, f"stack reached {status!r}, expected {goal!r}"
Issue-Key: cloudformation__s3__s3control.deploy-access-point-alias-delete-bucket-rejected|run#7|WaiterError|cfn.get_waiter("stack_create_complete").wait(
Issue-Key: cloudformation__s3__s3control.deploy-access-point-bucket-account-id-change-replaces-while-tags-update-in-place|run#7|WaiterError|cfn.get_waiter("stack_create_complete").wait(
Issue-Key: cloudformation__s3__s3control.deploy-access-point-alias-of-longest-name-serves-bucket-objects|run#12|EgressRefused|described = s3c.get_access_point(AccountId=ctx.account, Name=point)
Issue-Key: cloudformation__s3__s3control.deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket|run#20|EgressRefused|described = s3c.get_access_point(AccountId=ctx.account, Name=point)
Issue-Finder-Service: com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.s3#AmazonS3 com.amazonaws.s3control#AWSS3ControlServiceV20180820
Issue-Commit: ffc006cb70d9890ca2b728b4fd1e43b307699abb

# cloudformation__s3__s3control: 2 net-new causes — an unnamed AWS::S3::AccessPoint rolls the stack back at create, and the s3control account-id host prefix is still unserved

> _Note: this issue was identified against the code base at commit `ffc006cb70d9890ca2b728b4fd1e43b307699abb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
This bundle has 2 causes; both must be closed.

Cause 1 of 2: an AWS::S3::AccessPoint declared WITHOUT the optional `Name` property fails to create, so the stack settles ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
Failing check ids: cloudformation__s3__s3control.cfn-s3-access-point-bucket-change-replaces-it-and-routes-writes-to-the-new-bucket, cloudformation__s3__s3control.deploy-access-point-alias-delete-bucket-rejected, cloudformation__s3__s3control.deploy-access-point-bucket-account-id-change-replaces-while-tags-update-in-place.
AWS: `Name` is optional on AWS::S3::AccessPoint; when the template omits it, CloudFormation generates the physical resource id (the access point name) from the stack name, the logical id and a unique suffix and passes it to s3control CreateAccessPoint. Smithy (s3control): CreateAccessPoint Name is @required @httpLabel, target AccessPointName @length min 3 max 255 (PUT /v20180820/accesspoint/{Name}); Bucket @required; BucketAccountId optional, target AccountId @pattern ^\\d{12}$; Tags optional, @length max 50. A bucket + unnamed access point template is a legal stack: AWS settles it CREATE_COMPLETE, Ref on the resource resolves to the generated name, and Fn::GetAtt Alias resolves to its alias.
Emulator: the create never completes. Two of the checks fail on botocore's StackCreateComplete waiter — WaiterError: 'Waiter encountered a terminal failure state: For expression "Stacks[].StackStatus" we matched expected path: "ROLLBACK_COMPLETE"'; the third asserts directly: 'stack reached ROLLBACK_COMPLETE, expected CREATE_COMPLETE'. Stacks in this same run that declare an explicit Name on the same resource type DO reach CREATE_COMPLETE, so the failing input is the omitted Name. Hypothesis: the resource provider passes an absent/empty Name to CreateAccessPoint, which fails its @required/@length(min 3) constraint and fails the resource. NOTE: these three checks previously failed later (KeyError 'OutputValue' on the GetAtt Alias output, covered by open issue 20261127T121521Z-cloudformation-s3-s3control-s3control-accountid-host-prefix-unserved.md cause 2); they now fail earlier, at stack creation, which that issue does not describe.
Why: a client that templates an access point the ordinary way — letting CloudFormation name it — cannot deploy the stack at all, so the create-only replacement semantics of Bucket and BucketAccountId, the alias data path and tag-in-place updates are all unreachable.
Fix: the CloudFormation resource provider for AWS::S3::AccessPoint (its create path / physical-id generation) must synthesize a name when the template omits `Name` and use it both as the Ref/physical id and as CreateAccessPoint's Name.
Traces: the three check ids above.

Cause 2 of 2: every s3control call is addressed at '<12-digit account id>.<endpoint authority>' because of the modeled host prefix, and the emulator announces only the bare authority, so the request is refused before any HTTP exchange.
Failing check ids: cloudformation__s3__s3control.deploy-access-point-alias-of-longest-name-serves-bucket-objects, cloudformation__s3__s3control.deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket.
AWS: Smithy (s3control, restXml): every account-scoped operation carries @endpoint(hostPrefix: "{AccountId}.") and binds AccountId as both @httpHeader("x-amz-account-id") and @hostLabel (@pattern ^\\d{12}$) — CreateAccessPoint, GetAccessPoint, ListTagsForResource and the rest. An SDK resolves the endpoint to '<account id>.<authority>' and AWS answers there with the modeled body (GetAccessPoint's Bucket/Alias/NetworkOrigin, ListTagsForResource's TagList) or the modeled refusal. The account id is fixed only in its position; its value is the request's AccountId.
Emulator: only the bare authority is served, so the address is refused before a request is sent — 'CapabilityNotOffered: the target serves no address for <account-id>.<authority>' / simparity.egress.EgressRefused: "egress refused: '<account-id>.<authority>' is not the endpoint under test (<authority>)". No status, no error code, no body. (Observed as 000000000000.127.0.0.1 against 127.0.0.1; both parts are per-environment values.) These two checks are not covered by the existing host-prefix issue above — its replay keys for them are the later KeyError/ARN assertions, which are no longer where they fail.
Why: a client that deploys an access point and verifies it through s3control gets a connection failure instead of a response, so the whole s3control control plane is unreachable from any SDK or CLI.
Fix: the emulator's HTTP front door (announced authorities + host-based dispatch) must accept, strip and validate the modeled '{AccountId}.' prefix for the s3control endpoint against x-amz-account-id and the ^\\d{12}$ @hostLabel pattern, routing to the same handlers a bare-authority request reaches.
Traces: the two check ids above.

## Evidence
Behavioral suite: cloudformation__s3__s3control 0/12; 4 failures unowned (the rest are owned by existing issues).

Cause 1 — three checks, stack never reaches CREATE_COMPLETE:
  [mismatch] cfn-s3-access-point-bucket-change-replaces-it-and-routes-writes-to-the-new-bucket
    assert status == goal, f"stack reached {status!r}, expected {goal!r}"
    AssertionError: stack reached 'ROLLBACK_COMPLETE', expected 'CREATE_COMPLETE'
    Template: Left/Right = AWS::S3::Bucket, Gate = AWS::S3::AccessPoint {Bucket: {Ref: Left}}  <-- no Name
  [error] deploy-access-point-alias-delete-bucket-rejected
    botocore.exceptions.WaiterError: Waiter StackCreateComplete failed: Waiter encountered a terminal failure state: For expression "Stacks[].StackStatus" we matched expected path: "ROLLBACK_COMPLETE" at least once
    Template: Depot = AWS::S3::Bucket, Hatch = AWS::S3::AccessPoint {Bucket: {Ref: Depot}}  <-- no Name; Outputs HatchName={Ref Hatch}, HatchAlias={Fn::GetAtt [Hatch, Alias]}
  [error] deploy-access-point-bucket-account-id-change-replaces-while-tags-update-in-place
    botocore.exceptions.WaiterError: Waiter StackCreateComplete failed: ... matched expected path: "ROLLBACK_COMPLETE" at least once
    Template: Vault = AWS::S3::Bucket, Entry = AWS::S3::AccessPoint {Bucket: {Ref: Vault}, Tags: [{stage}]}  <-- no Name
  Expected: CREATE_COMPLETE, with Ref resolving to the CloudFormation-generated access point name.
  Actual: ROLLBACK_COMPLETE.
  Contrast in the same run: deploy-access-point-tagged-at-create... declares {"Bucket": {"Ref": "Store"}, "Name": <point>, "Tags": [...]} and its stack DOES create.

Cause 2 — two checks, identical pre-request failure:
  [mismatch] deploy-access-point-alias-of-longest-name-serves-bucket-objects
  [mismatch] deploy-access-point-tagged-at-create-lists-its-tags-and-serves-the-bucket
    Error: CapabilityNotOffered: the target serves no address for 000000000000.127.0.0.1
      File "egress.py", line 417, in resolve -> refuse(...)
      simparity.egress.EgressRefused: egress refused: '000000000000.127.0.0.1' is not the endpoint under test (127.0.0.1)
  Expected: the s3control call (get_access_point / list_tags_for_resource with AccountId=<account id>) reaches the emulator at '<account id>.<authority>' and answers its modeled response.
  Actual: no status, no error code, no body — the address is refused.

## Steps to Reproduce
Cause 1:
1. Boot the emulator.
2. create_stack with Resources {"Depot": AWS::S3::Bucket with a BucketName, "Hatch": AWS::S3::AccessPoint with Properties {"Bucket": {"Ref": "Depot"}} and NO "Name"} and Outputs {"HatchName": {"Value": {"Ref": "Hatch"}}, "HatchAlias": {"Value": {"Fn::GetAtt": ["Hatch", "Alias"]}}}.
3. Wait on the StackCreateComplete waiter / poll describe_stacks.
4. Observe ROLLBACK_COMPLETE; AWS reaches CREATE_COMPLETE with a generated access point name.
5. After the fix the stack must reach CREATE_COMPLETE, Ref Hatch must be the generated name and s3control GetAccessPoint under it must report the bucket and alias.

Cause 2:
1. Deploy a stack with an AWS::S3::Bucket and an AWS::S3::AccessPoint that DOES declare Name; wait for CREATE_COMPLETE.
2. Call s3control.get_access_point(AccountId=<12-digit account id>, Name=<that name>) — botocore addresses '<account id>.<authority>' per @endpoint(hostPrefix "{AccountId}.").
3. Observe the request is never delivered ('the target serves no address for <account id>.<authority>').
4. After the fix the host-prefixed request must route to the s3control handlers and answer the modeled body.

Finally re-replay every check id listed in trace_ids.
