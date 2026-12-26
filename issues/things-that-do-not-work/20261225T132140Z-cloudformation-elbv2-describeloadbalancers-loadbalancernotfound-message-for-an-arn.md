Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__elbv2.cfn-elbv2-gateway-load-balancer-geneve-target-group-lifecycle
Issue-Key: cloudformation__elbv2|DescribeLoadBalancers|LoadBalancerNotFound
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: dae762f748d48bcd2b8b5d6333b071f6c0db9f82

# cloudformation__elbv2: DescribeLoadBalancers' LoadBalancerNotFound message for an ARN lookup is the fixed "One or more load balancers not found" instead of the identifier-echoing "Load balancers '[<arn>]' not found"

> _Note: this issue was identified against the code base at commit `dae762f748d48bcd2b8b5d6333b071f6c0db9f82`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeLoadBalancers

## Description
Cause 1 of 1: after a CloudFormation stack that owns a Gateway Load Balancer, its GENEVE target group and its listener is deleted, ELBv2's DescribeLoadBalancers refusal for the deleted load balancer carries the wrong Error.Message. Failing check: cloudformation__elbv2.cfn-elbv2-gateway-load-balancer-geneve-target-group-lifecycle.

AWS: Smithy (com-amazonaws-elasticloadbalancingv2-elasticloadbalancing-v10) — DescribeLoadBalancers(LoadBalancerArns, Names) declares exactly one error, LoadBalancerNotFoundException, errorKind client, httpError 400, awsQueryError {code: LoadBalancerNotFound, httpResponseCode: 400}. The model does not carry the message text, so the wording is recorded behavior only: the recording for this scenario shows a lookup by LoadBalancerArns that resolves no load balancer answering HTTP 400, Code `LoadBalancerNotFound`, Message `Load balancers '[<identifiers>]' not found`. The fixed text of that template is `Load balancers '[` ... `]' not found`; the only variable part is the list of identifiers taken verbatim from the request (here the single LoadBalancerArns entry — its region, account, `gwy/<name>/<id>` suffix and every other component are per-run values and are not part of the requirement). The same recording pins the sibling refusals in the same teardown: DescribeTargetGroups answers `Target groups '[<identifiers>]' not found` (same identifier-echoing template), while DescribeListeners answers the wholly fixed `One or more listeners not found` — i.e. per this recording the LB/TG refusals echo the requested identifiers and only the listener refusal is a constant.

Emulator: same HTTP 400 and the same Code `LoadBalancerNotFound`, but the Message is the constant `One or more load balancers not found`, with no identifier interpolation at all. Status and code are correct; only the message's fixed text diverges.

Why: a client that confirms a stack teardown really removed the load balancer (a cleanup script, a CloudFormation resource handler, or a test that distinguishes "gone" from "other refusal") matches the refusal message and cannot tell which of the identifiers it asked about were not found, because the emulator drops them. The reverse divergence — the emulator echoing the ARN where the constant was expected — was filed before and marked fixed as 20261127T091242Z-apigateway-cloudformation-ec2-elbv2-elbv2-describeloadbalancers-loadbalancernotfound-message-names-the-requested-arn.md, and is still open as 20261127T091242Z-cloudformation-cloudfront-ec2-elbv2-elbv2-describeloadbalancers-loadbalancernotfound-message-echoes-the-requested-arn.md and as Cause 2 of 20261127T105702Z-cloudformation-elbv2-2-net-new-causes-a-stack.md. None of those carries this check's replay key, so this failure is not covered by them — but they are the opposite wording, so the recordings in this corpus disagree about when the message echoes the requested identifiers and when it is constant. That is the substance of this issue: the handler currently emits one unconditional constant, which cannot satisfy both recordings. The fixer must find the discriminator the recordings imply (identifier form and/or which identifiers resolved) rather than swapping one hardcoded sentence for the other, and must re-replay this check together with the traces named in those three issues before closing any of them.

Fix: the elbv2 DescribeLoadBalancers handler's not-found refusal path — the LoadBalancerNotFoundException message construction (the ARN/Names lookup branch that resolves nothing). The HTTP status, the error code and the shape are already correct; only the message builder is wrong.

Traces: cloudformation__elbv2.cfn-elbv2-gateway-load-balancer-geneve-target-group-lifecycle (step 3 of the check, the post-DELETE_COMPLETE not-found poll).

## Evidence
cloudformation__elbv2.cfn-elbv2-gateway-load-balancer-geneve-target-group-lifecycle, at run() step 3 (`_poll_for_error(lambda: elbv2.describe_load_balancers(LoadBalancerArns=[gwlb_arn]), _lb_gone(gwlb_arn), ...)`):

  AssertionError: DescribeLoadBalancers for the deleted <gwlb arn>:
    expected ('LoadBalancerNotFound', "Load balancers '[<gwlb arn>]' not found"),
    got      ('LoadBalancerNotFound', 'One or more load balancers not found')

(The concrete ARN in the recorded run was arn:aws:elasticloadbalancing:us-west-2:000000000000:loadbalancer/gwy/sim2real-gwlb-8754ad6fa5c8/71bc47384f8965ed — a per-run value that fills the template's one variable slot, not part of the requirement.)

Expected vs actual:
- HTTP status: 400 expected, 400 observed — matches.
- Error code: LoadBalancerNotFound expected, LoadBalancerNotFound observed — matches.
- Error message fixed text: `Load balancers '[` + <requested identifiers> + `]' not found` expected; `One or more load balancers not found` observed — diverges, and the requested identifiers are dropped entirely.

The check never reached its two sibling assertions, so DescribeTargetGroups (`Target groups '[<arn>]' not found`) and DescribeListeners (`One or more listeners not found`) for the same deleted stack were not graded in this run; a fix should confirm those two as well.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay the behavioral suite.
2. CreateStack with a template containing an AWS::EC2::VPC, one AWS::EC2::Subnet, an AWS::ElasticLoadBalancingV2::LoadBalancer of Type `gateway` on that subnet, an AWS::ElasticLoadBalancingV2::TargetGroup with Protocol GENEVE / Port 6081 / TargetType ip, and an AWS::ElasticLoadBalancingV2::Listener forwarding to it. Wait for CREATE_COMPLETE and note the load balancer's PhysicalResourceId (its ARN).
3. DeleteStack and wait for DELETE_COMPLETE.
4. Call elbv2 DescribeLoadBalancers(LoadBalancerArns=[<that ARN>]) and read Error.Code and Error.Message.
5. Expected per the recording: HTTP 400, Code LoadBalancerNotFound, Message "Load balancers '[<that ARN>]' not found". Observed: HTTP 400, Code LoadBalancerNotFound, Message "One or more load balancers not found".
6. Then call DescribeTargetGroups(TargetGroupArns=[<tg arn>]) — expected Message "Target groups '[<tg arn>]' not found" — and DescribeListeners(ListenerArns=[<listener arn>]) — expected the constant Message "One or more listeners not found".
