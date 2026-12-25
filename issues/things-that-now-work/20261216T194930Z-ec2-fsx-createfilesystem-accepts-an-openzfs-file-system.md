Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__fsx.openzfs-file-system-in-dedicated-tenancy-vpc-rejected
Issue-Key: ec2__fsx.openzfs-file-system-in-dedicated-tenancy-vpc-rejected|run#21|AssertionError|raise AssertionError(f"the create in a dedicated-tenancy VPC was accepted: {accepted!r}")
Issue-Finder-Service: com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.fsx#AWSSimbaAPIService_v20180301
Issue-Commit: cffae02eb28fd1f721e1982a3bb98266b014e477

# ec2__fsx: CreateFileSystem accepts an OpenZFS file system in a subnet of a dedicated-tenancy VPC instead of refusing it with BadRequest

> _Note: this issue was identified against the code base at commit `cffae02eb28fd1f721e1982a3bb98266b014e477`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFileSystem

## Description
One root cause.

Cause 1 of 1: FSx CreateFileSystem does not check the tenancy of the VPC owning the requested subnet, so a create in a dedicated-tenancy VPC succeeds.
AWS: FSx refuses a file system whose subnet belongs to a VPC with InstanceTenancy 'dedicated'. Smithy: CreateFileSystem declares the modeled client error `BadRequest` (httpError 400) alongside InvalidNetworkSettings etc.; the recorded refusal for this class is HTTP 400, error code `BadRequest`, message "Cannot create file system with a subnet whose VPC has dedicated tenancy enabled. Please use a VPC without dedicated tenancy to create your file system." — that message is entirely fixed text, with no values taken from the request or from state. No file system is created, so DescribeFileSystems lists none in that VPC. Once EC2 ModifyVpcTenancy moves the VPC to 'default' tenancy, the identical create is accepted and reaches AVAILABLE.
Emulator: the create is accepted and returns a FileSystem (Lifecycle CREATING, FileSystemType OPENZFS) in the dedicated-tenancy VPC's subnet; no error is raised at all. The emulator therefore never consults the EC2 VPC's InstanceTenancy when resolving SubnetIds.
Why: a client validating its network topology against FSx's documented restriction sees an accepted create where AWS refuses one. Code that handles the BadRequest refusal (falling back to a non-dedicated VPC, or surfacing the operator-facing message) is never exercised, and a file system appears to exist on a tenancy AWS will not host, so the whole provisioning path diverges from real accounts from that point on.
Fix: the CreateFileSystem handler's network/subnet validation in the FSx service (service-com-amazonaws-fsx-awssimbaapiservice-v20180301) — resolve each SubnetId to its VPC, read that VPC's InstanceTenancy from the EC2 state, and refuse with BadRequest 400 and the message above before any file system is recorded. The positive leg (default tenancy accepted) must keep working.
Traces: ec2__fsx.openzfs-file-system-in-dedicated-tenancy-vpc-rejected.

## Evidence
Expected: ClientError with ('BadRequest', 'Cannot create file system with a subnet whose VPC has dedicated tenancy enabled. Please use a VPC without dedicated tenancy to create your file system.') and no file system listed in the VPC.
Actual: AssertionError: the create in a dedicated-tenancy VPC was accepted: {'OwnerId': ..., 'FileSystemId': 'fs-...', 'FileSystemType': 'OPENZFS', 'Lifecycle': 'CREATING', 'StorageCapacity': 64, 'StorageType': 'SSD', 'VpcId': 'vpc-...', 'SubnetIds': ['subnet-...'], 'OpenZFSConfiguration': {'DeploymentType': 'SINGLE_AZ_1', 'ThroughputCapacity': 64, ...}} (ids/timestamps are per-run values, not part of the requirement).
Check: ec2__fsx.openzfs-file-system-in-dedicated-tenancy-vpc-rejected, assertion at check line 161.

## Steps to Reproduce
1. Build and boot the emulator, then replay the behavioral suite.
2. ec2.create_vpc(CidrBlock=..., InstanceTenancy='dedicated'); create a subnet in it and a security group allowing NFS (111, 2049, 20001-20003).
3. Confirm DescribeVpcs reports InstanceTenancy 'dedicated'.
4. fsx.create_file_system(FileSystemType='OPENZFS', StorageCapacity=64, StorageType='SSD', SubnetIds=[<that subnet>], SecurityGroupIds=[<that sg>], OpenZFSConfiguration={'DeploymentType':'SINGLE_AZ_1','ThroughputCapacity':64,'AutomaticBackupRetentionDays':0}).
5. Observe the call succeeds; AWS answers HTTP 400 BadRequest with the dedicated-tenancy message and creates nothing.
6. ec2.modify_vpc_tenancy(VpcId=..., InstanceTenancy='default') and repeat step 4: this one must be accepted and reach AVAILABLE.
