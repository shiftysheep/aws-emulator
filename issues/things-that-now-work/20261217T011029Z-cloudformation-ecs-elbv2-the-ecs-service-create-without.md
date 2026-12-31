Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__ecs__elbv2.cli-ecs-service-missing-iam-pass-role-permission-negative cloudformation__ecs__elbv2.elbv2-deregisters-targets-on-ecs-task-stop-positive cloudformation__ecs__elbv2.elbv2-listener-rule-path-based-routing-to-multiple-ecs-services-positive cloudformation__ecs__elbv2.elbv2-security-group-mismatch-blocks-health-checks-negative
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.ecs#AmazonEC2ContainerServiceV20141113 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# cloudformation__ecs__elbv2: the ECS service create without iam:PassRole never resolves — the check exhausts its budget

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateService

## Description
Cause 1 of 1: the missing-PassRole rejection path never completes.
  AWS:      recorded behavior only. Creating an ECS service that names a load balancer role the caller is not permitted to pass is refused promptly (an authorization failure naming iam:PassRole), and the service is not created; the recorded run reaches that verdict well inside its budget.
  Emulator: the check's process outlives its 60 s budget and is killed — no refusal and no creation verdict is ever produced.
  Why:      a permission-boundary negative is the control a caller relies on to prove that an under-privileged principal cannot attach a role; with no answer at all, the boundary is untestable and an unauthorized create may be silently accepted.
  Fix:      the CreateService handler's role-authorization path (iam:PassRole evaluation) and whatever in it fails to terminate.
  Traces:   cloudformation__ecs__elbv2.cli-ecs-service-missing-iam-pass-role-permission-negative

## Evidence
Error: the check timed out: its process outlived its 60s budget and was killed. Expected: CreateService naming an unpassable role is refused with an authorization error and no service exists afterwards.

## Steps to Reproduce
With a principal that lacks iam:PassRole for the ECS load balancer role, create an ECS service (via the CLI, as the check does) whose loadBalancers configuration names that role, and observe the response and DescribeServices.
