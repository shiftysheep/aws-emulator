Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ec2__redshift.cfn-redshift-clustersubnetgroup-round-trip-and-delete
Issue-Key: redshift|DescribeClusterSubnetGroups|ClusterSubnetGroupNotFoundFault
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Commit: 441cb91ec7a9446989755e29c04c9a79a9c37f91

# cloudformation__redshift: the ClusterSubnetGroupNotFoundFault message still echoes a lower-cased subnet group name instead of the name as requested

> _Note: this issue was identified against the code base at commit `441cb91ec7a9446989755e29c04c9a79a9c37f91`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusterSubnetGroups

## Description
Cause 1 of 1: ClusterSubnetGroupNotFoundFault echoes a case-folded subnet group name in its message instead of the identifier the caller passed.
AWS: Smithy: DescribeClusterSubnetGroups models ClusterSubnetGroupNotFoundFault (client error, HTTP 400, awsQueryError code 'ClusterSubnetGroupNotFoundFault'). After the stack owning an AWS::Redshift::ClusterSubnetGroup is deleted, describing that group by name is refused with the message "Cluster Subnet group '<clusterSubnetGroupName>' not found." — the sentence is fixed text and <clusterSubnetGroupName> is the single variable part, taken verbatim from the request (here a CloudFormation-minted name of the form <StackName>-<LogicalId>-<suffix>, whose logical-id and suffix segments are upper-case).
Emulator: the same code and sentence are served, but with the name folded to lower case: the request asked for '<StackName>-SubnetGroup-<SUFFIX>' and the message names '<stackname>-subnetgroup-<suffix>'.
Why: a client that correlates the refusal back to the resource it asked about, or asserts on / logs the echoed identifier, gets a name it never passed and that no subsequent call resolves; a CloudFormation-minted mixed-case name is unrecoverable from the error.
Fix: the Redshift subnet-group lookup/error path in the redshift service crate — the refusal must interpolate the requested identifier verbatim rather than the normalised key it looked up.
Related open issues that do NOT cover this failing check (neither is marked OWNED-by for it in the replay report, and they disagree on the direction of the fold): 20261229T151314Z-cloudformation-redshift-clustersubnetgroupnotfoundfault-lower-cases-the-subnet-group.md describes the same case-folding, and 20261228T024058Z-redshift-cluster-subnet-group-identifiers-are-not-lower.md asserts the opposite normalisation; whichever is adopted, the message's echoed identifier must match the request.
Traces: the failing check id below.

## Evidence
cloudformation__ec2__redshift.cfn-redshift-clustersubnetgroup-round-trip-and-delete (mismatch), listed under the suite's '### cloudformation__redshift' heading:
  expected: ('ClusterSubnetGroupNotFoundFault', "Cluster Subnet group '<StackName>-SubnetGroup-<SUFFIX>' not found.")
  actual:   ('ClusterSubnetGroupNotFoundFault', "Cluster Subnet group '<stackname>-subnetgroup-<suffix>' not found.")
Same error code and same fixed sentence; only the variable part — the name, which must come from the request — is folded to lower case. (The concrete stack-minted name is this run's value; the defect is the fold.)

## Steps to Reproduce
1. Boot the emulator. CreateStack with a template containing an AWS::Redshift::ClusterSubnetGroup whose name is CloudFormation-minted (mixed case, <StackName>-<LogicalId>-<suffix>), over subnets created by EC2 in the stack.
2. Wait for CREATE_COMPLETE, then DeleteStack and wait for DELETE_COMPLETE.
3. Call DescribeClusterSubnetGroups(ClusterSubnetGroupName=<that exact mixed-case name>) and compare the ClusterSubnetGroupNotFoundFault message's quoted identifier with the name passed: the emulator returns it lower-cased.
4. Re-replay cloudformation__ec2__redshift.cfn-redshift-clustersubnetgroup-round-trip-and-delete.
