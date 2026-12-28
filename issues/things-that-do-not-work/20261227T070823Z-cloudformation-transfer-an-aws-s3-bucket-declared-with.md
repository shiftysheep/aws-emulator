Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__transfer.deploy-transfer-as2-server-and-agreement-round-trip-and-delete cloudformation__transfer.deploy-transfer-user-role-and-home-directory-round-trip-and-delete cloudformation__transfer.deploy-transfer-user-update-adds-key-and-tags-then-rename-replaces-it
Issue-Key: cloudformation__transfer.deploy-transfer-as2-server-and-agreement-round-trip-and-delete|run#8|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__transfer.deploy-transfer-user-role-and-home-directory-round-trip-and-delete|run#7|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Key: cloudformation__transfer.deploy-transfer-user-update-adds-key-and-tags-then-rename-replaces-it|run#12|AssertionError|assert status == "CREATE_COMPLETE", f"stack {stack_id} ended {status!r}, expected CREATE_COMPLETE"
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.transfer#TransferService
Issue-Commit: 7c73d5a0554dc3049ec1f80c25d05c2a4035f81d

# cloudformation__transfer: an AWS::S3::Bucket declared with no Properties (no BucketName) ends CREATE_FAILED, so every Transfer deploy stack that carries an unnamed bucket rolls back

