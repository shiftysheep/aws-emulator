Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cloudfront__dynamodb__ec2__eks__kinesis__lambda__redshift-data__s3.cdk-compute-data-estate-serves-and-destroys
Issue-Key: cloudformation__cloudfront__dynamodb__ec2__eks__kinesis__lambda__redshift-data__s3.cdk-compute-data-estate-serves-and-destroys|_run_cli#14|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.cloudfront#Cloudfront2020_05_31
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.ec2#AmazonEC2 com.amazonaws.eks#AWSWesleyFrontend com.amazonaws.kinesis#Kinesis_20131202 com.amazonaws.lambda#AWSGirApiService com.amazonaws.redshiftdata#RedshiftData com.amazonaws.s3#AmazonS3
Issue-Commit: 0afdaeeb647d89249e1847441652c337744bbdb1

# REOPENS: the 25-stack CDK compute/data estate still cannot deploy — the EksAddons stack now fails creation and `cdk deploy --all` exits 1

> _Note: this issue was identified against the code base at commit `0afdaeeb647d89249e1847441652c337744bbdb1`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
REOPENS 20261220T112358Z-cloudformation-cloudfront-dynamodb-ec2-e-cloudformation-cloudfront-dynamodb-ec2-eks-kinesis-lambda-redshift.md: its fix left the call refused.

THIS BUNDLE CONTAINS 1 CAUSE.

Cause 1 of 1: a stack in the CDK compute/data estate whose resources are an EKS cluster plus its add-ons fails creation, so the whole-estate deploy is refused.
Failing check ids: cloudformation__cloudfront__dynamodb__ec2__eks__kinesis__lambda__redshift-data__s3.cdk-compute-data-estate-serves-and-destroys.
AWS: recorded behavior only — a multi-stack CDK deploy is not described by any Smithy model (the CloudFormation model exposes CreateStack/CreateChangeSet/ExecuteChangeSet/DescribeStacks; stack-event reasons are out of band). Recorded AWS behavior: `cdk deploy --all` of this 25-stack app exits 0 with every stack CREATE_COMPLETE, including the EksAddons stack, whose resources are an AWS::EKS::Cluster at Kubernetes version 1.33 with endpointPublicAccess false / endpointPrivateAccess true and four AWS::EKS::Addon resources (aws-ebs-csi-driver, coredns, kube-proxy, vpc-cni). The check then reads the cluster back as ACTIVE at version 1.33 and lists exactly those four add-ons.
Emulator: the EksAddons stack fails creation and is rolled back, and the CLI exits 1. The output tail carries the CDK CLI's fixed text "<X>  <stack-name> failed to deploy" followed by "DeploymentError: The stack named <stack-name> failed creation, it may have been rolled back"; the only variable part is the per-run stack-name suffix. The SyncBuckets / Custom::CDKBucketDeployment custom-resource failure that the reopened issue described no longer appears, so the deploy now proceeds past that point and stops on this stack instead; the estate still cannot be provisioned.
Why: the deploy is the gate for everything the check asserts, so nothing downstream is reachable — the 25 stacks' outputs, the seeded table/stream/warehouse/bucket serving assertions, the three-cluster and add-on read-backs, and the entire `cdk destroy --all` teardown phase. A client cannot provision an estate that contains an EKS cluster with managed add-ons at all, and because the stack rolls back it also cannot inspect what failed.
Fix: the CloudFormation resource providers this stack needs and the reason CloudFormation reports when one of them fails — AWS::EKS::Cluster creation and stabilization to ACTIVE (Kubernetes 1.33, private-only endpoint access) and AWS::EKS::Addon creation for the four managed add-ons — plus the stack-event failure reason, which must name the resource and the provider's own error rather than only "the stack ... failed creation".
Traces: cloudformation__cloudfront__dynamodb__ec2__eks__kinesis__lambda__redshift-data__s3.cdk-compute-data-estate-serves-and-destroys.

## Evidence
Behavioral suite replay, service heading cloudformation__cloudfront__dynamodb__ec2__eks__kinesis__lambda__redshift-data__s3: 0/1 (0%), 1 failed.

Expected (AWS): `cdk deploy --all` exits 0; all 25 stacks CREATE_COMPLETE; EksAddons' AWS::EKS::Cluster reaches ACTIVE at Kubernetes 1.33 with endpointPublicAccess=false and endpointPrivateAccess=true, and ListAddons on it returns exactly ['aws-ebs-csi-driver', 'coredns', 'kube-proxy', 'vpc-cni'].

Actual (emulator): AssertionError in the check's `_run_cli`: "`cdk deploy --all` exited 1, expected 0". Output tail:
  `X  sim2real-cad-<id>-EksAddons failed to deploy`
  `DeploymentError: The stack named sim2real-cad-<id>-EksAddons failed creation, it m...`
Everything before that in the tail is CDK construct annotations (hardcoded-AZ W3010 warnings on the TransitVpc subnets/instance and crossStackReferencesDefaultStrong on the Warehouse stack), which are warnings and not failures. `sim2real-cad-<id>` is a per-run stack-name prefix and is not part of the requirement; the requirement is that the stack reaches CREATE_COMPLETE and the CLI exits 0.

Note the difference from the reopened issue: that one failed on `sim2real-cad-<id>-SyncBuckets` with "CloudFormation did not receive a response from your Custom Resource". That failure is gone; the deploy now fails on the EksAddons stack.

## Steps to Reproduce
1. Build and boot the emulator from this checkout.
2. Bootstrap the CDK toolkit and synthesize the 25-stack compute/data estate app (parts AppRoles, CsvCatalog, SiteCdn, LogCdn, InventoryTable, Validation, Ipam, IpamExport, EbsVolume, EksNetwork, TransitVpc, EksAddons, EksCluster, EksAuto, Stream, Warehouse, WalBucket, OrdersCsv, TemplateBucket, TrainingData, SyncBuckets, FolderBucket, Frontend, Permissions, CommerceCsv) against the emulator in us-east-1.
3. Run `cdk deploy --all --require-approval never`.
4. Observe the EksAddons stack fail creation and roll back, and the CLI exit 1.
5. Expected: exit 0, all 25 stacks CREATE_COMPLETE; then DescribeCluster on the EksAddons cluster reports ACTIVE / version 1.33 / public false / private true and ListAddons returns the four managed add-ons.
6. Or replay the check id in trace_ids.
