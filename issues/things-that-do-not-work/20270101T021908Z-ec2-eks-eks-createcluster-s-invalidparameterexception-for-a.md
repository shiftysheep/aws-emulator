Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__eks.ekscc-create-cluster-with-nonexistent-subnet-rejected
Issue-Key: ec2__eks.ekscc-create-cluster-with-nonexistent-subnet-rejected|run#10|AssertionError|assert (code, message) == want, (
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 894e813625729d6a69f0d9a0151529e0496ddc4e

# ec2__eks: EKS CreateCluster's InvalidParameterException for a nonexistent subnet drops EC2's relayed error trailer (Service/Status Code/Error Code/Request ID/Proxy)

> _Note: this issue was identified against the code base at commit `894e813625729d6a69f0d9a0151529e0496ddc4e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCluster

## Description
Cause 1 of 1: the relayed EC2 refusal inside EKS CreateCluster's InvalidParameterException message is truncated to the bare sentence.

AWS: CreateCluster validates resourcesVpcConfig.subnetIds against EC2 and, when a well-formed subnet id names no subnet, refuses with InvalidParameterException (Smithy com.amazonaws.eks#CreateCluster: errors include InvalidParameterException, httpError 400). EKS does not paraphrase EC2's refusal — it relays it with the AWS SDK-v1 service trailer appended, so the message is `The subnet ID '<subnet-id>' does not exist (Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: <request-id>; Proxy: null)`. Fixed text: `The subnet ID '` … `' does not exist (Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: ` … `; Proxy: null)`. Variable parts: the subnet id copied from the request, and the request id of the relayed EC2 call (per-run, not part of the template).
Emulator: the error code and HTTP status are right (InvalidParameterException, 400) but the message is only `The subnet ID '<subnet-id>' does not exist` — the whole relayed trailer `(Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: …; Proxy: null)` is missing.
Why: a client cannot tell from the message which downstream service refused the create or with which EC2 error code, so error handling that keys on `Error Code: InvalidSubnetID.NotFound` (the standard way to distinguish a missing subnet from an unusable one) never matches, and operator log scraping loses the originating request id.
Fix: the EKS CreateCluster handler's validation path — the place where the EC2 subnet lookup's refusal is converted into InvalidParameterException must render the relayed error with the SDK-v1 trailer instead of only its sentence.
Traces: ec2__eks.ekscc-create-cluster-with-nonexistent-subnet-rejected.

## Evidence
ec2__eks.ekscc-create-cluster-with-nonexistent-subnet-rejected:
  AssertionError: an unknown subnet must be refused with ('InvalidParameterException', "The subnet ID 'subnet-0558c96dc32e80000' does not exist (Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: <request-id>; Proxy: null)"); got ('InvalidParameterException', "The subnet ID 'subnet-0558c96dc32e80000' does not exist")

HTTP status (400) and error code (InvalidParameterException) match; only the message diverges. The subnet id shown is the one the request supplied and the request id is per-run — both fill the template, neither is part of it.

## Steps to Reproduce
Call eks:CreateCluster with a valid name and roleArn and resourcesVpcConfig.subnetIds = [a well-formed subnet id that names no subnet, e.g. subnet-0558c96dc32e80000]. Inspect the refusal's Error.Message: it is the bare sentence instead of the sentence plus the relayed EC2 trailer `(Service: AmazonEC2; Status Code: 400; Error Code: InvalidSubnetID.NotFound; Request ID: <id>; Proxy: null)`.
