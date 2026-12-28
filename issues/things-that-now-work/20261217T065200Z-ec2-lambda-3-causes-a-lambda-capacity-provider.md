Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__lambda.capacity-provider-explicit-tags-land-on-launched-instances-volumes-and-enis ec2__lambda.capacity-provider-naming-a-deleted-subnet-rejected ec2__lambda.client-connect-handler-naming-a-deleted-function-rejected
Issue-Key: ec2__lambda.capacity-provider-explicit-tags-land-on-launched-instances-volumes-and-enis|_poll#42|AssertionError|raise AssertionError(f"{what} not reached in {timeout_s:.0f}s; last read {value!r}")
Issue-Key: ec2__lambda.capacity-provider-naming-a-deleted-subnet-rejected|_refusal#31|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: ec2__lambda.client-connect-handler-naming-a-deleted-function-rejected|_refusal#25|AssertionError|raise AssertionError(f"the call was expected to be refused but succeeded: {result!r}")
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.lambda#AWSGirApiService
Issue-Commit: c5e27df55e9d73157e80501985ef2547d59981df

# ec2__lambda: 3 causes — a Lambda capacity provider launches no instances, a deleted subnet is accepted, and a client-connect handler naming a deleted function is accepted

> _Note: this issue was identified against the code base at commit `c5e27df55e9d73157e80501985ef2547d59981df`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCapacityProvider

## Description
Three net-new causes where EC2-backed Lambda capacity and a VPC client-connect handler accept or silently do nothing.

Cause 1 of 3: a capacity provider never launches a managed instance, so nothing is tagged.
AWS: recorded behavior only — a Lambda capacity provider with an InstanceRequirements and VpcConfig launches managed EC2 instances in the provider's subnet, and the provider's explicit tags land on the launched instances, their volumes and their ENIs.
Emulator: no instance ever appeared — DescribeInstances in the provider's subnet answered [] for the whole 27 s poll.
Why: nothing can verify instance/volume/ENI tagging, and a client that waits for provider capacity waits forever.
Fix: the capacity-provider state machine and its EC2 launch path (instance, volume and ENI creation plus tag propagation).
Traces: ec2__lambda.capacity-provider-explicit-tags-land-on-launched-instances-volumes-and-enis

Cause 2 of 3: CreateCapacityProvider naming a deleted subnet is accepted.
AWS: recorded behavior only — a VpcConfig.SubnetIds entry that names a subnet that no longer exists is refused at create time (InvalidParameterValueException, HTTP 400; the message's variable part is the offending subnet id).
Emulator: accepted with HTTP 202 and answered a provider in State 'Pending' carrying the dead subnet id.
Fix: CreateCapacityProvider input validation (resolve each SubnetId against EC2 before accepting).
Traces: ec2__lambda.capacity-provider-naming-a-deleted-subnet-rejected

Cause 3 of 3: a client-connect handler naming a deleted Lambda function is accepted.
AWS: recorded behavior only — configuring a Client VPN client-connect handler whose LambdaFunctionArn names a function that has been deleted is refused (HTTP 400, an InvalidParameterValue-class error naming the function ARN).
Emulator: answered `{'Return': True}` with HTTP 200.
Fix: the client-connect-handler validation on the EC2 endpoint-modify path (resolve the Lambda ARN).
Traces: ec2__lambda.client-connect-handler-naming-a-deleted-function-rejected

Why (2 and 3): configuration that AWS rejects is persisted, so the resource reads healthy while the data path can never work.

## Evidence
Cause 1 — AssertionError: a managed instance in the provider's subnet not reached in 27s; last read [].
Cause 2 — AssertionError: expected a refusal, but the call succeeded: {... 'CapacityProvider': {'CapacityProviderArn': 'arn:aws:lambda:us-west-2:<account>:capacity-provider/<name>', 'State': 'Pending', 'VpcConfig': {'SubnetIds': ['subnet-0000000000000009a'], ...}}} (HTTP 202).
Cause 3 — AssertionError: the call was expected to be refused but succeeded: {'Return': True, ... 'HTTPStatusCode': 200}.

## Steps to Reproduce
1. CreateCapacityProvider with a VpcConfig in a live subnet and explicit tags; poll DescribeInstances/DescribeVolumes/DescribeNetworkInterfaces for the provider's managed instance — AWS launches one and propagates the tags.
2. Delete a subnet, then CreateCapacityProvider naming it — AWS: 400.
3. Delete a Lambda function, then configure it as a Client VPN client-connect handler — AWS: 400.
