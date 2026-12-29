Issue-Severity: LOW
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__redshift.cfn-redshift-clustersubnetgroup-invalid-subnet-rejected
Issue-Key: cloudformation__ec2__redshift.cfn-redshift-clustersubnetgroup-invalid-subnet-rejected|run#8|AssertionError|assert got == _REJECTED, f"handler reason {got!r}, expected {_REJECTED!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: c103ef703e98527afeeb3b785d0b1a13d8e56203

# cloudformation__ec2__redshift: an EC2-minted subnet id is a zero-padded counter, so the AWS::Redshift::ClusterSubnetGroup invalid-subnet refusal reason does not match AWS's

> _Note: this issue was identified against the code base at commit `c103ef703e98527afeeb3b785d0b1a13d8e56203`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateClusterSubnetGroup

## Description
Cause 1 of 1: the subnet identifiers EC2 mints are a zero-padded counter rather than AWS's random hexadecimal suffix, so an id the emulator generated is indistinguishable from the emulator's all-zero ambient account id when it appears inside a refusal message.
AWS: the resource-handler failure reason for an AWS::Redshift::ClusterSubnetGroup naming a subnet that does not exist is 'Some input subnets in :[<subnet-id>] are invalid. (Service: Redshift, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)' with HandlerErrorCode GeneralServiceException. Fixed text: 'Some input subnets in :[…] are invalid.' plus the '(Service: Redshift, Status Code: 400, Request ID: …) (SDK Attempt Count: …)' envelope; the variable part is the subnet id from the request, which on AWS is 'subnet-' followed by 17 hexadecimal characters that carry no account digits.
Emulator: the sentence, error class and envelope are all correct, but the subnet id the emulator minted is 'subnet-' followed by a run of zeros, so the reason normalises to 'Some input subnets in :[subnet-<account>0000] are invalid.' where AWS's normalises to 'Some input subnets in :[subnet-0000000000000000] are invalid.' — the generated id literally contains the emulator's 12-digit ambient account identifier (000000000000).
Why: a client cannot treat an EC2 resource id as opaque and distinct from an account id; ids that are a predictable zero-padded counter collide with other identifiers, are guessable across runs, and make any message or ARN that embeds them ambiguous.
Fix: EC2's resource-id generator (mint 'subnet-' + 17 random hex characters, as AWS does) and the emulator's ambient account identifier, which is all zeros. Two open issues name the same two generators for other service pairs and neither carries this check: 20261122T115717Z-cloudformation-ec2-rds-ec2-generated-resource-ids-are-a-zero-padded.md and 20261113T201216Z-cloudformation-route53-the-emulator-s-ambient-aws-account-identifier-is.md.
Traces: cloudformation__ec2__redshift.cfn-redshift-clustersubnetgroup-invalid-subnet-rejected

## Evidence
[mismatch] cloudformation__ec2__redshift.cfn-redshift-clustersubnetgroup-invalid-subnet-rejected
AssertionError: handler reason ('Some input subnets in :[subnet-<account>0000] are invalid. (Service: Redshift, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'GeneralServiceException'), expected ('Some input subnets in :[subnet-0000000000000000] are invalid. (Service: Redshift, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)', 'GeneralServiceException').

The error class, status, sentence and envelope all agree; the divergence is the shape of the minted subnet id, which embeds the all-zero ambient account id instead of being 17 random hex characters.

## Steps to Reproduce
1. CreateStack with a VPC and subnets, read the minted subnet ids (they are 'subnet-' plus a zero-padded counter rather than 17 random hex characters).
2. CreateStack with an AWS::Redshift::ClusterSubnetGroup whose SubnetIds name a subnet id that does not exist; when the stack rolls back, read the resource's CREATE_FAILED ResourceStatusReason and compare the subnet id embedded in it against AWS's form.