> _Note: this issue was identified against the code base at commit `7c73d5a0554dc3049ec1f80c25d05c2a4035f81d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
This issue carries ONE net-new root cause on the CloudFormation deploy surface under the cloudformation__transfer heading, grounded in the three failing checks listed in trace_ids. The replay marked none of these three ALREADY FILED or OWNED.

Cause 1 of 1: a stack resource of type AWS::S3::Bucket that is declared with no Properties block at all (so no BucketName) is refused at create, the resource ends CREATE_FAILED and the whole stack settles at ROLLBACK_COMPLETE.

AWS: recorded behavior only — AWS::S3::Bucket's properties are CloudFormation resource properties and are not members of any Smithy shape; the CloudFormation Smithy model describes CreateStack/DescribeStacks/DescribeStackEvents but says nothing about resource provisioning. BucketName is an OPTIONAL property of AWS::S3::Bucket. When a template omits it, CloudFormation mints the physical name itself (the documented rule: a unique name derived from the stack name, the resource's logical id and a random suffix, lowercased and trimmed to S3's 63-character bucket-name limit) and creates the bucket. The resource then reaches CREATE_COMPLETE, Ref on the logical id resolves to the minted bucket name and Fn::GetAtt <logical id>.Arn resolves to arn:aws:s3:::<minted name>, so dependent resources (here an AWS::IAM::Role whose inline policy references the bucket ARN, and an AWS::Transfer::Agreement whose BaseDirectory is built from Ref on the bucket) create normally and the stack reaches CREATE_COMPLETE. `{"Type": "AWS::S3::Bucket"}` with no Properties key whatsoever is the minimal legal declaration of this resource type and is the form all three checks use.

Emulator: the bucket resource's create is refused. DescribeStackEvents shows a CREATE_FAILED row for that resource's logical id (As2Bucket / HomeBucket), the stack rolls back and DescribeStacks reports StackStatus 'ROLLBACK_COMPLETE' where AWS reports 'CREATE_COMPLETE'. Every resource that depends on the bucket through Fn::GetAtt/Ref (As2Role, Agreement, UserRole, User) is never created at all — it has no event row in the rollback event stream. Hypothesis: the AWS::S3::Bucket resource handler forwards the absent/empty BucketName straight to S3 CreateBucket instead of minting a physical name, so S3 refuses it as an invalid bucket name. (The three assertions capture the (LogicalResourceId, ResourceStatus) pairs only, not the ResourceStatusReason, so the refusal's own code and message are not quoted here; re-run any of the three checks and read DescribeStackEvents' ResourceStatusReason for the resource row.)

Why: the single most common form of an S3 bucket in a template — let CloudFormation name it — cannot be deployed. Any stack that carries one is unusable: no bucket is created, no Ref/GetAtt value is produced, and every downstream resource in the same stack (IAM roles scoped to the bucket ARN, AWS::Transfer::Server, ::Profile, ::Agreement, ::User) is skipped and then rolled back, so none of the Transfer control-plane behaviour those stacks exist to exercise is reachable. A client that deploys an SFTP/AS2 estate through CloudFormation gets ROLLBACK_COMPLETE for a template AWS accepts.

Fix: the AWS::S3::Bucket resource handler in the CloudFormation crate — physical-name minting when the template omits BucketName (derive <stack-name>-<logical-id>-<random suffix>, lowercase, 63-char cap) before calling S3 CreateBucket, and make the handler tolerate a resource declared with no Properties member at all rather than passing an empty name through. Related open issues do NOT cover this: 20261226T024045Z-cloudformation-s3-5-causes-aws-s3-bucket-bucketnamespace.md cause 1 is the BucketNamespace/BucketNamePrefix pair (a template that DOES declare naming properties) and carries none of these three replay keys; 20261117T184012Z-cloudformation-transfer-2-net-new-causes-for-aws-transfer-user.md lists two of these check ids in its Issue-Trace-Ids but for a LATER cause (DescribeUser answering 'Unknown user' on a CREATE_COMPLETE stack) — those checks now fail strictly earlier, at stack creation, so closing that issue would leave this cause unfixed and these checks still red.

Traces: the three check ids in trace_ids, as examples.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 139/181 passed (76.8%); 40 mismatched, 2 errored. cloudformation__transfer scored 2/7 with 5 failures; the other two are OWNED by 20261117T184012Z-cloudformation-transfer-2-net-new-causes-for-aws-transfer-user.md.

1. cloudformation__transfer.deploy-transfer-as2-server-and-agreement-round-trip-and-delete
   Template resources: {"As2Bucket": {"Type": "AWS::S3::Bucket"}, "As2Role": AWS::IAM::Role referencing Fn::GetAtt [As2Bucket, Arn], Vpc/Subnet/ServerSecurityGroup, LocalProfile/PartnerProfile (AWS::Transfer::Profile), Server (AWS::Transfer::Server, EndpointType VPC), Agreement (AWS::Transfer::Agreement, BaseDirectory Fn::Join ["", ["/", {"Ref": "As2Bucket"}, "/as2-inbox"]])}, Capabilities=[CAPABILITY_IAM].
   Expected: DescribeStacks StackStatus == 'CREATE_COMPLETE'.
   Actual: AssertionError: stack ended 'ROLLBACK_COMPLETE': [('As2Bucket', 'CREATE_FAILED'), ('PartnerProfile', 'CREATE_COMPLETE'), ('LocalProfile', 'CREATE_COMPLETE'), ('Vpc', 'CREATE_COMPLETE'), ('ServerSecurityGroup', 'CREATE_COMPLETE'), ('Subnet', 'CREATE_COMPLETE'), ('Server', 'CREATE_COMPLETE'), ('As2Bucket', 'DELETE_COMPLETE'), ('LocalProfile', 'DELETE_COMPLETE'), ('PartnerProfile', 'DELETE_COMPLETE'), ('Server', 'DELETE_COMPLETE'), ('Subnet', 'DELETE_COMPLETE'), ('ServerSecurityGroup', 'DELETE_COMPLETE'), ('Vpc', 'DELETE_COMPLETE'), (<stack name>, 'ROLLBACK_COMPLETE')]. Note As2Role and Agreement have NO event rows: they were never attempted. The stack name in that last pair is a per-run value.

2. cloudformation__transfer.deploy-transfer-user-role-and-home-directory-round-trip-and-delete
   Template resources: {"HomeBucket": {"Type": "AWS::S3::Bucket"}, "UserRole": AWS::IAM::Role, Server, User}.
   Expected: StackStatus == 'CREATE_COMPLETE'.
   Actual: AssertionError: stack ended 'ROLLBACK_COMPLETE': [('HomeBucket', 'CREATE_FAILED'), ('Server', 'CREATE_COMPLETE'), ('HomeBucket', 'DELETE_COMPLETE'), ('Server', 'DELETE_COMPLETE'), (<stack name>, 'ROLLBACK_COMPLETE')]. UserRole and User again have no event rows.

3. cloudformation__transfer.deploy-transfer-user-update-adds-key-and-tags-then-rename-replaces-it
   Same {"HomeBucket": {"Type": "AWS::S3::Bucket"}} declaration plus UserRole/Server/User.
   Expected: StackStatus == 'CREATE_COMPLETE'.
   Actual: AssertionError: stack <stack arn> ended 'ROLLBACK_COMPLETE', expected CREATE_COMPLETE.

In all three the only resource reported CREATE_FAILED is the AWS::S3::Bucket declared with no Properties; every resource that does not depend on it created successfully, which isolates the bucket handler as the cause.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running exactly the three check ids in trace_ids:
   - cloudformation__transfer.deploy-transfer-as2-server-and-agreement-round-trip-and-delete
   - cloudformation__transfer.deploy-transfer-user-role-and-home-directory-round-trip-and-delete
   - cloudformation__transfer.deploy-transfer-user-update-adds-key-and-tags-then-rename-replaces-it
2. Minimal repro independent of Transfer: CreateStack with TemplateBody {"AWSTemplateFormatVersion": "2010-09-09", "Resources": {"HomeBucket": {"Type": "AWS::S3::Bucket"}}, "Outputs": {"Name": {"Value": {"Ref": "HomeBucket"}}, "Arn": {"Value": {"Fn::GetAtt": ["HomeBucket", "Arn"]}}}} — note the resource has NO Properties key at all.
3. Poll DescribeStacks(StackName=<StackId>) until the status is terminal. It must be CREATE_COMPLETE; the emulator settles at ROLLBACK_COMPLETE.
4. Call DescribeStackEvents(StackName=<StackId>) and read the row whose LogicalResourceId is "HomeBucket" and ResourceStatus is CREATE_FAILED — its ResourceStatusReason is the S3 refusal the bucket handler relayed.
5. On AWS, DescribeStackResource(StackName, LogicalResourceId="HomeBucket") reports a PhysicalResourceId CloudFormation minted from the stack name, the logical id and a random suffix (lowercase, <= 63 chars), S3 HeadBucket on that name answers 200, and the stack's Outputs carry that name and arn:aws:s3:::<that name>.
6. Then re-run step 2 with a dependent resource — an AWS::IAM::Role whose inline policy Resource is {"Fn::GetAtt": ["HomeBucket", "Arn"]} — and confirm it too reaches CREATE_COMPLETE rather than being skipped.
