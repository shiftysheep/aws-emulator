Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__elbv2.endpoint-service-permission-removal-keeps-the-accepted-endpoint-connection ec2__elbv2.endpoint-service-transit-gateway-attachment-permission-on-network-load-balancer-service-rejected
Issue-Key: ec2|ModifyVpcEndpointServicePermissions|NotImplemented
Issue-Finder-Service: com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.elasticloadbalancingv2#ElasticLoadBalancing_v10
Issue-Commit: cc9472d8da91af39517e21ef776dc6fd2e6ca342

# Implement ec2 ModifyVpcEndpointServicePermissions: unimplemented scaffold stub

> _Note: this issue was identified against the code base at commit `cc9472d8da91af39517e21ef776dc6fd2e6ca342`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyVpcEndpointServicePermissions

## Description
`ModifyVpcEndpointServicePermissions` is an unmodified scaffold stub, so it answers HTTP 501 and persists nothing. Implement it in `services/service-com-amazonaws-ec2-amazonec2/src/ops/modify_vpc_endpoint_service_permissions.rs`: replace the `Err(crate::scaffolded::Scaffolded::not_implemented(..))` with a real handler that reads and writes the service's state, then DELETE that file's `//! SCAFFOLDED, NOT IMPLEMENTED:` header line.

That header line is the stub census — the one record of which operations are still scaffolds. Deleting it without implementing the handler, or leaving it in place on a handler you did implement, corrupts that record rather than closing this issue. A stub's 501 is also CORRECT for a stub: this issue asks you to implement the operation, never to change the error it returns while unimplemented.

2 recorded unit(s) fail on their `ModifyVpcEndpointServicePermissions` call, so each one unblocks only when `ModifyVpcEndpointServicePermissions` works: `ec2__elbv2.endpoint-service-permission-removal-keeps-the-accepted-endpoint-connection`, `ec2__elbv2.endpoint-service-transit-gateway-attachment-permission-on-network-load-balancer-service-rejected`.

## Evidence
The handler carries the scaffold marker `//! SCAFFOLDED, NOT IMPLEMENTED:` at the top of `services/service-com-amazonaws-ec2-amazonec2/src/ops/modify_vpc_endpoint_service_permissions.rs`. Replaying the corpus, the emulator refused the `ModifyVpcEndpointServicePermissions` call: File "context.py", line 123, in wrapper
    return func(*args, **kwargs)
           ^^^^^^^^^^^^^^^^^^^^^
  File "client.py", line 1100, in _make_api_call
    raise error_class(parsed_response, operation_name)
botocore.exceptions.ClientError: An error occurred (NotImplemented) when calling the ModifyVpcEndpointServicePermissions operation: operation ModifyVpcEndpointServicePermissions is scaffolded but not implemented in this emulator

## Steps to Reproduce
Boot the ec2 emulator
Call ModifyVpcEndpointServicePermissions and observe HTTP 501 with no state persisted
Replay any of the blocked units above and observe it fail on that refusal
