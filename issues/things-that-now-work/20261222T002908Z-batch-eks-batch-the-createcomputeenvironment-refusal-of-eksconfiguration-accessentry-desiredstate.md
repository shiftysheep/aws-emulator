Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: batch__eks.api-mode-cluster-refuses-disabled-access-entry batch__eks.compute-environment-access-entry-disabled-on-api-mode-cluster-rejected
Issue-Key: batch__eks.api-mode-cluster-refuses-disabled-access-entry|run#17|AssertionError|assert refused == _REFUSED, f"create with desiredState DISABLED answered {refused!r}"
Issue-Key: batch__eks.compute-environment-access-entry-disabled-on-api-mode-cluster-rejected|run#18|AssertionError|assert got == ("ClientException", _DISABLED_ON_API), (
Issue-Finder-Service: com.amazonaws.eks#AWSWesleyFrontend
Issue-Trace-Services: com.amazonaws.batch#AWSBatchV20160810 com.amazonaws.eks#AWSWesleyFrontend
Issue-Commit: 7a312b5afb995269d6ffdc14076b60f8394fffbc

# batch: the CreateComputeEnvironment refusal of eksConfiguration.accessEntry desiredState DISABLED on an API-mode EKS cluster uses an emulator-authored sentence instead of AWS's

> _Note: this issue was identified against the code base at commit `7a312b5afb995269d6ffdc14076b60f8394fffbc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateComputeEnvironment

## Description
ONE net-new root cause, grounded in two behavioral checks the suite report lists under '### batch__eks' and marks neither ALREADY FILED nor OWNED by any open issue's replay key. Not a REOPENS: no fixed issue claims this refusal.

Cause 1 of 1: Batch refuses a compute environment that asks it NOT to manage an EKS access entry on a cluster whose authenticationMode is API — the correct condition, the correct error class, but the wrong message. Failing check ids: batch__eks.api-mode-cluster-refuses-disabled-access-entry, batch__eks.compute-environment-access-entry-disabled-on-api-mode-cluster-rejected.

AWS:      Smithy com.amazonaws.batch#CreateComputeEnvironment (POST /v1/createcomputeenvironment -> 200 {computeEnvironmentName, computeEnvironmentArn}) models exactly two errors: ClientException (httpError 400) and ServerException (500). Its eksConfiguration member targets EksConfiguration {eksClusterArn (required), kubernetesNamespace (required), accessEntry: EksAccessEntry}; the model documents accessEntry as 'Set desiredState to declare whether Batch manages an access entry on the cluster' and states that 'Whether the entry is provisioned on the cluster depends on the cluster's authenticationMode and the desiredState recorded for each Batch compute environment targeting the cluster' (reference: https://docs.aws.amazon.com/batch/latest/userguide/eks-access-entries.html). A cluster in authenticationMode API has no aws-auth ConfigMap, so there is no second path by which Batch could be granted in-cluster access; the create is refused 400 ClientException with the message — recorded behavior for this error class — 'EKS Access Entry desiredState cannot be DISABLED when cluster authentication mode is API. Clusters with API authentication mode require an Access Entry for Batch access.' That message is entirely FIXED text: the two sentences are constant for this condition; nothing in it is substituted from the request or from state (the mode word API and the state word DISABLED appear as part of the fixed sentence for this API-mode/DISABLED combination). The refusal leaves no compute environment (DescribeComputeEnvironments returns []) and no Batch access entry on the cluster, and the identical request with desiredState ENABLED is accepted and settles with eksConfiguration.accessEntry == {desiredState: ENABLED, status: ACTIVE}.
Emulator: the status (400) and the code (ClientException) are right, but the message is emulator-authored prose: "accessEntry desiredState DISABLED is rejected because the cluster's authenticationMode is API, and such a cluster doesn't support the aws-auth ConfigMap." Both checks compare the (code, message) pair and fail on the message alone.
Why:      the error message is part of the contract. A client — or a test, a runbook, or a log-matching alert — that keys on AWS's sentence for this refusal (and both AWS sentences, including the second one that tells the operator an access entry is REQUIRED for Batch access on an API-mode cluster) sees different text that never names the remedy, and cannot distinguish this ClientException from any other 400 Batch returns for the same operation, since the code is shared by every CreateComputeEnvironment client fault.
Fix:      the batch crate's CreateComputeEnvironment handler / its eksConfiguration validation — the refusal constructor for the DISABLED-desiredState-on-API-authenticationMode condition must emit AWS's two-sentence text verbatim under ClientException 400, and must continue to persist nothing (no compute environment, no access entry on the cluster).
Traces:   batch__eks.api-mode-cluster-refuses-disabled-access-entry (assertion: 'create with desiredState DISABLED answered ...'), batch__eks.compute-environment-access-entry-disabled-on-api-mode-cluster-rejected (assertion: 'DISABLED on an API-mode cluster answered ...').

## Evidence
[mismatch] batch__eks.compute-environment-access-entry-disabled-on-api-mode-cluster-rejected, line 247:
  assert got == ("ClientException", _DISABLED_ON_API)
  AssertionError: DISABLED on an API-mode cluster answered ('ClientException', "accessEntry desiredState DISABLED is rejected because the cluster's authenticationMode is API, and such a cluster doesn't support the aws-auth ConfigMap.")

[mismatch] batch__eks.api-mode-cluster-refuses-disabled-access-entry, line 335:
  assert refused == _REFUSED
  AssertionError: create with desiredState DISABLED answered ('ClientException', "accessEntry desiredState DISABLED is rejected because the cluster's authenticationMode is API, and such a cluster doesn't support the aws-auth ConfigMap.")

Expected (AWS), identical in both checks:
  code    ClientException (HTTP 400)
  message 'EKS Access Entry desiredState cannot be DISABLED when cluster authentication mode is API. Clusters with API authentication mode require an Access Entry for Batch access.'

Actual (emulator):
  code    ClientException (HTTP 400)  <- correct
  message "accessEntry desiredState DISABLED is rejected because the cluster's authenticationMode is API, and such a cluster doesn't support the aws-auth ConfigMap."  <- emulator-authored

The surrounding assertions of both checks (the refused create leaves no compute environment and no Batch access entry; the same create with desiredState ENABLED is accepted and reaches accessEntry {desiredState: ENABLED, status: ACTIVE}) are never reached, because the message comparison fails first.

## Steps to Reproduce
1. Boot the emulator and point boto3 ec2, iam, eks and batch clients at it.
2. Build a VPC with two subnets in two EKS-capable AZs and one security group; create an EKS cluster service role (trust eks.amazonaws.com + AmazonEKSClusterPolicy) and a node role with an instance profile (trust ec2.amazonaws.com + AmazonEKSWorkerNodePolicy).
3. eks.create_cluster(name=<n>, roleArn=<cluster role>, resourcesVpcConfig={'subnetIds': <the two subnets>, 'endpointPublicAccess': True}, accessConfig={'authenticationMode': 'API'}) and poll DescribeCluster to ACTIVE.
4. batch.create_compute_environment(computeEnvironmentName=<ce>, type='MANAGED', state='ENABLED', eksConfiguration={'eksClusterArn': <the cluster ARN>, 'kubernetesNamespace': 'sim2real-batch', 'accessEntry': {'desiredState': 'DISABLED'}}, computeResources={...}).
5. Expect ClientException 400 with the message 'EKS Access Entry desiredState cannot be DISABLED when cluster authentication mode is API. Clusters with API authentication mode require an Access Entry for Batch access.'; observe the same code with the emulator's own sentence.
6. Re-replay both check ids in trace_ids to confirm the fix.
