Issue-Source: trace-sweep-divergence
Issue-Trace: gamelift-runtime-configuration-update-on-anywhere-fleet
Issue-Step: setup#2
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: gamelift-runtime-configuration-update-on-anywhere-fleet
Issue-Shape-Id: com.amazonaws.gamelift#GameLift
Issue-Key: gamelift|CreateFleet|2xx->4xx|$.FleetAttributes
Issue-Key: gamelift|CreateFleet|2xx->4xx|status
Issue-Finder-Service: com.amazonaws.gamelift#GameLift
Issue-Trace-Services: com.amazonaws.gamelift#GameLift
Issue-Commit: 109ec254e62cc42a2c452ffa8ecbfb84d00e8fa9

# gamelift CreateFleet refuses an Anywhere fleet AWS accepts: InvalidRequestException instead of an ACTIVE fleet

> _Note: this issue was identified against the code base at commit `109ec254e62cc42a2c452ffa8ecbfb84d00e8fa9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateFleet

## Description
ONE cause. CreateFleet with ComputeType ANYWHERE is refused with HTTP 400 InvalidRequestException for a request real AWS accepts with HTTP 200, so no Anywhere fleet can be created at all and every operation that needs one (compute registration, UpdateRuntimeConfiguration on an Anywhere fleet, game-session placement against it) is unreachable.

Cause 1 of 1: an Anywhere CreateFleet that AWS accepts is rejected by this handler's pre-flight validation.
AWS: CreateFleet supports compute type ANYWHERE. Smithy (com.amazonaws.gamelift#CreateFleet, input member ComputeType -> ComputeType enum, AnywhereConfiguration, Locations -> LocationConfigurationList @length 1..100; output CreateFleetOutput { FleetAttributes, LocationStates }): "To create an Anywhere fleet, provide these required parameters: ComputeType set to ANYWHERE, Locations specifying a custom location, Name. If successful, this operation creates a new fleet resource and places it in ACTIVE status. You can register computes with a fleet in ACTIVE status." The operation's modeled client errors are ConflictException / InvalidRequestException / LimitExceededException / NotFoundException / NotReadyException / TaggingFailedException / UnauthorizedException / UnsupportedRegionException, all HTTP 400 — InvalidRequestException is "One or more parameter values in the request are invalid", i.e. it is for a request AWS itself would not accept, and an Anywhere create that carries the documented Anywhere parameters is not such a request. On success AWS answers 200 with FleetAttributes carrying at least: ComputeType ANYWHERE, Status ACTIVE (an Anywhere fleet is ACTIVE on creation, it does not pass through NEW), CertificateConfiguration.CertificateType DISABLED when the request states no certificate configuration, PlayerGatewayMode DISABLED (the documented default, "DISABLED (default) -- Game clients connect to the game server endpoint"), the Name and Description the request supplied, the request's MetricGroups, and a minted FleetId/FleetArn plus CreationTime. Managed-EC2-only members (InstanceType, FleetType, OperatingSystem, BuildId/ScriptId) are simply absent from an Anywhere fleet's attributes — AWS omits them rather than refusing the call.
Emulator: the call never reaches the mint/store path. It answers HTTP 400 with __type InvalidRequestException and no FleetAttributes at all, from one of the two pre-flight refusals the Anywhere branch of services/service-com-amazonaws-gamelift-gamelift/src/ops/create_fleet.rs applies before anything is minted: (a) managed_only_member_refusal, which treats BuildId, ScriptId, EC2InstanceType, EC2InboundPermissions, NewGameSessionProtectionPolicy, RuntimeConfiguration, ResourceCreationLimitPolicy and FleetType as members an Anywhere create "may not carry" and refuses with the fixed text "The field '<member>' must be blank." (text-valued members) or "The field '<member>' must be null." (structured members), the variable part being the member name taken from the request; or (b) the locations check, which refuses with the fixed text "Location configuration(s) cannot be empty." when Locations is absent or empty. Hypothesis: the recorded request is an Anywhere create that also states a RuntimeConfiguration — the fixture then goes on to exercise UpdateRuntimeConfiguration on that Anywhere fleet — and refusal (a) fires on RuntimeConfiguration, a member AWS accepts on an Anywhere create; the message AWS would have to produce for this request is no message at all, because AWS returns 200. Neither the model nor the recording states that any of these members is forbidden on an Anywhere fleet: the model documents the Anywhere parameters as the ones that are REQUIRED, not as the only ones permitted, so deriving a refusal list from that paragraph over-constrains the operation.
Why: a client that stands up an Anywhere fleet — the documented path for hosting on on-premises or local compute, and for testing — gets a hard validation failure for a well-formed request, and cannot proceed to RegisterCompute, UpdateRuntimeConfiguration, DescribeFleetAttributes or any game session on that fleet. Because the refusal is InvalidRequestException, an SDK surfaces it as the caller's own bug rather than as an unsupported feature, so the failure is attributed to the client's parameters.
Fix: the Anywhere branch of the CreateFleet handler's validation — stop refusing an Anywhere create for stating a member the model does not forbid (drop/narrow the managed-only member list), and keep the required-parameter checks aligned with what the model actually requires, so an Anywhere create falls through to the existing mint/store path that already stamps Status ACTIVE, CertificateConfiguration DISABLED and PlayerGatewayMode DISABLED.
Traces: gamelift-runtime-configuration-update-on-anywhere-fleet#setup#2.

No open issue carries this replay key. The nearest open GameLift issues cover other faults and do NOT cover this one: 20261029T183132Z-gamelift-responses-omit-modeled-fields-matchmaking-defaults-terminationtime.md is about members OMITTED from otherwise-successful responses (this call returns no FleetAttributes at all, with status 400); 20261229T143122Z-gamelift-createcontainerfleet-stub.md is about CreateContainerFleet, a different operation; 20261229T145018Z-gamelift-s3-gamelift-builds-from-s3-no-role-object-pre.md is about build ingestion for managed EC2 fleets.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator built from this checkout (68 fixtures, 617 steps, 445 passed, score 72.1%).

gamelift-runtime-configuration-update-on-anywhere-fleet#setup#2, operation CreateFleet, verdict mismatch:
  status: expected 200, got 400
  $.FleetAttributes: missing — expected {'CertificateConfiguration': {'CertificateType': 'DISABLED'}, 'ComputeType': 'ANYWHERE', 'CreationTime': '<shaped-not-asserted>', 'Description': 'sim2real anywhere fleet', 'FleetArn': '<shaped-not-asserted>', 'FleetId': '<shaped-not-asserted>', 'MetricGroups': ['default'], 'Name': 'sim2real-probe-gl-fleet-c11e37bd', 'PlayerGatewayMode': 'DISABLED', 'Status': 'ACTIVE'}, got None.
  divergence_key: service=gamelift|CreateFleet|status=200->400|keys=$.FleetAttributes,status

In the recorded expectation the fleet name, description, creation time and the FleetId/FleetArn are per-run values and are NOT the requirement; what is required is the 200 status and the members themselves: ComputeType 'ANYWHERE', Status 'ACTIVE', CertificateConfiguration.CertificateType 'DISABLED' in the absence of a stated certificate configuration, PlayerGatewayMode 'DISABLED', the request's MetricGroups echoed back, and a FleetId matching the modeled ^[a-z]*fleet-[a-zA-Z0-9\-]+$ with the matching fleet ARN.

Supporting source state: services/service-com-amazonaws-gamelift-gamelift/src/ops/create_fleet.rs — managed_only_member_refusal (lines ~324-361) builds "The field '<member>' must be blank."/"The field '<member>' must be null." for BuildId, ScriptId, EC2InstanceType, EC2InboundPermissions, NewGameSessionProtectionPolicy, RuntimeConfiguration, ResourceCreationLimitPolicy and FleetType, and the ANYWHERE branch (lines ~440-454) returns that refusal, or "Location configuration(s) cannot be empty.", as InvalidRequestException before the fleet is minted; the ACTIVE/DISABLED stamping this request should have reached is at lines ~547-653.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (simparity-wire-aws-v1).
2. Re-replay gamelift-runtime-configuration-update-on-anywhere-fleet, step setup#2: it is a CreateFleet with ComputeType ANYWHERE.
3. Observe HTTP 400 InvalidRequestException instead of HTTP 200 with FleetAttributes; read the response's $.Message to see which of the handler's two Anywhere pre-flight refusals fired ("The field '<member>' must be blank./must be null." from managed_only_member_refusal, or "Location configuration(s) cannot be empty.").
4. Directly: call CreateFleet with Name, Description, ComputeType=ANYWHERE, MetricGroups=['default'], Locations naming a custom location, and a RuntimeConfiguration, and confirm the emulator refuses it; AWS accepts the same request with 200 and a fleet in ACTIVE status.
5. After the fix, the create must answer 200 with FleetAttributes carrying ComputeType ANYWHERE, Status ACTIVE, CertificateConfiguration.CertificateType DISABLED, PlayerGatewayMode DISABLED and the supplied MetricGroups, and the remaining steps of that fixture (UpdateRuntimeConfiguration on the Anywhere fleet) must run.
