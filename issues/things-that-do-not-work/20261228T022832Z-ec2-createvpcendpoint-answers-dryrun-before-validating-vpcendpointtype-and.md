Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-vpce-traj-endpoint-lookup-mistakes
Issue-Step: task#14
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-vpce-traj-endpoint-lookup-mistakes
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateVpcEndpoint|4xx->4xx|$.Response.Errors.Error.Code
Issue-Key: ec2|CreateVpcEndpoint|4xx->4xx|$.Response.Errors.Error.Message
Issue-Related: 20261227T074755Z-ec2-dryrun-and-parameter-validation-are-ordered-wrongly.md
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 4ad7a969d9285f934df58be0d4fb1ba64567b4ab

# EC2 CreateVpcEndpoint answers DryRun before validating VpcEndpointType and misspells InvalidVpcId.NotFound

> _Note: this issue was identified against the code base at commit `4ad7a969d9285f934df58be0d4fb1ba64567b4ab`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpcEndpoint

## Description
CreateVpcEndpoint refusals diverge from AWS in two ways: a DryRun request whose VpcEndpointType is unrecognized is answered with the DryRun short-circuit instead of the refusal, and the not-found refusal for an unknown VpcId carries a misspelled error code and emulator-authored wording. Two net-new divergence clusters on ec2 CreateVpcEndpoint are bundled here; a fixer must close BOTH.

Cause 1 of 2 (fixture ec2-vpce-traj-endpoint-lookup-mistakes, step task#14) - DryRun=true with an unrecognized VpcEndpointType.
  AWS: Smithy com.amazonaws.ec2#CreateVpcEndpoint takes DryRun (Boolean) and VpcEndpointType (enum VpcEndpointType: Interface, Gateway, GatewayLoadBalancer, Resource, ServiceNetwork, Tunnel). DryRun is evaluated AFTER request validation: a DryRun request AWS would refuse gets the operation's normal 400 refusal, and only a request that would otherwise succeed gets HTTP 412 / Code 'DryRunOperation' / 'Request would have succeeded, but DryRun flag is set.'. The recorded refusal here is HTTP 400, Code 'InvalidVpcEndpointType', message 'Unrecognized VPC endpoint type <value>, expected one of [Gateway, Interface, GatewayLoadBalancer]' - the bracketed list and the surrounding words are fixed text, '<value>' is the VpcEndpointType as sent (the recording's lowercase 'interface' is the request's own value, not part of the template; the three listed types are the publicly creatable subset of the enum).
  Emulator: HTTP 412, Code 'DryRunOperation', message 'Request would have succeeded, but DryRun flag is set.' - the DryRun short-circuit runs before the enum is checked.
  Why: a client using DryRun as a pre-flight check is told an invalid request would have succeeded and only discovers the refusal on the real call, so pre-flight validation is worthless for this operation.
  Fix: the CreateVpcEndpoint handler's ordering - validate VpcEndpointType (and the rest of the input) before applying the DryRun short-circuit.
  Traces: ec2-vpce-traj-endpoint-lookup-mistakes#task#14. Open issue 20261227T074755Z-ec2-dryrun-and-parameter-validation-are-ordered-wrongly.md describes the same ordering fault and mentions this fixture, but the replay reports this cluster as unowned (no open issue carries its fixture#step replay key), so it is filed here; see also 20261224T112456Z-ec2-runinstances-ena-queue-limits-and-dryrun-ordering.md and 20261226T031847Z-ec2-createvpnconcentrator-rejects-an-out-of-enum-type.md for the same fault on other operations.

Cause 2 of 2 (fixture ec2-vpce-traj-endpoint-lookup-mistakes, step task#16) - CreateVpcEndpoint naming a VPC that does not exist.
  AWS: VpcId is @required (target VpcId) and the reference is resolved against account state; the recorded refusal is HTTP 400, Code 'InvalidVpcId.NotFound' (note the 'Id' capitalisation AWS uses for this code on CreateVpcEndpoint) with message 'The Vpc Id <vpc-id> does not exist' - fixed text 'The Vpc Id ' + ' does not exist' with the vpc id taken verbatim from the request and UNQUOTED.
  Emulator: HTTP 400 with Code 'InvalidVpcID.NotFound' (capital 'ID') and message "The vpc ID '<vpc-id>' does not exist" - different code spelling, different capitalisation of 'Vpc Id', and the id wrapped in single quotes.
  Why: clients and SDK retry/branching logic match the error code exactly, so 'InvalidVpcID.NotFound' is an unrecognised code and the not-found case is handled as a generic failure; message assertions recorded against AWS also fail.
  Fix: the CreateVpcEndpoint handler's VPC lookup error construction (error code constant and message template).
  Traces: ec2-vpce-traj-endpoint-lookup-mistakes#task#16 (cluster also covers #task#17).

## Evidence
Cause 1 - ec2-vpce-traj-endpoint-lookup-mistakes#task#14: status expected 400, got 412; $.Response.Errors.Error.Code expected 'InvalidVpcEndpointType', got 'DryRunOperation'; $.Response.Errors.Error.Message expected 'Unrecognized VPC endpoint type interface, expected one of [Gateway, Interface, GatewayLoadBalancer]', got 'Request would have succeeded, but DryRun flag is set.'. Cluster affected_count=1, stub_path empty, owned_by empty.

Cause 2 - ec2-vpce-traj-endpoint-lookup-mistakes#task#16: status 400 expected and 400 returned; $.Response.Errors.Error.Code expected 'InvalidVpcId.NotFound', got 'InvalidVpcID.NotFound'; $.Response.Errors.Error.Message expected 'The Vpc Id vpc-0a1b2c3d4e5f60718 does not exist', got "The vpc ID 'vpc-0a1b2c3d4e5f60718' does not exist" (the vpc id is the request's value, the rest is fixed text). Cluster affected_count=2 (also #task#17), stub_path empty, owned_by empty.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture ec2-vpce-traj-endpoint-lookup-mistakes step task#14 - CreateVpcEndpoint with DryRun=true and a VpcEndpointType outside the enum. Observe HTTP 412 / 'DryRunOperation' where AWS answers HTTP 400 / 'InvalidVpcEndpointType' with the 'Unrecognized VPC endpoint type ...' message.
3. Cause 2: replay the same fixture steps task#16 and task#17 - CreateVpcEndpoint naming a nonexistent VpcId. Observe Code 'InvalidVpcID.NotFound' and the quoted lowercase message where AWS answers 'InvalidVpcId.NotFound' / 'The Vpc Id <vpc-id> does not exist'.
