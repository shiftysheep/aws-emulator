Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elasticbeanstalk__elbv2.shared-alb-rule-matches-environment-cname ec2__elasticbeanstalk__elbv2.terminated-environment-removes-only-its-shared-load-balancer-rules
Issue-Key: ec2__elasticbeanstalk__elbv2.shared-alb-rule-matches-environment-cname|run#40|AssertionError|assert all(re.fullmatch(r"[a-z0-9]([a-z0-9-]*[a-z0-9])?", part) for part in labels) and (
Issue-Key: ec2__elasticbeanstalk__elbv2.terminated-environment-removes-only-its-shared-load-balancer-rules|run#17|AssertionError|assert len(admitting) == 1, (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 3383c250df07b76a841ed504553789546f7ba33f

# ec2__elasticbeanstalk__elbv2: 2 causes — a shared-ALB environment's CNAME is published as a host:port literal instead of a Region-labelled DNS name, and the instance security group is never authorized to admit the load balancer's group

> _Note: this issue was identified against the code base at commit `3383c250df07b76a841ed504553789546f7ba33f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
Two net-new root causes in the Elastic Beanstalk environment-on-a-shared-Application-Load-Balancer path. Each is grounded in its own failing behavioral check; a fixer must close both before submitting.

Cause 1 of 2: the environment's published CNAME is a host:port literal, not a DNS name.
AWS: Smithy — EnvironmentDescription$CNAME is "The URL to the CNAME for this environment". Recorded behavior for its form: a Ready web-tier environment publishes a lowercase DNS name made only of DNS labels (each matching [a-z0-9]([a-z0-9-]*[a-z0-9])?, separated by dots), it begins with the environment's own name (as '<name>.' or '<name>-'), and one of its labels is the environment's Region — AWS's shape being <env-name>.<token>.<region>.elasticbeanstalk.com. There is no port and no colon in the value. The variable parts are the environment name, the per-environment token and the Region taken from the request/state; the DNS-label shape and the presence of the Region label are the requirement.
Emulator: CNAME is published as the emulator's own listener address — a host:port literal such as '127.0.0.1:<port>' (the address and port are per-run; the defect is the shape). It carries no Region label and is not a DNS name at all, so the check fails with: AssertionError: the environment's CNAME '127.0.0.1:36141' is not a DNS name carrying the Region label.
Why: every client that derives routing from the environment's CNAME is broken — it cannot be used as a host-header condition on a shared listener, cannot be aliased from Route 53, and cannot be resolved; a consumer parsing it for the Region reads a port instead.
Fix: the CreateEnvironment/DescribeEnvironments projection that mints and stores the environment CNAME (the environment's state and its CNAME construction), not the data-plane address it happens to be served on. Related open issues 20261124T063442Z-elasticbeanstalk-elastic-beanstalk-environment-cname-is-published-as-host.md, 20261212T073213Z-elasticbeanstalk-2-net-new-causes-environment-cname-endpointurl.md and 20261225T120000Z-elasticbeanstalk-3-causes-cname-agreement-bundle-deploy-and-managed-update-refusal.md report the same family under service 'elasticbeanstalk' and do not carry this check.
Traces: ec2__elasticbeanstalk__elbv2.shared-alb-rule-matches-environment-cname

Cause 2 of 2: the environment's instance security group never admits the load balancer's security group.
AWS: recorded behavior only (Smithy models CreateEnvironment's OptionSettings generically). When a LoadBalanced environment is created against a shared ALB (aws:elasticbeanstalk:environment LoadBalancerIsShared=true, aws:elbv2:loadbalancer SharedLoadBalancer=<lb-arn>, SecurityGroups=<lb-sg>), Beanstalk provisions the instance's security group with an ingress permission whose source is the load balancer's security group — i.e. exactly one of the groups held by the environment's instance has an IpPermissions entry with a UserIdGroupPairs member whose GroupId is the balancer's group — so the balancer can reach the instance's process port.
Emulator: the environment's instance holds one security group and NONE of its IpPermissions names the load balancer's group in UserIdGroupPairs, failing: AssertionError: 0 of the instance's 1 groups admit the load balancer's group.
Why: the environment comes up reporting Ready and a rule forwarding to its process target group, while the network path from the balancer to the instance is never authorized; a client that trusts Beanstalk to wire up the shared-ALB ingress gets an environment nothing can reach and no error saying so, and any audit of effective ingress reports the opposite of AWS.
Fix: the environment-provisioning path for LoadBalanced/shared-ALB environments — the step that should call EC2 AuthorizeSecurityGroupIngress on the instance group with the balancer group as the source — and the resulting EC2 security-group state DescribeSecurityGroups projects.
Traces: ec2__elasticbeanstalk__elbv2.terminated-environment-removes-only-its-shared-load-balancer-rules

## Evidence
Cause 1 — expected: EnvironmentDescription.CNAME is a dot-separated lowercase DNS name beginning with the environment name and carrying the Region as one label (AWS form <env-name>.<token>.<region>.elasticbeanstalk.com); actual: '127.0.0.1:36141' (host:port literal; no Region label, contains a colon and a port). Failing assertion: `assert all(re.fullmatch(r"[a-z0-9]([a-z0-9-]*[a-z0-9])?", part) for part in labels) and (ctx.region in labels)` -> AssertionError: the environment's CNAME '127.0.0.1:36141' is not a DNS name carrying the Region label.
Cause 2 — expected: exactly 1 of the instance's security groups carries an IpPermissions entry with UserIdGroupPairs[].GroupId == the shared load balancer's security group id; actual: 0 of 1. Failing assertion: `assert len(admitting) == 1` -> AssertionError: 0 of the instance's 1 groups admit the load balancer's group.

## Steps to Reproduce
1. Create a VPC with two public subnets, an instance security group and a load-balancer security group; create an internal application load balancer on those subnets with the LB group and one HTTP:80 listener with a fixed-response default action.
2. elasticbeanstalk CreateApplication, then CreateEnvironment on a '64bit Amazon Linux 2023 ... running Python 3.x' solution stack with OptionSettings: aws:elasticbeanstalk:environment EnvironmentType=LoadBalanced, LoadBalancerType=application, LoadBalancerIsShared=true; aws:elbv2:loadbalancer SharedLoadBalancer=<lb-arn>, SecurityGroups=<lb-sg>; aws:ec2:vpc VPCId/Subnets/ELBSubnets; aws:autoscaling:asg MinSize=MaxSize=1; aws:autoscaling:launchconfiguration InstanceType/IamInstanceProfile.
3. Poll DescribeEnvironments until Status=Ready and read CNAME — cause 1: it is a host:port literal, not a Region-labelled DNS name.
4. DescribeEnvironmentResources for the environment's instance id, ec2 DescribeInstances for its SecurityGroups, then ec2 DescribeSecurityGroups on those group ids and look for an IpPermissions entry whose UserIdGroupPairs names the load balancer's security group — cause 2: none exists.
