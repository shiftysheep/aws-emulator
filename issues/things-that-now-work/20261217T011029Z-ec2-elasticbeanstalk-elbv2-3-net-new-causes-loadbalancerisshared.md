Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elasticbeanstalk__elbv2.deleting-environment-process-target-group-in-use-rejected ec2__elasticbeanstalk__elbv2.shared-alb-rule-matches-environment-cname ec2__elasticbeanstalk__elbv2.terminated-environment-removes-only-its-shared-load-balancer-rules ec2__elasticbeanstalk__elbv2.dedicated-alb-listeners-get-one-default-rule-to-default-process ec2__elasticbeanstalk__elbv2.create-environment-unknown-load-balancer-type-rejected
Issue-Key: ec2__elasticbeanstalk__elbv2|CreateEnvironment|ConfigurationValidationException
Issue-Key: ec2__elasticbeanstalk__elbv2|DescribeLoadBalancers|ValidationError
Issue-Key: ec2__elasticbeanstalk__elbv2.create-environment-unknown-load-balancer-type-rejected|run#22|AssertionError|assert refused == (
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticbeanstalk#AWSElasticBeanstalkService com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# ec2__elasticbeanstalk__elbv2: 3 net-new causes — LoadBalancerIsShared option unknown, the environment's ALB is not an elbv2 resource, and the LoadBalancerType refusal lists allowed values in the wrong order

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateEnvironment

## Description
Three independent root causes in the Elastic Beanstalk / ELBv2 integration.

Cause 1 of 3: the 'LoadBalancerIsShared' option setting is rejected as unknown.
  AWS:      recorded behavior only. The 'aws:elasticbeanstalk:environment' namespace carries the option 'LoadBalancerIsShared'; CreateEnvironment accepts it (value 'true' selects a shared ALB the environment adds rules to rather than a dedicated one) and creates the environment.
  Emulator: CreateEnvironment is refused with ConfigurationValidationException and the message "Configuration validation exception: Invalid option specification (Namespace: 'aws:elasticbeanstalk:environment', OptionName: 'LoadBalancerIsShared'): Unknown configuration setting." — the option is not in the emulator's option registry at all.
  Why:      shared-ALB environments cannot be created at all, so every behaviour that depends on them (rules matching the environment CNAME, rule cleanup on termination, in-use target group protection) is unreachable.
  Fix:      the Elastic Beanstalk option-settings registry for the 'aws:elasticbeanstalk:environment' namespace, and the CreateEnvironment handler's shared-load-balancer path.
  Traces:   ec2__elasticbeanstalk__elbv2.deleting-environment-process-target-group-in-use-rejected, ec2__elasticbeanstalk__elbv2.shared-alb-rule-matches-environment-cname, ec2__elasticbeanstalk__elbv2.terminated-environment-removes-only-its-shared-load-balancer-rules

Cause 2 of 3: the environment's dedicated load balancer is not an ELBv2 resource.
  AWS:      recorded behavior only. An Elastic Beanstalk environment with LoadBalancerType 'application' creates a real Application Load Balancer; DescribeEnvironmentResources reports it and elbv2 DescribeLoadBalancers resolves it, so its listeners each carry one default rule forwarding to the default process's target group.
  Emulator: the load balancer is reported only by the CloudFormation-style logical name 'awseb-e-<id>-stack-AWSEBLoadBalancer-<suffix>', and elbv2 DescribeLoadBalancers refuses it with ValidationError "'<name>' is not a valid load balancer ARN" — no elbv2 resource was minted.
  Why:      the environment's balancer cannot be inspected or modified through elbv2 at all; listeners, rules and target groups of a load-balanced environment are invisible.
  Fix:      the Elastic Beanstalk environment provisioning path — create a real elbv2 load balancer and report its ARN in DescribeEnvironmentResources.
  Traces:   ec2__elasticbeanstalk__elbv2.dedicated-alb-listeners-get-one-default-rule-to-default-process

Cause 3 of 3: the LoadBalancerType refusal lists the allowed values in the wrong order.
  AWS:      recorded behavior only. CreateEnvironment with LoadBalancerType 'gateway' is refused with ConfigurationValidationException and the message "Configuration validation exception: Invalid option value: 'gateway' (Namespace: 'aws:elasticbeanstalk:environment', OptionName: 'LoadBalancerType'): Value is not one of the allowed values: [classic, application, network]". Fixed text includes the allowed-value list in that order; the rejected value, namespace and option name come from the request.
  Emulator: same code and same text but the list reads '[application, classic, network]'.
  Why:      the message is a requirement and clients/tests match it verbatim; the allowed-value order is part of AWS's fixed text, not a free choice.
  Fix:      the option-value validation message in the Elastic Beanstalk CreateEnvironment handler (emit the allowed values in AWS's order).
  Traces:   ec2__elasticbeanstalk__elbv2.create-environment-unknown-load-balancer-type-rejected

## Evidence
Cause 1: botocore.exceptions.ClientError: An error occurred (ConfigurationValidationException) when calling the CreateEnvironment operation: Configuration validation exception: Invalid option specification (Namespace: 'aws:elasticbeanstalk:environment', OptionName: 'LoadBalancerIsShared'): Unknown configuration setting. (identical in all three checks).
Cause 2: botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the DescribeLoadBalancers operation: 'awseb-e-e3ebb52fb6-stack-AWSEBLoadBalancer-26EBA35D64584' is not a valid load balancer ARN.
Cause 3: got ("ConfigurationValidationException", "... Value is not one of the allowed values: [application, classic, network]"); expected the same message with "[classic, application, network]".

## Steps to Reproduce
Replay the ec2__elasticbeanstalk__elbv2 checks in trace_ids. Minimal repros: (1) CreateEnvironment with OptionSettings containing Namespace 'aws:elasticbeanstalk:environment', OptionName 'LoadBalancerIsShared', Value 'true'; (2) CreateEnvironment with EnvironmentType 'LoadBalanced' and LoadBalancerType 'application', then DescribeEnvironmentResources and pass the reported load balancer to elbv2 DescribeLoadBalancers; (3) CreateEnvironment with LoadBalancerType 'gateway' and read the refusal message.
