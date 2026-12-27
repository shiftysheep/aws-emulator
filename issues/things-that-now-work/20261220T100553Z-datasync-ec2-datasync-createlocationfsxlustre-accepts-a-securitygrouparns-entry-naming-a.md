Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datasync__ec2.fsx-lustre-location-with-deleted-security-group-rejected
Issue-Key: datasync__ec2.fsx-lustre-location-with-deleted-security-group-rejected|run#35|AssertionError|raise AssertionError(f"a location naming a deleted group was created: {accepted!r}")
Issue-Finder-Service: com.amazonaws.datasync#FmrsService
Issue-Trace-Services: com.amazonaws.datasync#FmrsService com.amazonaws.ec2#AmazonEC2
Issue-Commit: 27c770089797030b077d4ef32b61dbd457c80ccc

# DataSync CreateLocationFsxLustre accepts a SecurityGroupArns entry naming a deleted EC2 security group instead of refusing with InvalidRequestException

> _Note: this issue was identified against the code base at commit `27c770089797030b077d4ef32b61dbd457c80ccc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLocationFsxLustre

## Description
Cause 1 of 1: CreateLocationFsxLustre never resolves the EC2 security groups named in SecurityGroupArns, so it creates an FSx for Lustre location whose only access group was already deleted in EC2.

Failing check ids for this cause: datasync__ec2.fsx-lustre-location-with-deleted-security-group-rejected.

AWS: CreateLocationFsxLustre takes a required SecurityGroupArns (Smithy: CreateLocationFsxLustre.SecurityGroupArns, required, target Ec2SecurityGroupArnList, @length min 1 max 5) alongside a required FsxFilesystemArn, and is modeled with errors InternalException (500) and InvalidRequestException (400, errorKind client). The ARNs in the request are syntactically well formed, so they pass the modeled member pattern; AWS then resolves each one against EC2 and, when the group it names no longer exists, refuses the call rather than creating the location. Recorded behavior: HTTP 400 InvalidRequestException with message "Invalid EC2 security group, ARN: <securityGroupArn>, reason: Security group <sg-id> does not exist. Please provide a valid security group that allows access to your file system." In that message the fixed text is "Invalid EC2 security group, ARN: ", ", reason: Security group ", and " does not exist. Please provide a valid security group that allows access to your file system."; the variable parts are the offending ARN echoed verbatim from the request's SecurityGroupArns and the sg-<hex> group id taken from it. No location is created: ListLocations filtered on LocationUri BeginsWith fsxl://<region>.<fs-id> must come back empty after the refusal.

Emulator: answers HTTP 200 with a CreateLocationFsxLustreResponse and a freshly minted LocationArn (the replay observed arn:aws:datasync:<region>:<account>:location/loc-<17 chars> for a group the same run had just deleted via EC2 DeleteSecurityGroup and confirmed gone through DescribeSecurityGroups). The check fails with "AssertionError: a location naming a deleted group was created: '<location arn>'". There is no existence check on SecurityGroupArns at all — the handler only requires each ARN to be well formed.

Why: a client that provisions a Lustre location with a stale or mistyped security group (deleted group, group from another VPC/account) gets a success and a location ARN back instead of InvalidRequestException. Code that branches on that refusal to re-resolve or re-create the group never runs; instead an unreachable location is persisted and only fails later, during task creation or execution, with an unrelated error, so the fault is reported far from the request that caused it. Negative-path tests asserting the refusal pass against AWS and fail here, and a cleanup path that assumes no location exists after a refused create leaks one.

Fix: the CreateLocationFsxLustre handler's validation in the datasync service crate — after the ARN pattern checks, resolve every entry of SecurityGroupArns against the emulator's EC2 security-group state and, when one names a group that does not exist, return InvalidRequestException with HTTP 400 and the message template above (offending ARN and its group id interpolated from the request), creating no location. The sibling CreateLocationFsx* operations (OpenZfs, Ontap, Windows) take the same Ec2SecurityGroupArnList and should share that resolution step.

Related but not covering this: open issue 20261220T084955Z-datasync-createlocationfsxlustre-accepts-a-nonexistent-fsx-filesystem-arn.md reports the missing existence check on the FsxFilesystemArn member of the same operation (error FsxFilesystemInvalid); this issue is the missing existence check on the SecurityGroupArns member, a different input, a different message and a different refusal. Open issue 20261220T065500Z-datasync-ec2-fsx-datasync-task-executions-through-an-fsx-for-lustre.md concerns dataplane behavior of an already-created Lustre location, not create-time validation.

Traces: datasync__ec2.fsx-lustre-location-with-deleted-security-group-rejected (CreateLocationFsxLustre with a deleted security group: expected 400 InvalidRequestException, got 200 + LocationArn).

## Evidence
Behavioral check datasync__ec2.fsx-lustre-location-with-deleted-security-group-rejected (SERVICES = ["datasync", "ec2"]), group fsx-locations.

Setup performed by the check before the diverging call: create VPC, subnet, two security groups in it, an FSx for Lustre file system (SCRATCH_2, 1200 GiB) attached to the first group and polled to AVAILABLE, then EC2 DeleteSecurityGroup on the second group, confirmed gone by polling DescribeSecurityGroups(Filters=[group-id]) until it returns [].

Diverging call: CreateLocationFsxLustre(FsxFilesystemArn=<the live file system's ResourceARN>, SecurityGroupArns=[arn:<partition>:ec2:<region>:<account>:security-group/<deleted sg-id>], Tags=[...]).

Expected (AWS): HTTP 400, Error.Code "InvalidRequestException", Error.Message
  "Invalid EC2 security group, ARN: <arn of the deleted group>, reason: Security group <deleted sg-id> does not exist. Please provide a valid security group that allows access to your file system."
  (fixed text: "Invalid EC2 security group, ARN: " + <request SecurityGroupArns entry> + ", reason: Security group " + <that entry's sg-id> + " does not exist. Please provide a valid security group that allows access to your file system.")
and no location: ListLocations with Filters=[{Name: LocationUri, Values: [fsxl://<region>.<fs-id>], Operator: BeginsWith}] returns [].

Actual (emulator): HTTP 200, CreateLocationFsxLustreResponse with a generated LocationArn; no error raised.

Replay detail verbatim:
  File "check_datasync__ec2_fsx_lustre_location_with_deleted_security_group_rejected.py", line 187, in run
    raise AssertionError(f"a location naming a deleted group was created: {accepted!r}")
  AssertionError: a location naming a deleted group was created: 'arn:aws:datasync:us-west-2:000000000000:location/loc-00000000000000001'
(the account, region and loc- id in that line are this run's generated values, not part of the requirement)

Model basis: Smithy CreateLocationFsxLustre — input SecurityGroupArns required, target Ec2SecurityGroupArnList, @length min 1 max 5; FsxFilesystemArn required, @length max 128, @pattern ^arn:(aws|aws-cn|aws-us-gov|aws-eusc|aws-iso|aws-iso-b):fsx:[a-z\-0-9]+:[0-9]{12}:file-system/fs-[0-9a-f]+$; errors InternalException (500), InvalidRequestException (400, client). The ARN sent is syntactically valid, so the refusal is a security-group existence check, not a syntax check. The refusal message itself is recorded behavior only (the model does not state it).

## Steps to Reproduce
1. git_clone() and boot the emulator built from the checkout.
2. Replay behavioral check datasync__ec2.fsx-lustre-location-with-deleted-security-group-rejected, or reproduce by hand:
   a. EC2: CreateVpc, CreateSubnet in an available AZ, CreateSecurityGroup twice in that VPC (one kept live, one to delete).
   b. FSx: CreateFileSystem(FileSystemType=LUSTRE, StorageCapacity=1200, SubnetIds=[subnet], SecurityGroupIds=[live sg], LustreConfiguration={DeploymentType: SCRATCH_2}); wait until Lifecycle is AVAILABLE.
   c. EC2: DeleteSecurityGroup on the second group; poll DescribeSecurityGroups(Filters=[{Name: group-id, Values: [that group]}]) until it returns [].
   d. DataSync: CreateLocationFsxLustre(FsxFilesystemArn=<file system ResourceARN>, SecurityGroupArns=[arn:<partition>:ec2:<region>:<account>:security-group/<deleted group id>]).
3. Observe the emulator answers HTTP 200 with a CreateLocationFsxLustreResponse containing a new LocationArn.
4. Expected: HTTP 400 InvalidRequestException with message "Invalid EC2 security group, ARN: <the ARN sent>, reason: Security group <that group id> does not exist. Please provide a valid security group that allows access to your file system.", and no location created (ListLocations filtered on LocationUri BeginsWith fsxl://<region>.<fs-id> returns []).
5. Confirm the legal neighbour still works: the same create naming the file system's own live security group must succeed, DescribeLocationFsxLustre must echo that group's ARN, and the location must be the only one listed under that prefix.
