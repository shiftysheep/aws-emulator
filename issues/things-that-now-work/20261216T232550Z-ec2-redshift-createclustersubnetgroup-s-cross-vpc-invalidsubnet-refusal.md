Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__redshift.cluster-subnet-group-with-subnets-of-two-vpcs-rejected
Issue-Key: ec2__redshift.cluster-subnet-group-with-subnets-of-two-vpcs-rejected|run#18|AssertionError|assert got == want, f"subnets of two VPCs answered {got!r}, expected {want!r}"
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 3724f34bf9b53752bedffa9a38f8cf36322ca85e

# ec2__redshift: CreateClusterSubnetGroup's cross-VPC InvalidSubnet refusal uses the emulator's own wording and never names the two conflicting subnet ids

> _Note: this issue was identified against the code base at commit `3724f34bf9b53752bedffa9a38f8cf36322ca85e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateClusterSubnetGroup

## Description
Cause 1 of 1: the InvalidSubnet message for a subnet group spanning two VPCs is not AWS's message and identifies no subnet.
  AWS: Smithy: CreateClusterSubnetGroup takes a required SubnetIds (SubnetIdentifierList) and models InvalidSubnet (client error, httpError 400, awsQueryError code InvalidSubnet). When the supplied subnets are not all in one VPC, AWS refuses with 400 InvalidSubnet and the message "Input subnet <subnet-a> and <subnet-b> are not in common VPC." — the fixed text is "Input subnet ", " and ", " are not in common VPC.", and the two variable parts are the ids of the conflicting subnets taken from the request's SubnetIds.
  Emulator: the code is correct (InvalidSubnet) but the message is 'The requested subnet is not valid, or not all of the subnets are in the same VPC.' — wholly different fixed text, and it names no subnet at all, so the two disjunct causes it runs together ('not valid' vs 'not in the same VPC') cannot be told apart either.
  Why: a caller handed a long SubnetIds list learns only that something is wrong, not WHICH subnets conflict, so it cannot repair the request without re-deriving every subnet's VPC itself; a client that matches or surfaces AWS's wording reports text no AWS caller ever sees.
  Fix: the CreateClusterSubnetGroup handler's InvalidSubnet refusal — emit AWS's fixed text and interpolate the ids of the two subnets whose VPCs differ.
  Traces: ec2__redshift.cluster-subnet-group-with-subnets-of-two-vpcs-rejected

## Evidence
"AssertionError: subnets of two VPCs answered ('InvalidSubnet', 'The requested subnet is not valid, or not all of the subnets are in the same VPC.'), expected ('InvalidSubnet', 'Input subnet subnet-<a> and subnet-<b> are not in common VPC.')" — check_ec2__redshift_cluster_subnet_group_with_subnets_of_two_vpcs_rejected.py line 113. The error code and the 400 status match; only the message diverges, and the emulator's message carries neither subnet id.

## Steps to Reproduce
1. Via EC2, create two VPCs and one subnet in each.
2. Call redshift CreateClusterSubnetGroup(ClusterSubnetGroupName=<name>, Description=<text>, SubnetIds=[<subnet in VPC 1>, <subnet in VPC 2>]).
3. The call is refused 400 InvalidSubnet, but with the message 'The requested subnet is not valid, or not all of the subnets are in the same VPC.' instead of 'Input subnet <first subnet id> and <second subnet id> are not in common VPC.'
