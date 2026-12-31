Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch.fargate-compute-environment-stores-image-type-past-model-length
Issue-Shape-Id: com.amazonaws.batch#AWSBatchV20160810
Issue-Key: batch|CreateComputeEnvironment|ClientException
Issue-Finder-Service: com.amazonaws.batch#AWSBatchV20160810
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810
Issue-Commit: 100ea4189b6a1a0004117c40a66c0c6b44babeb8

# batch: CreateComputeEnvironment refuses a FARGATE compute environment that carries computeResources.ec2Configuration, where AWS accepts and stores it

> _Note: this issue was identified against the code base at commit `100ea4189b6a1a0004117c40a66c0c6b44babeb8`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComputeEnvironment

## Description
Cause 1 of 1: CreateComputeEnvironment synthesizes a hard refusal when computeResources.type is FARGATE (or FARGATE_SPOT) and computeResources.ec2Configuration is present. AWS accepts the request, provisions the compute environment to status VALID, and reads the ec2Configuration entries back verbatim from DescribeComputeEnvironments.

AWS: Smithy: CreateComputeEnvironment.computeResources -> ComputeResource.ec2Configuration -> Ec2ConfigurationList of Ec2Configuration; Ec2Configuration.imageType is @required with @length(min:1,max:256). The model documents ec2Configuration only as guidance -- ComputeResource.ec2Configuration's doc note reads "This parameter isn't applicable to jobs that are running on Fargate resources. Don't specify it." and Ec2Configuration's own doc note reads "This object isn't applicable to jobs that are running on Fargate resources." Neither is a modelled constraint, and CreateComputeEnvironment models no error for the combination. Recorded behavior: AWS does NOT refuse it -- the create returns 200 with computeEnvironmentName echoed, the environment becomes status VALID, and DescribeComputeEnvironments returns computeResources.ec2Configuration with the submitted imageType values stored verbatim. The recording further shows AWS storing an imageType one character PAST the modelled 256 maximum (a 257-character value) alongside one exactly at 256 and reading both back unchanged, so the modelled @length max on imageType is not enforced on this path either; the emulator's refusal happens before that second behavior can be observed at all.

Emulator: CreateComputeEnvironment answers an error: ClientException, message "Error executing request, Exception : ec2Configuration is not applicable for Fargate., RequestId: 91f59946-1d75-447b-b1a7-2262aa0e2b1e". No compute environment is created. Two things diverge: (a) the refusal itself, where AWS accepts; (b) the message envelope -- the fixed text is emulator-authored ("Error executing request, Exception : <reason>., RequestId: <uuid>"), wrapping a reason in an "Error executing request, Exception :" prefix and appending the request id into the human message, which is not how Batch words a ClientException (the request id belongs in the response metadata, not inside Message). The uuid in the quoted text is this run's per-request value and is not part of the requirement.

Why: a client that provisions a Fargate Batch compute environment from a shared/templated computeResources block -- CloudFormation, Terraform, CDK or any tool that carries one ec2Configuration list across EC2 and Fargate environments -- gets its create rejected outright against the emulator while the same request succeeds on AWS. The environment is never created, so the queue and every job that depends on it cannot be stood up. The follow-on behavior (that AWS stores the ec2Configuration entries verbatim, including an imageType longer than the modelled 256 maximum, and surfaces them in DescribeComputeEnvironments) is also unobservable.

Fix: the CreateComputeEnvironment handler's Fargate parameter validation in the batch service crate -- drop the ec2Configuration/Fargate incompatibility rejection, carry the submitted ec2Configuration list into the compute environment's stored computeResources state, and serialize it back in DescribeComputeEnvironments; also ensure the imageType value is stored without truncation or length enforcement on this path. The emulator-authored "Error executing request, Exception : ... , RequestId: ..." wrapper belongs in the shared Batch error serializer and should not be the shape of a Batch ClientException message.

Traces: batch.fargate-compute-environment-stores-image-type-past-model-length.

## Evidence
Failing check: [error] batch.fargate-compute-environment-stores-image-type-past-model-length

Request (as the check issues it): CreateComputeEnvironment with type=MANAGED, state=ENABLED, computeResources={type: FARGATE, maxvCpus: 1, subnets: [<subnet>], securityGroupIds: [<sg>], ec2Configuration: [{imageType: "A"*256}, {imageType: "B"*257}]}, tags={sim2real: fargate-image-type-length}.

Expected (AWS, per the recording): HTTP 200; the response echoes computeEnvironmentName; the environment reaches status VALID; DescribeComputeEnvironments returns computeResources.ec2Configuration whose imageType values are exactly the submitted 256-character and 257-character strings.

Actual (emulator), verbatim from the replay:
  botocore.errorfactory.ClientException: An error occurred (ClientException) when calling the CreateComputeEnvironment operation: Error executing request, Exception : ec2Configuration is not applicable for Fargate., RequestId: 91f59946-1d75-447b-b1a7-2262aa0e2b1e

Message breakdown: the fixed, emulator-authored text is "Error executing request, Exception : " + <reason> + ", RequestId: " + <uuid>; the reason "ec2Configuration is not applicable for Fargate." is the emulator's own rule; the uuid is a per-run request id and is not part of any requirement. The whole refusal is the defect -- AWS returns no error here.

## Steps to Reproduce
1. Create a VPC with a subnet and a security group (any internet-routable VPC the Fargate CE can use).
2. Call CreateComputeEnvironment with computeEnvironmentName=<name>, type=MANAGED, state=ENABLED and computeResources={"type": "FARGATE", "maxvCpus": 1, "subnets": [<subnet-id>], "securityGroupIds": [<sg-id>], "ec2Configuration": [{"imageType": "A"*256}, {"imageType": "B"*257}]}.
   Expected: HTTP 200, computeEnvironmentName echoed.
   Actual: ClientException "Error executing request, Exception : ec2Configuration is not applicable for Fargate., RequestId: <uuid>"; nothing is created.
3. Poll DescribeComputeEnvironments(computeEnvironments=[<name>]) until status == VALID.
   Expected: VALID, with computeResources.ec2Configuration holding both submitted imageType values unchanged (lengths 256 and 257).
   Actual: never reached -- the environment does not exist.
