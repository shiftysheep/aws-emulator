Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudwatch__ec2__elbv2__opensearch.e2e-diagnose-alb-opensearch-stale-targets-with-alarm-config
Issue-Key: cloudwatch__ec2__elbv2__opensearch.e2e-diagnose-alb-opensearch-stale-targets-with-alarm-config|_poll#9|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.cloudwatch#GraniteServiceVersion20100801
Issue-Trace-Services: com.amazonaws.cloudwatch#GraniteServiceVersion20100801 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10 com.amazonaws.opensearch#AmazonOpenSearchService
Issue-Commit: 08bd3cd7bf18abb4aa3f1ef83202fa0514528300

# cloudwatch__ec2__elbv2__opensearch: the ALB-fronted VPC OpenSearch diagnosis lifecycle never reaches a verdict — the CloudFormation deploy of the estate never settles within the replay budget

> _Note: this issue was identified against the code base at commit `08bd3cd7bf18abb4aa3f1ef83202fa0514528300`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: the deploy-fronted end-to-end lifecycle that stands up a VPC OpenSearch domain behind an internal ALB with IP target groups and an AWS/ApplicationELB UnHealthyHostCount alarm never reaches a verdict. The replay is killed by the harness budget with no API-level assertion ever reached, i.e. the very first phase — CreateStack followed by polling DescribeStacks for a terminal stack status — does not settle. Nothing downstream of it (the alarm-configuration read, DescribeTargetHealth, DescribeDomain, DescribeNetworkInterfaces diagnosis trajectory, the restore and the destroy) is ever exercised.

Failing check ids for this cause: cloudwatch__ec2__elbv2__opensearch.e2e-diagnose-alb-opensearch-stale-targets-with-alarm-config.

AWS: recorded behavior only for the timing; the recording shows CreateStack on this template reaching CREATE_COMPLETE and DescribeStacks then publishing all eight Outputs (VpcId, DomainName, DomainEndpoint, AlbDnsName, AlbArn, DashboardsTgArn, ApiTgArn, AlarmName), after which DescribeAlarms serves the deployed AWS::CloudWatch::Alarm with Namespace 'AWS/ApplicationELB', MetricName 'UnHealthyHostCount', Statistic 'Maximum', Period 60, EvaluationPeriods 2, Threshold 0, ComparisonOperator 'GreaterThanThreshold', TreatMissingData 'breaching'. The template's resources are AWS::EC2::VPC/Subnet/SecurityGroup/SecurityGroupIngress, AWS::OpenSearchService::Domain (VPCOptions, EBS gp3, encryption at rest, node-to-node encryption, EnforceHTTPS, AdvancedSecurityOptions with an internal user database), AWS::ElasticLoadBalancingV2::LoadBalancer/TargetGroup/Listener/ListenerRule and AWS::CloudWatch::Alarm.

Emulator: the replay produced no HTTP-level assertion failure at all — it was terminated as "Check timed out after 60.0s" while still inside the deploy phase, so no terminal stack status was ever observed and no Outputs were read. Hypothesis: the AWS::OpenSearchService::Domain resource in VPCOptions form is the member that never settles, so the stack never leaves CREATE_IN_PROGRESS; this is the same stall the open issues 20261220T125756Z-opensearch-2-net-new-causes-a-vpc-domain.md ("a VPC domain is never observed active (DescribeDomain serves no Processing)"), 20261221T122854Z-firehose-opensearch-a-created-opensearch-domain-is-never.md and 20261220T053438Z-logs-opensearch-a-just-created-domain-is-not.md report for a directly-created domain, and 20261222T123209Z-ec2-elbv2-opensearch-the-cloudformation-created-internal-alb.md reports for the ALB side of a comparable stack. None of those issues carries this check's replay key and the suite did not mark it owned, so it is filed here; a fixer closing any of them should re-replay this check id rather than assume it is covered.

Why: a client cannot deploy this estate at all. CreateStack is accepted but the stack never becomes usable, so every read a deployment consumer makes next — DescribeStacks Outputs, DescribeAlarms on the deployed alarm, DescribeTargetHealth on the IP target groups, DescribeDomain for the VPC endpoint, DescribeNetworkInterfaces for the domain ENIs — has nothing to operate on, and the stack is left stranded because the destroy path never runs either.

