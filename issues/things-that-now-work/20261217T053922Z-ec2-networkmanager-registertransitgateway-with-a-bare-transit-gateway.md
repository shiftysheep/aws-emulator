Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__networkmanager.register-transit-gateway-by-bare-id-rejected
Issue-Key: ec2__networkmanager.register-transit-gateway-by-bare-id-rejected|run#21|AssertionError|assert got == ("AccessDeniedException", want), (
Issue-Finder-Service: com.amazonaws.networkmanager#NetworkManager
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.networkmanager#NetworkManager
Issue-Commit: a694ed45f026036d1b25bd4edf77f40f39657592

# ec2__networkmanager: RegisterTransitGateway with a bare transit-gateway id is refused 400 ValidationException instead of 403 AccessDeniedException

> _Note: this issue was identified against the code base at commit `a694ed45f026036d1b25bd4edf77f40f39657592`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterTransitGateway

## Description
One net-new root cause from the behavioral replay.

Cause 1 of 1: RegisterTransitGateway refuses a TransitGatewayArn that is a bare gateway id with the wrong error class and message.
AWS: Smithy: RegisterTransitGateway (POST /global-networks/{GlobalNetworkId}/transit-gateway-registrations) takes TransitGatewayArn (required, length 0..500, pattern ^[\s\S]*$ — the model constrains nothing about ARN shape) and models AccessDeniedException (HTTP 403) alongside ValidationException (HTTP 400), ResourceNotFoundException (404) and ConflictException (409). Recorded behavior: when the member carries the bare id EC2 minted (tgw-<17 hex>) rather than the gateway's ARN, AWS answers 403 AccessDeniedException — the value is resolved as a resource name and the call is denied, not rejected as malformed — with the message "User: <caller-arn> is not authorized to perform: networkmanager:RegisterTransitGateway on resource: <value-sent-as-TransitGatewayArn> with an explicit deny in a resource-based policy". Fixed text: "User: ", " is not authorized to perform: networkmanager:RegisterTransitGateway on resource: ", " with an explicit deny in a resource-based policy"; the variable parts are the caller's own identity ARN (from the signed request) and the exact string the request put in TransitGatewayArn. Nothing is registered: GetTransitGatewayRegistrations for that gateway's real ARN stays empty, and the SAME request sent with the gateway's ARN registers normally and settles AVAILABLE.
Emulator: refuses with 400 ValidationException and the message "must name a transit gateway and the Region it is in" — an error code, an HTTP status class and prose that are all the emulator's own; nothing in the model or the recording produces that sentence.
Why: a client distinguishes "I passed the wrong kind of value" from "I am not permitted on this resource" by the error code. Against AWS, passing a bare id surfaces as an authorization failure (403), which SDK retry/credential-refresh paths and permission-diagnosis tooling key on; against the emulator it surfaces as a 400 input error, so that handling is never exercised and any assertion on the code, the status or the message text fails.
Fix: the RegisterTransitGateway handler's TransitGatewayArn validation (services/service-com-amazonaws-networkmanager-networkmanager/src/ops/register_transit_gateway.rs) must, for a value that is not a networkmanager-resolvable ARN, raise the modeled AccessDeniedException with AWS's authorization sentence rather than a field-shape ValidationException, and must still register nothing.
Traces: ec2__networkmanager.register-transit-gateway-by-bare-id-rejected.

## Evidence
Replay of simparity-behavioral-aws-v1 against the emulator (ec2__networkmanager 1/2 passed):

[mismatch] ec2__networkmanager.register-transit-gateway-by-bare-id-rejected — "registering by the bare gateway id answered ('ValidationException', 'must name a transit gateway and the Region it is in')". Expected ('AccessDeniedException', 'User: <caller identity ARN> is not authorized to perform: networkmanager:RegisterTransitGateway on resource: <the tgw-... id sent as TransitGatewayArn> with an explicit deny in a resource-based policy') at HTTP 403.

The check's preceding steps passed (global network created and AVAILABLE, transit gateway created and available, both ids/ARNs on shape), so the divergence is isolated to the refusal this one call returns. The caller ARN, the global-network id and the tgw- id in the expected message are that run's values filling the template; the fixed text and the error code are the requirement.

## Steps to Reproduce
1. Replay the simparity-behavioral-aws-v1 check ec2__networkmanager.register-transit-gateway-by-bare-id-rejected against the emulator.
2. By hand: CreateGlobalNetwork; ec2 CreateTransitGateway and wait until its State is 'available'; call networkmanager RegisterTransitGateway(GlobalNetworkId=<gn>, TransitGatewayArn=<the bare tgw-... id>) — expect HTTP 403 AccessDeniedException with the message "User: <your caller ARN> is not authorized to perform: networkmanager:RegisterTransitGateway on resource: <that bare id> with an explicit deny in a resource-based policy".
3. GetTransitGatewayRegistrations(GlobalNetworkId=<gn>, TransitGatewayArns=[<the gateway's real ARN>]) — expect no registration.
4. Repeat step 2 with the gateway's ARN — expect 200, the request's GlobalNetworkId/TransitGatewayArn echoed, and the registration reaching State.Code AVAILABLE.
