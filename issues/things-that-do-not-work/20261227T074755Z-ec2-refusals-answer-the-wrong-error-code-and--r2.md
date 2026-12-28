Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-modify-vpn-tunnel-options-unknown-connection-precedes-round-range
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-modify-vpn-tunnel-options-unknown-connection-precedes-round-range ec2-vpn-tunnel-phase2-key-exchange-requirement-checked-after-connection-lookup ec2-tgw-peering-dynamic-routing-unknown-value-refused ec2-transit-gateway-peering-unknown-gateway-not-found-dry-run-answers-dry-run-operation ec2-vpc-peering-multipath-mode-unknown-value-refused ec2-instance-export-container-format-enum ec2-instance-export-target-environment-enum
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|ModifyVpnTunnelOptions|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|ModifyVpnTunnelOptions|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateTransitGatewayPeeringAttachment|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateTransitGatewayPeeringAttachment|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateVpcPeeringConnection|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateVpcPeeringConnection|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateInstanceExportTask|4xx->4xx|$.Response.Errors.Error.Message
Issue-Key: ec2|CreateInstanceExportTask|4xx->4xx|$.Response.Errors.Error.Code
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# EC2 refusals answer the wrong error code and skip resource lookup ordering

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ModifyVpnTunnelOptions

## Description
Five net-new divergence clusters where the emulator refuses a request with the wrong error identity because it runs a generic model-constraint check (or an existence check) in the wrong place in the handler's ordering. All are ec2; a fixer must close all five.

Shared shape of the fault — AWS: each operation's refusal has a specific code and message, and the checks run in a specific order (referenced-resource lookup, then parameter-combination/state rules, then value validation). The emulator instead answers a uniform Code 'ValidationError' with the generated "N validation error detected: Value '<v>' at '<member path>' failed to satisfy constraint: ..." text, or reports a not-found for a different member first. Why: clients branch on the error code — InvalidVpnConnectionId, IncorrectState, InvalidParameterCombination, Unsupported and InvalidParameterValue all mean different things and drive different retry/repair paths; a generic ValidationError makes all of them indistinguishable, and a misordered check blames the wrong member. Fix: the per-operation handlers' validation ordering and error construction (the operation's validation stage and its error serializer), not the shared constraint checker.

Cause 1 of 5 (fixture ec2-modify-vpn-tunnel-options-unknown-connection-precedes-round-range, step task#1) — ModifyVpnTunnelOptions naming a VPN connection that does not exist, with an out-of-range additionalKeyExchangeRound. AWS: the connection lookup happens first and the answer is HTTP 400, Code 'InvalidVpnConnectionId', message 'The specified VpnConnection (<vpn-id>) for owner (<account-id>) does not exist' — fixed text with the request's VpnConnectionId and the caller's account id substituted. Emulator: Code 'ValidationError' with "1 validation error detected: Value '8' at 'tunnelOptions.phase1AdditionalKeyExchanges.1.member.additionalKeyExchangeRound' failed to satisfy constraint: Member must have value less than or equal to 7".
Cause 2 of 5 (fixture ec2-tgw-peering-dynamic-routing-unknown-value-refused, step task#1) — CreateTransitGatewayPeeringAttachment with Options.DynamicRouting outside its enum. AWS: HTTP 400, Code 'IncorrectState', message 'You cannot create a dynamic peering attachment.' (fully fixed text) — the state rule answers before the enum check (Smithy DynamicRoutingValue enum: enable, disable). Emulator: Code 'ValidationError' naming options.dynamicRouting and the enum value set.
Cause 3 of 5 (fixture ec2-vpc-peering-multipath-mode-unknown-value-refused, step task#3) — CreateVpcPeeringConnection specifying MultipathResilienceMode without AllowMultipathResilience=true. AWS: HTTP 400, Code 'InvalidParameterCombination', message 'MultipathResilienceMode may only be specified when AllowMultipathResilience is set to true.' (fully fixed text) — the combination rule answers before the enum check (Smithy MultipathResilienceMode enum: always-on). Emulator: Code 'ValidationError' naming requesterPeeringConnectionOptions.multipathResilienceMode.
Cause 4 of 5 (fixture ec2-instance-export-container-format-enum, step task#3) — CreateInstanceExportTask with ExportToS3Task.ContainerFormat outside its enum. AWS: HTTP 400 with message 'Parameter container-format (<value>) has an invalid format.' — fixed text with the request's container format substituted; the parameter check answers before the instance lookup (Smithy ContainerFormat enum: ova). Emulator: it answers the instance-id not-found message instead ('The instance ID provided (<id>) does not exist. Please make sure the ID is correct.').
Cause 5 of 5 (fixture ec2-instance-export-target-environment-enum, step task#2) — CreateInstanceExportTask whose DiskImageFormat is not supported for the requested TargetEnvironment. AWS: HTTP 400, Code 'Unsupported', message 'diskImageFormat <format> not supported for targetEnvironment <environment>. Valid value(s): <list> .' — fixed text with the request's format and environment substituted (Smithy ExportEnvironment enum: citrix, vmware, microsoft). Emulator: Code 'InvalidParameter' with the instance-id not-found message.

The open issue "ec2 out-of-enum parameter refusals answer ValidationError" (20261217T064940Z) owns the CreateFleet enum clusters of this corpus; it carries none of these five replay keys and none of these operations.

## Evidence
ec2-modify-vpn-tunnel-options-unknown-connection-precedes-round-range#task#1 (status 400 vs 400): Code expected 'InvalidVpnConnectionId', got 'ValidationError'; Message expected 'The specified VpnConnection (vpn-0123456789abcdef0) for owner (000000000000) does not exist', got "1 validation error detected: Value '8' at 'tunnelOptions.phase1AdditionalKeyExchanges.1.member.additionalKeyExchangeRound' failed to satisfy constraint: Member must have value less than or equal to 7" (also affects ec2-vpn-tunnel-phase2-key-exchange-requirement-checked-after-connection-lookup#task#1).
ec2-tgw-peering-dynamic-routing-unknown-value-refused#task#1: Code expected 'IncorrectState', got 'ValidationError'; Message expected 'You cannot create a dynamic peering attachment.', got "1 validation error detected: Value 'sometimes' at 'options.dynamicRouting' failed to satisfy constraint: Member must satisfy enum value set: [enable, disable]" (cluster covers 5 steps).
ec2-vpc-peering-multipath-mode-unknown-value-refused#task#3: Code expected 'InvalidParameterCombination', got 'ValidationError'; Message expected 'MultipathResilienceMode may only be specified when AllowMultipathResilience is set to true.', got the enum-constraint text for requesterPeeringConnectionOptions.multipathResilienceMode.
ec2-instance-export-container-format-enum#task#3: Message expected 'Parameter container-format (ovf) has an invalid format.', got 'The instance ID provided (i-0000000000deadbee) does not exist. Please make sure the ID is correct.' (also task#4, task#5).
ec2-instance-export-target-environment-enum#task#2: Code expected 'Unsupported', got 'InvalidParameter'; Message expected 'diskImageFormat VMDK not supported for targetEnvironment hyperv. Valid value(s): null .', got the instance-id not-found text.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay each listed fixture/step: an unknown VPN connection id plus an out-of-range key-exchange round; a transit-gateway peering attachment with an unknown DynamicRouting value; a VPC peering connection naming MultipathResilienceMode without AllowMultipathResilience; and the two CreateInstanceExportTask calls with an out-of-enum container format / unsupported disk-image-format-and-target-environment pair.
3. Compare $.Response.Errors.Error.Code and .Message with the recording.
