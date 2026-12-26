Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elasticbeanstalk.load-balanced-environment-runs-its-group-instance-behind-internal-balancer
Issue-Key: ec2__elasticbeanstalk.load-balanced-environment-runs-its-group-instance-behind-internal-balancer|run#69|AssertionError|assert all(
Issue-Finder-Service: com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService
Issue-Commit: 3383c250df07b76a841ed504553789546f7ba33f

# ec2__elasticbeanstalk: the internal load balancer's network interfaces carry no security groups, so the configured/managed balancer group is attached to nothing

> _Note: this issue was identified against the code base at commit `3383c250df07b76a841ed504553789546f7ba33f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
ONE net-new root cause in the Elastic Beanstalk-on-EC2 load-balanced environment path. The failing check is NOT marked ALREADY FILED or OWNED in this replay.

Cause 1 of 1: the ELB-owned network interfaces of a load-balanced environment's internal application load balancer are created with an empty security-group list. Failing check id: ec2__elasticbeanstalk.load-balanced-environment-runs-its-group-instance-behind-internal-balancer

AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2) — NetworkInterface$Groups is documented "Any security groups for the network interface" (a GroupIdentifierList of GroupId/GroupName pairs), and DescribeNetworkInterfaces supports the filters this check uses (vpc-id, requester-id=amazon-elb). The Elastic Beanstalk side is recorded behavior only: a LoadBalanced environment created with LoadBalancerType=application, aws:ec2:vpc/ELBScheme=internal, ELBSubnets=<the environment's subnets> and aws:elbv2:loadbalancer SecurityGroups=<g> / ManagedSecurityGroup=<g> provisions one balancer whose interfaces (requester-id amazon-elb, Description "ELB app/<lb-name>/<lb-id>") sit one per ELBSubnet, carry no public Association because the scheme is internal, and each carry EXACTLY the balancer security group the options name — i.e. every such interface reports Groups == [{GroupId: <the aws:elbv2:loadbalancer SecurityGroups value>}]. The group id, the balancer name and the subnet ids are per-run values; the requirement is that each balancer interface carries precisely the configured/managed balancer group.

Emulator: the balancer and two interfaces now exist in the right subnets with no public addresses, but both interfaces report an EMPTY Groups list — AssertionError "the balancer's interfaces carry groups [[], []]" (the two empty lists are the Groups members of the two ENIs; the requirement is that each holds the one configured balancer group). The call answers HTTP 200; nothing is refused.

Why: a client that reads the balancer's interfaces to verify or audit which security group fronts the environment (and anything that reasons about reachability from the balancer group to the instance group) sees a balancer attached to no group at all. Security tooling concludes the balancer is ungoverned, and the aws:elbv2:loadbalancer SecurityGroups / ManagedSecurityGroup options read back as having had no effect on the provisioned balancer.

Fix: the environment's load-balancer provisioning path — where it creates the balancer's elastic network interfaces it must attach the resolved balancer security group (the aws:elbv2:loadbalancer SecurityGroups / ManagedSecurityGroup option values) to each interface, and the EC2 network-interface state those interfaces are projected from must carry it so DescribeNetworkInterfaces reports it.

Related open issue: 20261219T102800Z-ec2-elasticbeanstalk-10-causes-environment-instances-are-never.md — its Cause 6 was "the environment's load balancer has no ENIs in the VPC". The interfaces now appear (the check gets past that lookup), so this is the next, distinct defect on the same path: the interfaces exist but carry no groups. This replay did not mark the check as owned by that issue.

Traces: ec2__elasticbeanstalk.load-balanced-environment-runs-its-group-instance-behind-internal-balancer

## Evidence
Suite report (Total: 215/245; ### ec2__elasticbeanstalk 12/22 (55%), 10 failed):

#### [mismatch] ec2__elasticbeanstalk.load-balanced-environment-runs-its-group-instance-behind-internal-balancer
  check line 350: assert all([g["GroupId"] for g in e["Groups"]] == [balancer_group] for e in interfaces)
  AssertionError: the balancer's interfaces carry groups [[], []]

Expected (AWS): each of the internal application load balancer's amazon-elb interfaces (Description "ELB app/<name>/<id>") in the environment's VPC reports Groups == [{GroupId: <the aws:elbv2:loadbalancer SecurityGroups/ManagedSecurityGroup value>}].
Actual (emulator): both interfaces report Groups == [] (HTTP 200, no error code). Everything checked before this point passes in the same run: exactly one balancer and one Auto Scaling group with one running t3.micro instance in a configured subnet, the instance's group tag and environment-name tag, the instance carrying only the configured instance group, two balancer interfaces one per ELBSubnet, and no public Association on them.

## Steps to Reproduce
Boot the emulator and point botocore clients (ec2, elasticbeanstalk, iam) at it.
1. Create a VPC (10.84.0.0/16) with two subnets, an instance security group and a balancer security group; create the Beanstalk service role and an instance profile.
2. eb.create_environment(..., OptionSettings=[aws:elasticbeanstalk:environment/EnvironmentType=LoadBalanced, aws:elasticbeanstalk:environment/LoadBalancerType=application, aws:autoscaling:asg Min=Max=1, aws:autoscaling:launchconfiguration/InstanceType=t3.micro, .../DisableDefaultEC2SecurityGroup=true, .../SecurityGroups=<instance-group>, aws:elbv2:loadbalancer/SecurityGroups=<balancer-group>, aws:elbv2:loadbalancer/ManagedSecurityGroup=<balancer-group>, aws:ec2:vpc/VPCId, Subnets, ELBSubnets, ELBScheme=internal]); wait for Status Ready.
3. name = eb.describe_environment_resources(...)['EnvironmentResources']['LoadBalancers'][0]['Name'].split(':loadbalancer/')[-1].
4. ec2.describe_network_interfaces(Filters=[{'Name':'vpc-id','Values':[vpc]},{'Name':'requester-id','Values':['amazon-elb']}]) and keep those whose Description == f"ELB {name}".
5. Observe each interface's Groups is empty; AWS reports the configured balancer security group on every one.
Then re-replay the check id in trace_ids.