Fix: the CloudFormation provisioning path for this template's resource set and, most likely, the AWS::OpenSearchService::Domain provisioner's settle-to-ACTIVE transition that the stack's CREATE_COMPLETE waits on, plus whatever state DescribeStacks reads the stack status from. See the related issue files cited above under Traces for the sibling symptom on the direct-API path.

Traces: cloudwatch__ec2__elbv2__opensearch.e2e-diagnose-alb-opensearch-stale-targets-with-alarm-config. Related open issues naming the same surface: 20261220T125756Z-opensearch-2-net-new-causes-a-vpc-domain.md, 20261222T123209Z-ec2-elbv2-opensearch-the-cloudformation-created-internal-alb.md.

## Evidence
Replay of cloudwatch__ec2__elbv2__opensearch.e2e-diagnose-alb-opensearch-stale-targets-with-alarm-config:

  Error: Check timed out after 60.0s

No traceback and no assertion message were produced: the replay never got past the deploy phase. The check's own structure places CreateStack and the DescribeStacks poll (for CREATE_COMPLETE / CREATE_FAILED / ROLLBACK_COMPLETE / ROLLBACK_FAILED / GONE) first, before any of its five phases can assert anything; on a terminal-but-failed stack it would instead have raised "stack <name> reached '<status>'; failed resources [...]" from DescribeStackEvents, and that message never appeared, so the stack was still non-terminal when the replay ended.

Expected (AWS): CreateStack is accepted, the stack reaches CREATE_COMPLETE, and DescribeStacks publishes exactly the eight Outputs {VpcId, DomainName, DomainEndpoint, AlbDnsName, AlbArn, DashboardsTgArn, ApiTgArn, AlarmName} with DomainName equal to the run token and AlarmName equal to '<token>-unhealthy-hosts'; DescribeAlarms then serves that alarm with Namespace 'AWS/ApplicationELB', MetricName 'UnHealthyHostCount', Statistic 'Maximum', Period 60, EvaluationPeriods 2, Threshold 0, ComparisonOperator 'GreaterThanThreshold', TreatMissingData 'breaching'.

Actual (emulator): no terminal stack status is ever observed; the lifecycle is cut off in the deploy phase. The run token, generated resource names and the 60s budget value are per-run values and are not part of the requirement — the requirement is that CreateStack on this resource set settles to a terminal status and publishes its Outputs.

## Steps to Reproduce
1. cloudformation CreateStack with the template for an internal ALB-fronted VPC OpenSearch estate: AWS::EC2::VPC (10.80.0.0/16) with three subnets and two security groups, AWS::OpenSearchService::Domain (OpenSearch_2.11, t3.small.search x1, EBS gp3 10 GiB, VPCOptions on one private subnet, EncryptionAtRest + NodeToNodeEncryption enabled, DomainEndpointOptions EnforceHTTPS, AdvancedSecurityOptions with an internal user database), AWS::ElasticLoadBalancingV2::LoadBalancer (internal, application) with two TargetType 'ip' target groups registering 10.80.4.37 and 10.80.8.112, an HTTP listener plus a path-pattern ListenerRule, and an AWS::CloudWatch::Alarm on AWS/ApplicationELB UnHealthyHostCount dimensioned by TargetGroupFullName and LoadBalancerFullName.
2. Poll cloudformation DescribeStacks for a terminal StackStatus (CREATE_COMPLETE, CREATE_FAILED, ROLLBACK_COMPLETE, ROLLBACK_FAILED) — no terminal status is reached; the stack stays non-terminal and the replay is cut off by its budget.
3. Because step 2 never completes, DescribeStacks Outputs, cloudwatch DescribeAlarms on '<token>-unhealthy-hosts', elbv2 DescribeTargetGroups/DescribeTargetHealth, opensearch DescribeDomain and ec2 DescribeNetworkInterfaces are never reached, and DeleteStack never runs.
