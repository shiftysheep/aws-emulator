Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-create-vpn-concentrator-transit-gateway-checked-before-type
Issue-Step: task#3
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-create-vpn-concentrator-transit-gateway-checked-before-type
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateVpnConcentrator|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateVpnConcentrator|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261217T094653Z-ec2-dryrun-is-answered-after-parameter-validation-on.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 65f9840d127f127052b583d54e90442f09c744a6

# ec2 CreateVpnConcentrator rejects an out-of-enum Type before DryRun and before the required transitGatewayId check

> _Note: this issue was identified against the code base at commit `65f9840d127f127052b583d54e90442f09c744a6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpnConcentrator

## Description
2 causes, one root fault: on CreateVpnConcentrator the emulator enforces the VpnConcentratorType enum in the centralized request walk (deserialize -> validate -> handle), so an out-of-enum `Type` is refused BEFORE the two checks EC2 performs first - the DryRun short-circuit and the required-parameter check on transitGatewayId. Every request that carries a bad Type therefore gets the generic Smithy constraint report instead of the answer EC2 gives.

Smithy (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json): CreateVpnConcentrator input = {Type -> VpnConcentratorType (enum, values [ipsec.1], required, clientOptional), TransitGatewayId -> TransitGatewayId (string), TagSpecifications, DryRun -> Boolean}; the operation declares errors: [] because ec2Query carries the code in the body, so the codes and wording below are recorded behavior only, taken from the fixture's recorded responses.

Cause 1 of 2: DryRun precedence. AWS: a CreateVpnConcentrator request with DryRun set and a transitGatewayId is answered by the dry-run short-circuit before Type is ever validated - HTTP 412 with $.Response.Errors.Error.Code 'DryRunOperation' and $.Response.Errors.Error.Message 'Request would have succeeded, but DryRun flag is set.' (entirely fixed text, no interpolated values). Emulator: HTTP 400 with Code 'ValidationError' and Message "1 validation error detected: Value '<type>' at 'type' failed to satisfy constraint: Member must satisfy enum value set: [ipsec.1]" - the fixed text being the generic 'N validation error(s) detected: Value ... failed to satisfy constraint: Member must satisfy enum value set: [...]' template with the rejected value and the member path interpolated. Why: a client probing permissions with DryRun sees a 400 parameter rejection instead of the 412 that means 'this request is well-formed and authorized', so dry-run probes report failure on requests EC2 would admit, and the status class flips from 412 to 400. Fix: the CreateVpnConcentrator handler's ordering - the DryRun branch must be evaluated before modelled-enum validation on Type, i.e. the enum check cannot live in the pre-handle validation stage for this operation. Traces: ec2-create-vpn-concentrator-transit-gateway-checked-before-type#task#3 (cluster of 2 steps, also task#7).

Cause 2 of 2: required transitGatewayId checked first. AWS: when transitGatewayId is absent, EC2 answers HTTP 400 with Code 'MissingParameter' and Message 'The request must contain the parameter transitGatewayId' - fixed text 'The request must contain the parameter ' with the missing parameter's wire name appended - even when Type is also outside its enum, because the missing-parameter check runs first. Emulator: HTTP 400 with Code 'ValidationError' and the same generic enum-constraint message as Cause 1, so the missing required parameter is never reported at all. Why: a client that branches on 'MissingParameter' to tell 'you forgot a field' from 'you sent a bad value' is told the wrong thing, and the operator-facing text names the wrong parameter; fixing the reported problem still leaves the request rejected. Fix: the CreateVpnConcentrator handler's validation order - the transitGatewayId presence check must precede Type enum validation, and must emit Code 'MissingParameter'. Traces: ec2-create-vpn-concentrator-transit-gateway-checked-before-type#task#4 (cluster of 2 steps, also task#6).

Related open issue 20261217T064940Z-ec2-out-of-enum-parameter-refusals-answer-validationerror.md owns the separate fault that ec2 answers out-of-enum values with Code 'ValidationError' instead of 'InvalidParameterValue' on CreateFleet and nine other operations; it does NOT cover CreateVpnConcentrator and does not cover the ordering fault above (the replay reports no owner for either cluster). Both causes here are about WHICH check wins, not only about how an enum violation is worded.

## Evidence
Replay of fixture ec2-create-vpn-concentrator-transit-gateway-checked-before-type (ec2, CreateVpnConcentrator), corpus simparity-wire-aws-v1:

Cause 1 - step task#3 (affected: task#3, task#7): expected status 412, got 400; $.Response.Errors.Error.Code expected 'DryRunOperation', got 'ValidationError'; $.Response.Errors.Error.Message expected 'Request would have succeeded, but DryRun flag is set.', got "1 validation error detected: Value 'ipsec.2' at 'type' failed to satisfy constraint: Member must satisfy enum value set: [ipsec.1]".

Cause 2 - step task#4 (affected: task#4, task#6): status matches at 400, but $.Response.Errors.Error.Code expected 'MissingParameter', got 'ValidationError'; $.Response.Errors.Error.Message expected 'The request must contain the parameter transitGatewayId', got the same "1 validation error detected: Value 'ipsec.2' at 'type' ... enum value set: [ipsec.1]" sentence.

In both clusters the emulator emits the identical enum-constraint body, which is the signature of the enum check running in the pre-handle validation stage ahead of the handler's DryRun and required-parameter logic. ('ipsec.2' is the value this recording happens to send; the requirement is the template, not that literal.)

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Fixture ec2-create-vpn-concentrator-transit-gateway-checked-before-type, step task#3: CreateVpnConcentrator with DryRun=true, a valid transitGatewayId, and Type set to a value outside [ipsec.1]. Read the status and $.Response.Errors.Error.Code/.Message: the emulator answers 400/'ValidationError' instead of 412/'DryRunOperation' with 'Request would have succeeded, but DryRun flag is set.'
3. Same fixture, step task#4: CreateVpnConcentrator with no transitGatewayId and Type outside [ipsec.1]. Read the same two fields: the emulator answers 'ValidationError' + the enum-constraint sentence instead of 'MissingParameter' + 'The request must contain the parameter transitGatewayId'.
4. Steps task#6 and task#7 of the same fixture repeat causes 2 and 1 respectively.
