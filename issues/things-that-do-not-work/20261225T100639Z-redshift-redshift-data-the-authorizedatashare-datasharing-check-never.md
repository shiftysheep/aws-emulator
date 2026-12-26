Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: redshift__redshift-data.authorize-datashare-rejects-consumer-until-sql-grant
Issue-Key: redshift__redshift-data.authorize-datashare-rejects-consumer-until-sql-grant|_association#37|Timeout|time.sleep(2)
Issue-Finder-Service: com.amazonaws.redshift#RedshiftServiceVersion20121201
Issue-Trace-Services: com.amazonaws.redshift#RedshiftServiceVersion20121201 com.amazonaws.redshiftdata#RedshiftData
Issue-Commit: 676163814462287201c06122e3ca2bde8861b6b4

# redshift__redshift-data: the AuthorizeDataShare datasharing check never completes — a cluster created for it never reaches an observable 'available' status, so no datashare call is ever reached

> _Note: this issue was identified against the code base at commit `676163814462287201c06122e3ca2bde8861b6b4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
AuthorizeDataShare

## Description
Cause 1 of 1: the cross-service datasharing check cannot make forward progress against the emulator — it is cut off by its runner budget while still polling, so none of the AuthorizeDataShare refusals or authorizations it exists to exercise are ever evaluated. Failing check id: redshift__redshift-data.authorize-datashare-rejects-consumer-until-sql-grant.

AWS: recorded behavior only for the stall itself — the check carries no fixture step and the emulator returned no error, it returned nothing in time. The behavior the check encodes, and which AWS performs, is: after CreateCluster(ClusterType=single-node, NodeType=ra3.large, ManageMasterPassword=true) the cluster becomes DescribeClusters ClusterStatus='available' and publishes a ClusterNamespaceArn of the form arn:<partition>:redshift:<region>:<account>:namespace:<uuid>; a datashare is then created through the Data API, and AuthorizeDataShare refuses a malformed consumer with HTTP 400 InvalidParameterValue / 'The consumer identifier isn't valid.' and an un-granted account with HTTP 400 InvalidDataShareFault / "The data share isn't available because it doesn't exist." (both messages are fixed text, no request-derived parts), and after a SQL GRANT moves that consumer from PENDING_AUTHORIZATION to AUTHORIZED with ProducerAllowedWrites=false. Smithy (com-amazonaws-redshift-redshiftserviceversion20121201): AuthorizeDataShare input DataShareArn (required), ConsumerIdentifier (required), AllowWrites; output DataShare with DataShareAssociations; only modelled error InvalidDataShareFault (awsQueryError InvalidDataShareFault, httpError 400) — InvalidParameterValue is a service-common refusal, so its code/status/message come from the recording.

Emulator: the check ends with 'Check timed out after 60.0s' having produced no response for the sequence to assert on. Hypothesis: the stall is the cluster-availability poll — the check's only unbounded wait before any datashare call is _until_cluster(rs, cluster, 'available'), which polls DescribeClusters until ClusterStatus=='available'; the emulator is independently reported not to take a freshly created cluster to that status. Whatever the stalling step, the emulator serves the whole sequence, so the stall is the emulator's.

Why: a client that follows the documented CreateCluster -> wait-for-available -> use-the-cluster sequence never leaves the wait, so every datasharing workflow built on a newly created producer cluster hangs instead of completing or failing. Nothing downstream — the namespace ARN shape, the two AuthorizeDataShare refusals, the PENDING_AUTHORIZATION -> AUTHORIZED transition and its producer-side read — is reachable or verifiable at all; the service looks neither working nor broken, it looks hung.

Fix: the CreateCluster handler and the cluster lifecycle state that drives DescribeClusters' ClusterStatus — a created cluster must progress to 'available' within a client's read sequence. If the stall is instead in the Data API statement the check runs next (CREATE DATASHARE via ExecuteStatement/DescribeStatement), it belongs in that statement-execution path; a fixer should re-replay the check to see which poll it now clears.

Note: open issue 20261224T085735Z-redshift-a-new-cluster-never-becomes-observably-available.md reports a new cluster never becoming observably 'available' under service 'redshift' and owns five usage-limit checks. It does NOT carry this check's replay key and is filed under a different service heading, so this is filed separately rather than assumed covered; if that issue's fix also clears this check, re-replaying the id below will show it.

Traces: redshift__redshift-data.authorize-datashare-rejects-consumer-until-sql-grant (mismatch, 'Check timed out after 60.0s').

## Evidence
Failing check redshift__redshift-data.authorize-datashare-rejects-consumer-until-sql-grant:

Error: Check timed out after 60.0s

The check's ordering (from the replayed source) puts these emulator calls before any datashare assertion: ec2 DescribeAvailabilityZones / CreateVpc / CreateSubnet, redshift DescribeOrderableClusterOptions, CreateClusterSubnetGroup, CreateCluster, then _until_cluster(rs, cluster, 'available') which loops DescribeClusters until ClusterStatus=='available' (its own budget is 1500 s, far beyond the runner's), then DescribeClusters for ClusterNamespaceArn, then Data API ExecuteStatement 'CREATE DATASHARE consumerforms' polled via DescribeStatement. The budget expires inside that sequence, so the assertions the check exists for are never reached:
  - expected ('InvalidParameterValue', "The consumer identifier isn't valid.") for AuthorizeDataShare(ConsumerIdentifier='12345')
  - expected ('InvalidDataShareFault', "The data share isn't available because it doesn't exist.") for AuthorizeDataShare against an account never granted the share
  - expected association Status 'PENDING_AUTHORIZATION' after GRANT USAGE ON DATASHARE ... TO ACCOUNT, then ('AUTHORIZED', False) from AuthorizeDataShare and 'AUTHORIZED' from DescribeDataSharesForProducer, for both the bare account id and its DataCatalog/<account> form
None of these produced a mismatch — no response was obtained for any of them.

Smithy: AuthorizeDataShare declares InvalidDataShareFault at httpError 400 / awsQueryError InvalidDataShareFault and returns a DataShare carrying DataShareAssociations; the InvalidParameterValue refusal is service-common and taken from the recording. Per-run values in this check (vpc/subnet ids, cluster and share names, the namespace uuid, the account id) are environment-specific and are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator; point boto3 redshift, redshift-data and ec2 clients at it.
2. Create a VPC (10.62.0.0/16) and one subnet (10.62.4.0/24) in an availability zone that DescribeOrderableClusterOptions(NodeType='ra3.large') offers, then CreateClusterSubnetGroup over that subnet.
3. CreateCluster(ClusterIdentifier=<name>, ClusterType='single-node', NodeType='ra3.large', MasterUsername='shareowner', ManageMasterPassword=True, DBName='dev', ClusterSubnetGroupName=<group>, PubliclyAccessible=False).
4. Poll DescribeClusters(ClusterIdentifier=<name>) for ClusterStatus=='available'. Observe it does not reach 'available' within a client's read sequence, so the poll never returns.
5. Because step 4 never returns, the rest is unreachable: ExecuteStatement 'CREATE DATASHARE consumerforms', then AuthorizeDataShare with ConsumerIdentifier='12345' (AWS: 400 InvalidParameterValue, "The consumer identifier isn't valid."), AuthorizeDataShare with the un-granted account (AWS: 400 InvalidDataShareFault, "The data share isn't available because it doesn't exist."), then GRANT USAGE ON DATASHARE ... TO ACCOUNT '<account>' and AuthorizeDataShare again (AWS: association Status 'AUTHORIZED', ProducerAllowedWrites false, also visible through DescribeDataSharesForProducer).
6. Re-replay redshift__redshift-data.authorize-datashare-rejects-consumer-until-sql-grant and confirm it now progresses past the availability poll and evaluates the AuthorizeDataShare assertions.
