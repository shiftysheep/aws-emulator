Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves
Issue-Key: cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves|run#20|AssertionError|assert (host, path) == (urlsplit(registry_url).netloc, repo), (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecr#AmazonEC2ContainerRegistry_V20150921 com.amazonaws.lambda#AWSGirApiService com.amazonaws.sqs#AmazonSQS
Issue-Commit: 50259ecb41579669d9f749649fa38e23c2651277

# cloudformation__ecr__lambda__sqs: a stack-published RepositoryUri names a host that is not the registry's own address

> _Note: this issue was identified against the code base at commit `50259ecb41579669d9f749649fa38e23c2651277`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeRepositories

## Description
Cause 1 of 1: the ECR repository address a CloudFormation stack output publishes does not agree with the address the registry is actually served on.

AWS: Smithy (ECR) — Repository.repositoryUri is documented as "The URI for the repository. You can use this URI for container image push and pull operations", and Repository.repositoryName carries @length 2..256 @pattern `^[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*(\/[a-z0-9]+((\.|_|__|-+)[a-z0-9]+)*)*$`. The URI is exactly `<registry host>/<repositoryName>`, where `<registry host>` is the same host the registry publishes for itself (the host of GetAuthorizationToken's proxyEndpoint / DescribeRegistry's endpoint). A docker client that authenticates against the registry endpoint and then pushes to the repositoryUri therefore reaches the same registry; Fn::GetAtt RepositoryUri on AWS::ECR::Repository carries that same value into the stack's outputs.

Emulator: the RepositoryUri a settled stack publishes has a host that is NOT the registry's announced host — the replay read `000000000000.dkr.ecr.us-west-2.localhost:44031/<repositoryName>`, whose netloc differs from the registry URL the same run obtained from the service. The account id, region and port are per-run values; the requirement being broken is that the two addresses must be the same host and that the path must be exactly `/<repositoryName>`.

Why: a client that logs in to the registry and then pushes or pulls at the published RepositoryUri is sent to a host it never authenticated against (and, in this environment, one it cannot reach). Every image-build pipeline that reads the stack output and feeds it to `docker push` breaks, with no error from CloudFormation or ECR to explain it.

Fix: the address ECR mints for Repository.repositoryUri — it must be derived from the same registry host the service announces for itself, not composed independently — and the AWS::ECR::Repository handler's RepositoryUri attribute that the stack output serializes.

Traces: cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves

## Evidence
From the behavioral replay output:

`AssertionError: RepositoryUri '000000000000.dkr.ecr.us-west-2.localhost:44031/sim2real-cfnaddr-repo-<suffix>' is not <registry host>/sim2real-cfnaddr-repo-<suffix>`

Expected: `(host, path) == (urlsplit(<registry url the service published>).netloc, <repositoryName>)`.
Actual: the repositoryUri's netloc is not the registry URL's netloc.

The account id, region, port and the generated repository-name suffix shown above are per-run values filling the template; the divergence is that the repositoryUri host and the registry host disagree.

## Steps to Reproduce
1. git_clone() and run_behavioral_suite().
2. Re-replay cloudformation__ecr__lambda__sqs.deploy-repository-queue-and-function-url-outputs-are-the-addresses-each-service-serves.
3. CreateStack with an AWS::ECR::Repository and an Output of Fn::GetAtt <Repo>.RepositoryUri; wait for CREATE_COMPLETE.
4. Read the stack output, and read the registry's own address from the ECR service (GetAuthorizationToken proxyEndpoint / DescribeRepositories repositoryUri).
5. Compare: the output's host is not the registry's host, where AWS publishes `<registry host>/<repositoryName>` for both.
