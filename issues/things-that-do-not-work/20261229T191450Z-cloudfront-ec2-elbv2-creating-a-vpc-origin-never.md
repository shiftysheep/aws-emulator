Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudfront__ec2__elbv2.vpc-origin-creates-a-cloudfront-service-security-group-in-the-load-balancers-vpc
Issue-Key: cloudfront__ec2__elbv2.vpc-origin-creates-a-cloudfront-service-security-group-in-the-load-balancers-vpc|_poll_until#31|Timeout|time.sleep(interval_s)
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.cloudfront#Cloudfront2020_05_31 com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 8954aeabd1eae2542a3c842ca1aa668cfd422212

# cloudfront__ec2__elbv2: creating a VPC origin never produces the CloudFront-managed security group in the load balancer's VPC, so the check is killed at its budget

> _Note: this issue was identified against the code base at commit `8954aeabd1eae2542a3c842ca1aa668cfd422212`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpcOrigin

## Description
One cause.

Cause 1 of 1: CreateVpcOrigin against an internal Application Load Balancer never results in the CloudFront service-managed security group appearing in the load balancer's VPC, and the check makes no further progress until it is killed.

AWS: when a VPC origin is created for a load balancer, CloudFront provisions a service-managed security group in that load balancer's VPC (named for the VPC origin / tagged as CloudFront-managed) and attaches it so that only CloudFront's VPC-origin data path can reach the origin. The group is discoverable with DescribeSecurityGroups filtered on the load balancer's `vpc-id` once the VPC origin reaches `Deployed`. Recorded behavior only for the exact name and tag values — those are generated per environment and are not the requirement; the requirement is that exactly one such group exists in the load balancer's VPC after the VPC origin is created.

Emulator: the group never appears. The check polls for it and reports `Error: Check timed out after 60.0s` — the VPC origin never reaches the state in which the group can be observed, and no security group attributable to CloudFront is created in the VPC.

Why: a caller that locks its origin down by trusting only CloudFront's managed security group (the documented way to secure a VPC origin) finds no group to reference, so it either leaves the origin open or cannot complete its setup at all.

Fix: the CreateVpcOrigin handler — the step that provisions the CloudFront-managed security group in the target load balancer's VPC and attaches it to the origin, and the VPC origin's state progression that gates it.

Traces: cloudfront__ec2__elbv2.vpc-origin-creates-a-cloudfront-service-security-group-in-the-load-balancers-vpc. Related but not covering: open issue 20261126T004507Z-cloudfront-ec2-elbv2-a-vpc-origin-distribution-announces.md, which is about what a VPC-origin distribution announces at the edge.

## Evidence
Expected: after CreateVpcOrigin for an internal ALB, DescribeSecurityGroups filtered on the ALB's vpc-id lists exactly one CloudFront service-managed group for that VPC origin.
Actual: `Error: Check timed out after 60.0s` — the group never appears and the VPC origin never settles.

## Steps to Reproduce
1. Create a VPC, two subnets and an internal Application Load Balancer in ctx.region.
2. Call CreateVpcOrigin (CloudFront, signed in us-east-1) naming the ALB's ARN.
3. Poll DescribeSecurityGroups with Filters=[{Name:'vpc-id',Values:[<alb vpc>]}] for the CloudFront-managed group — AWS shows it once the VPC origin is Deployed; the emulator never shows it and the check is killed at 60 s.
