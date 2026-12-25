Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: datasync__ec2__fsx.lustre-location-default-root-and-source-mount-path-scope-transfer
Issue-Key: datasync__ec2__fsx.lustre-location-default-root-and-source-mount-path-scope-transfer|run#66|AssertionError|assert files == {"a.txt", "deep/b.txt"}, (
Issue-Finder-Service: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Trace-Services: com.amazonaws.datasync#FmrsService com.amazonaws.ec2#AmazonEC2 com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Commit: ffd8b8e27e13d686376f367170d8846af0fd3d03

# DataSync task executions through an FSx for Lustre location report SUCCESS but move no file data (destination bucket stays empty)

> _Note: this issue was identified against the code base at commit `ffd8b8e27e13d686376f367170d8846af0fd3d03`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
StartTaskExecution

## Description
One net-new root cause in the booted emulator's DataSync data plane, reached on operations the emulator DOES answer (every call in the check returned HTTP 200; no refusal was involved). Smithy model consulted: services/service-com-amazonaws-datasync-fmrsservice/smithy-model/com-amazonaws-datasync-fmrsservice.json. Bucket names, object keys, file-system ids and location/task ARNs quoted below are the check's own request/state values filling the behaviour template — they are not themselves requirements.

=== Cause 1 of 1: a transfer whose source or destination is an FSx for Lustre location transfers nothing, yet the execution still ends SUCCESS ===
AWS: DataSync transfers file data between the locations a task names, and an FSx for Lustre location is a first-class transfer endpoint (Smithy: CreateLocationFsxLustre{FsxFilesystemArn required, SecurityGroupArns required, Subdirectory}; DescribeLocationFsxLustre.LocationUri; StartTaskExecution -> TaskExecutionArn; DescribeTaskExecution.Status -> TaskExecutionStatus with FilesTransferred/BytesTransferred/BytesWritten and Result.{PrepareStatus,TransferStatus,VerifyStatus}). An execution that ends Status=SUCCESS means every enumerated file was copied to the destination and verified; an execution that copies nothing because the source held nothing reports FilesTransferred=0, and one that cannot read or write the endpoint ends Status=ERROR with the failing phase in Result, never SUCCESS. Consequently: writing a whole S3 bucket into a Lustre location created with no Subdirectory lands the objects at the file system root (LocationUri fsxl://<region>.<fs-id>/), and a second location on the same file system created with Subdirectory="/keep/" (LocationUri fsxl://<region>.<fs-id>/keep/) reads back exactly the subtree under keep/ — so a round trip S3 -> Lustre root -> S3 through the /keep/ location delivers the keys that were under keep/ (here a.txt and deep/b.txt, relativized to the mounted subdirectory) with their original bytes, and nothing from the sibling skip/ subtree. Reference the check cites: https://docs.aws.amazon.com/datasync/latest/userguide/create-lustre-location.html
Emulator: both executions of the round trip reach Status='SUCCESS' (the check's SUCCESS assertions on the inbound and outbound executions both pass), but the destination bucket is empty afterwards: 'reading from /keep/ delivered files [], expected a.txt and deep/b.txt'. No object key at all (not even a directory marker) is written to the destination, so no file data ever crosses an FSx Lustre location in either direction; the location metadata is correct (DescribeLocationFsxLustre returned exactly the required root and /keep/ LocationUris, and those assertions passed before the transfer), so the gap is in the transfer engine's handling of a Lustre endpoint, not in location creation or description.
Why: a client that gates on execution Status proceeds on data that was never moved. A Lustre-backed migration or hydration pipeline (S3 into Lustre for compute, Lustre back to S3 for archival) sees SUCCESS with an empty destination, so correctness checks, file-count reconciliation and the whole subdirectory-scoping contract (the point of mounting a location at /keep/ rather than /) are silently unverifiable against the emulator. Any code asserting content-equality after a successful execution fails only at the far end, with no error to key on.
Fix: the DataSync task-execution transfer engine (the code that enumerates source entries and writes destination entries for an execution) must back FSx for Lustre locations with real content: an execution whose destination is a Lustre location must persist the transferred entries into that file system's state under the location's mounted subdirectory, and an execution whose source is a Lustre location must enumerate only the entries under that location's subdirectory, relativized to it, and write them to the destination. If a Lustre endpoint cannot be served, the execution must end Status=ERROR with the failing phase reported in Result rather than SUCCESS with zero work done.
Traces: datasync__ec2__fsx.lustre-location-default-root-and-source-mount-path-scope-transfer.

Open issues that do NOT cover this: 20261216T214222Z-datasync-transfer-and-list-surface-diverges-destination-s3.md concerns S3-to-S3 transfer storage class, archived source objects, two refusal messages and ListTaskExecutions pagination — all of its causes are on executions that DID move data between S3 locations; 20261029T180920Z-datasync-task-reads-never-settle-to-available-omit.md concerns DescribeTask/UpdateTask read-back (task Status did settle to AVAILABLE in this replay); 20261109T135209Z-cloudformation-datasync-fsx-createstack-refuses-aws-datasync-locationfsxlustre.md concerns CloudFormation resource types, not the data plane.

## Evidence
Replay of simparity-behavioral-aws-v1 against the booted emulator (7/25 passed; datasync__ec2__fsx 0/1).

[mismatch] datasync__ec2__fsx.lustre-location-default-root-and-source-mount-path-scope-transfer
  check_datasync__ec2__fsx_lustre_location_default_root_and_source_mount_path_scope_transfer.py line 327:
  assert files == {"a.txt", "deep/b.txt"}
  AssertionError: reading from /keep/ delivered files [], expected a.txt and deep/b.txt

What the emulator answered up to that point (all passing):
  - CreateFileSystem FileSystemType=LUSTRE, StorageCapacity=1200, LustreConfiguration={DeploymentType: SCRATCH_2} reached Lifecycle='AVAILABLE'.
  - CreateLocationFsxLustre with no Subdirectory -> DescribeLocationFsxLustre.LocationUri == 'fsxl://<region>.<fs-id>/' (required, matched).
  - CreateLocationFsxLustre with Subdirectory='/keep/' -> LocationUri == 'fsxl://<region>.<fs-id>/keep/' (required, matched).
  - Source bucket seeded with keep/a.txt, keep/deep/b.txt, skip/c.txt.
  - Inbound task (S3 source -> Lustre root location): DescribeTask Status reached AVAILABLE, execution ended Status='SUCCESS'.
  - Outbound task (Lustre /keep/ location -> S3 destination): execution also ended Status='SUCCESS'.

Divergence: after two SUCCESS executions, ListObjectsV2 on the destination bucket returns no Contents at all. Expected keys a.txt and deep/b.txt (the keep/ subtree relativized to the mounted subdirectory), with bodies equal to the source objects' bytes, at most the directory key 'deep/', and nothing from skip/. The two further assertions the check never reached — DescribeTask.DestinationNetworkInterfaceArns / SourceNetworkInterfaceArns being non-empty and their ENIs sitting only in the file system's own subnet — are consequences of the same unserved Lustre endpoint and are not filed separately.

Model references: CreateLocationFsxLustre{FsxFilesystemArn (required, pattern ^arn:...:fsx:...:file-system/fs-[0-9a-f]+$), SecurityGroupArns (required, 1..5), Subdirectory (FsxLustreSubdirectory, 0..4096)}; DescribeLocationFsxLustre.LocationUri (pattern ^(efs|nfs|s3|smb|hdfs|fsx[a-z0-9-]+)://[a-zA-Z0-9.:/\-]+$); DescribeTaskExecution.{Status -> TaskExecutionStatus, FilesTransferred, BytesTransferred, BytesWritten, Result -> TaskExecutionResultDetail}; StartTaskExecution and DescribeTaskExecution declare InvalidRequestException (400) and InternalException (500) only.

## Steps to Reproduce
Boot the emulator from this checkout and replay the simparity-behavioral-aws-v1 check datasync__ec2__fsx.lustre-location-default-root-and-source-mount-path-scope-transfer.

Manually: 1) EC2 CreateVpc/CreateSubnet/CreateSecurityGroup and authorize TCP 988 and 1018-1023 from the group to itself. 2) FSx CreateFileSystem FileSystemType=LUSTRE, StorageCapacity=1200, SubnetIds=[subnet], SecurityGroupIds=[sg], LustreConfiguration={DeploymentType: SCRATCH_2}; wait for Lifecycle=AVAILABLE. 3) S3 create a source and a destination bucket; PutObject keep/a.txt, keep/deep/b.txt and skip/c.txt into the source. 4) IAM create a role DataSync can assume with read/write on both buckets. 5) DataSync CreateLocationFsxLustre on the file system ARN with no Subdirectory (root location) and a second one with Subdirectory='/keep/'; CreateLocationS3 for both buckets. 6) CreateTask source=S3 source, destination=Lustre root location, Options={VerifyMode: ONLY_FILES_TRANSFERRED, LogLevel: OFF}; wait for Status=AVAILABLE; StartTaskExecution and poll DescribeTaskExecution to SUCCESS. 7) CreateTask source=Lustre /keep/ location, destination=S3 destination bucket; run it the same way to SUCCESS. 8) ListObjectsV2 on the destination bucket.

Observe: step 8 returns no objects even though both executions reported Status='SUCCESS', where AWS delivers a.txt and deep/b.txt with the source bytes and nothing from skip/.
