Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2.endpoint-service-transit-gateway-attachment-permission-on-network-load-balancer-service-rejected
Issue-Key: ec2__elbv2.endpoint-service-transit-gateway-attachment-permission-on-network-load-balancer-service-rejected|run#10|AssertionError|assert refused == ("InvalidParameter", "PermissionType transit-gateway-attachment is only "
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: 3383c250df07b76a841ed504553789546f7ba33f

# ec2__elbv2: the transit-gateway-attachment refusal on a non-Gateway endpoint service is misworded ("Gateway Load Balancer" with spaces, no trailing period)

> _Note: this issue was identified against the code base at commit `3383c250df07b76a841ed504553789546f7ba33f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyVpcEndpointServicePermissions

## Description
Cause 1 of 1: ModifyVpcEndpointServicePermissions refuses PermissionType=transit-gateway-attachment on an endpoint service fronted by a Network Load Balancer with the right HTTP status and error code but the wrong message text.

AWS: Smithy (com.amazonaws.ec2#ModifyVpcEndpointServicePermissions, member PermissionType targeting the PermissionType enum) documents "transit-gateway-attachment - Principals can create transit gateway attachments that connect to the endpoint service. This permission type is supported only for Gateway Load Balancer endpoint services." The model declares no error shapes for this operation, so the refusal itself is recorded behavior only: EC2 answers HTTP 400 with Error.Code 'InvalidParameter' and Error.Message "PermissionType transit-gateway-attachment is only supported for GatewayLoadBalancer endpoint services." The fixed text is the whole sentence with 'GatewayLoadBalancer' as one unspaced token and a terminating period; the only variable part is the permission type named in the request, which appears verbatim after 'PermissionType'.

Emulator: the status (400) and the code ('InvalidParameter') are right, but the message is "PermissionType transit-gateway-attachment is only supported for Gateway Load Balancer endpoint services" — 'Gateway Load Balancer' written as three space-separated words and the trailing period dropped. The replayed check compares the (code, message) pair for this class exactly and fails on the text alone.

Why: a client or operator that matches AWS's sentence for this refusal class — log scrapers, retry/branching code keyed on the message, and test suites asserting the documented wording — never matches, even though the call was correctly rejected. The message is part of the error contract, not a cosmetic detail.

Fix: the ec2 refusal constructor for this class — `state::permission_type_unsupported_service` in the ec2 service's state module, reached from the transit-gateway-attachment branch of the ModifyVpcEndpointServicePermissions handler; the handler's branching logic (which load-balancer type permits the type) is already correct, only the sentence it builds is wrong.

Traces: ec2__elbv2.endpoint-service-transit-gateway-attachment-permission-on-network-load-balancer-service-rejected; emulator code at services/service-com-amazonaws-ec2-amazonec2/src/ops/modify_vpc_endpoint_service_permissions.rs:234-245 (the branch) and the `permission_type_unsupported_service` helper it calls.

## Evidence
Expected (code, message): ('InvalidParameter', 'PermissionType transit-gateway-attachment is only supported for GatewayLoadBalancer endpoint services.')
Actual (code, message): ('InvalidParameter', 'PermissionType transit-gateway-attachment is only supported for Gateway Load Balancer endpoint services')
Check assertion: AssertionError: the transit-gateway-attachment grant on a Network Load Balancer service was refused with ('InvalidParameter', 'PermissionType transit-gateway-attachment is only supported for Gateway Load Balancer endpoint services'), expected InvalidParameter for the permission type
Differences: 'Gateway Load Balancer' vs the fixed token 'GatewayLoadBalancer', and the missing sentence-terminating '.'. Status and code already agree.

## Steps to Reproduce
1. CreateVpc + a subnet, then elbv2 CreateLoadBalancer with Type=network in that subnet.
2. ec2 CreateVpcEndpointServiceConfiguration naming that NLB (NetworkLoadBalancerArns), yielding a vpce-svc- id.
3. ModifyVpcEndpointServicePermissions(ServiceId=<svc>, AddAllowedPrincipals=[arn:aws:iam::<account>:root], PermissionType='vpc-endpoint') — succeeds, ReturnValue true.
4. ModifyVpcEndpointServicePermissions(ServiceId=<svc>, AddAllowedPrincipals=[arn:aws:iam::<account>:root], PermissionType='transit-gateway-attachment').
5. Read Error.Code and Error.Message from the refusal: the code is InvalidParameter, but the message text diverges from AWS's sentence as shown in Evidence.
