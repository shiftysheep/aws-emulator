Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elasticbeanstalk__elbv2.shared-alb-rule-matches-environment-cname ec2__elasticbeanstalk__elbv2.terminated-environment-removes-only-its-shared-load-balancer-rules
Issue-Key: ec2__elasticbeanstalk__elbv2.shared-alb-rule-matches-environment-cname|run#40|AssertionError|assert all(re.fullmatch(r"[a-z0-9]([a-z0-9-]*[a-z0-9])?", part) for part in labels) and (
Issue-Key: ec2__elasticbeanstalk__elbv2.terminated-environment-removes-only-its-shared-load-balancer-rules|run#17|AssertionError|assert len(admitting) == 1, (
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 3383c250df07b76a841ed504553789546f7ba33f

# ec2__elasticbeanstalk__elbv2: 2 causes — a shared-ALB environment's CNAME is published as the emulator's host:port, and the instance security group is never given ingress from the load balancer's group

> _Note: this issue was identified against the code base at commit `3383c250df07b76a841ed504553789546f7ba33f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
TWO net-new root causes on the Elastic-Beanstalk-on-a-shared-Application-Load-Balancer path. Neither failing check is marked ALREADY FILED or OWNED in this replay; a fixer must close BOTH before submitting.

=== Cause 1 of 2 — the environment's published CNAME is the emulator's own host:port rather than a DNS name. Failing check id: ec2__elasticbeanstalk__elbv2.shared-alb-rule-matches-environment-cname ===

AWS: Smithy (services/service-com-amazonaws-elasticbeanstalk-awselasticbeanstalkservice) — EnvironmentDescription$CNAME is documented "The URL to the CNAME for this environment." Recorded behavior for its form: the value is a DNS name, i.e. a dot-separated sequence of DNS labels each matching [a-z0-9]([a-z0-9-]*[a-z0-9])? , one of which is the environment's Region, and whose first label begins with the environment name ("<env-name>." or "<env-name>-"). Concretely AWS publishes <cname-prefix>.<region>.elasticbeanstalk.com. The prefix, region and host suffix are per-environment values; the requirement is the DNS-name form carrying the Region label and the environment's name.

Emulator: DescribeEnvironments reports CNAME '127.0.0.1:35295' — a host:port authority, not a DNS name: it has no Region label, its labels are numeric, and it does not begin with the environment name. AssertionError "the environment's CNAME '127.0.0.1:35295' is not a DNS name carrying the Region label" (the address and port are this environment's per-run values; the defect is the form). HTTP 200, nothing refused.

Why: the CNAME is the address a client publishes to its users and the host a shared-ALB listener rule must match. A host:port authority cannot be put in a host-header condition, cannot be CNAMEd in DNS, and cannot be compared with the rule the environment creates — the whole shared-ALB host-routing contract is unobservable.

Fix: the environment's CNAME assignment/serialization (the value stored for the environment and projected by DescribeEnvironments / DescribeEnvironmentResources and into any listener rule built from it). Related OPEN issues report the same wording family under other service headings and do NOT carry this check id: 20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md and 20261212T073213Z-elasticbeanstalk-2-net-new-causes-environment-cname-endpointurl.md; if the fix for either lands, this check's assertion is the gate for it on the shared-ALB path.

Traces: ec2__elasticbeanstalk__elbv2.shared-alb-rule-matches-environment-cname

=== Cause 2 of 2 — none of the environment instance's security groups admits the shared load balancer's security group. Failing check id: ec2__elasticbeanstalk__elbv2.terminated-environment-removes-only-its-shared-load-balancer-rules ===

AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2) — SecurityGroup$IpPermissions holds the group's inbound rules and IpPermission$UserIdGroupPairs holds the security-group/account pairs a rule allows. Recorded behavior for Elastic Beanstalk: when an environment is launched behind a shared Application Load Balancer, exactly ONE of the security groups attached to the environment's instance carries an inbound rule whose UserIdGroupPairs name the load balancer's security group, so that the balancer can reach the instance; this holds even when the instance group is customer-supplied via aws:autoscaling:launchconfiguration/SecurityGroups with DisableDefaultEC2SecurityGroup=true (Beanstalk adds the ingress to that group). The group ids are per-run values; the requirement is that one of the instance's groups admits the balancer's group.

Emulator: the environment launches, lists one instance carrying the one configured group, but DescribeSecurityGroups on that group shows no IpPermissions entry whose UserIdGroupPairs names the balancer group — AssertionError "0 of the instance's 1 groups admit the load balancer's group". HTTP 200, nothing refused.

Why: a client that audits or depends on the balancer-to-instance ingress sees a fleet the shared balancer provably cannot reach; nothing in the API reports that the environment's wiring is incomplete, and security tooling reading the instance group draws the opposite conclusion from AWS.

Fix: the shared-load-balancer environment provisioning path — when it binds the environment's instances to the shared balancer's target group it must author the inbound rule on the environment's instance security group(s) that admits the balancer's security group, and that rule must be visible in the EC2 security-group state DescribeSecurityGroups projects.

Traces: ec2__elasticbeanstalk__elbv2.terminated-environment-removes-only-its-shared-load-balancer-rules

## Evidence
Suite report (Total: 215/245; ### ec2__elasticbeanstalk__elbv2 3/5 (60%), 2 failed):

Cause 1 — #### [mismatch] ec2__elasticbeanstalk__elbv2.shared-alb-rule-matches-environment-cname
  check line 391: assert all(re.fullmatch(r"[a-z0-9]([a-z0-9-]*[a-z0-9])?", part) for part in labels) and (ctx.region in labels)
  AssertionError: the environment's CNAME '127.0.0.1:35295' is not a DNS name carrying the Region label
  Expected (AWS): a DNS name of DNS labels with the Region as one label and the environment name leading the first label (AWS publishes <prefix>.<region>.elasticbeanstalk.com).
  Actual (emulator): CNAME = '<emulator-host>:<emulator-port>' (this run: '127.0.0.1:35295'). HTTP 200, no error code.

Cause 2 — #### [mismatch] ec2__elasticbeanstalk__elbv2.terminated-environment-removes-only-its-shared-load-balancer-rules
  check line 358: assert len(admitting) == 1
  AssertionError: 0 of the instance's 1 groups admit the load balancer's group
  Expected (AWS): exactly one of the groups on the environment's instance has an IpPermissions entry whose UserIdGroupPairs contains the shared balancer's security group id.
  Actual (emulator): the instance carries the one configured group and that group has no such UserIdGroupPairs entry. HTTP 200, no error code. Everything earlier in that check passes: the environment adds exactly one host-header rule to the shared listener forwarding to one target group in the environment's VPC, and lists one instance.

## Steps to Reproduce
Boot the emulator and point botocore clients (ec2, elasticbeanstalk, elbv2, iam) at it.
1. Create a VPC with two subnets, an instance security group, a balancer security group, the Beanstalk service role and an instance profile.
2. elbv2.create_load_balancer (application, the two subnets, the balancer group) + create_listener with a fixed-response default action.
3. eb.create_environment with Tier web, aws:elasticbeanstalk:environment/LoadBalancerType=application + LoadBalancerIsShared=true, aws:elbv2:loadbalancer/SharedLoadBalancer=<alb arn>, aws:autoscaling:asg Min=Max=1, aws:autoscaling:launchconfiguration/SecurityGroups=<instance-group> with DisableDefaultEC2SecurityGroup=true, aws:ec2:vpc VPCId/Subnets/ELBSubnets; wait for Status Ready.
4. Cause 1: read DescribeEnvironments(...)['Environments'][0]['CNAME'] — observe a host:port authority instead of a DNS name whose labels include the Region and whose first label starts with the environment name.
5. Cause 2: instance = describe_environment_resources(...)['EnvironmentResources']['Instances'][0]['Id']; groups = ec2.describe_instances(InstanceIds=[instance])...['SecurityGroups']; ec2.describe_security_groups(GroupIds=[g['GroupId'] for g in groups]) — observe no IpPermissions entry whose UserIdGroupPairs names the shared balancer's security group.
Then re-replay both check ids in trace_ids.
