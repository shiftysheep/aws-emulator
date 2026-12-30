Issue-Severity: MEDIUM
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# cloudformation__redshift: ClusterSubnetGroupNotFoundFault lower-cases the subnet group name in its message

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeClusterSubnetGroups

## Description
Cause 1 of 1: the ClusterSubnetGroupNotFoundFault message echoes a lower-cased subnet group name instead of the name as it was created/requested.
AWS: after the stack that owns an AWS::Redshift::ClusterSubnetGroup is deleted, describing the group is refused ClusterSubnetGroupNotFoundFault with the message "Cluster Subnet group '<clusterSubnetGroupName>' not found." — the fixed text is that sentence and <clusterSubnetGroupName> is the name as supplied by the caller/as minted by CloudFormation, preserving its case (here a CloudFormation-minted name of the form <StackName>-<LogicalId>-<suffix>, whose logical-id and suffix segments are upper-case).
Emulator: it serves the same error code and sentence but with the name folded to lower case — '<stackname>-subnetgroup-<suffix>' where the requested name was '<StackName>-SubnetGroup-<SUFFIX>'.
Why: a client that correlates the refusal back to the resource it asked about (or asserts on the echoed identifier) gets a name that does not match the one it passed and that no subsequent call will resolve.
Fix: the Redshift subnet-group lookup/error path — it must echo the requested identifier verbatim rather than the normalised key it looks up.
Traces: the failing check id below.

## Evidence
cloudformation__redshift.cfn-redshift-clustersubnetgroup-round-trip-and-delete — AssertionError: expected ('ClusterSubnetGroupNotFoundFault', "Cluster Subnet group '<StackName>-SubnetGroup-D039BCA0E932' not found."), got ('ClusterSubnetGroupNotFoundFault', "Cluster Subnet group '<stackname>-subnetgroup-d039bca0e932' not found.") — same code and sentence, the name folded to lower case.

## Steps to Reproduce
Replay the behavioral suite and re-run the check id in trace_ids: deploy a stack containing an AWS::Redshift::ClusterSubnetGroup with a CloudFormation-minted (mixed-case) name, delete the stack, then call DescribeClusterSubnetGroups with that exact name and compare the error message's echoed identifier against the name passed.
