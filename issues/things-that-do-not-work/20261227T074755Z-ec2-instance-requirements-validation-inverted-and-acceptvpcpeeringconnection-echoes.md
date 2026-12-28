Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-instance-requirements-allowed-type-length-limit
Issue-Step: task#5
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-instance-requirements-allowed-type-length-limit ec2-instance-requirements-excluded-type-length-bound ec2-instance-requirements-virtualization-type-values ec2-instance-types-from-requirements-architecture-value-refused ec2-vpc-peering-same-region-multipath-resilience-refused
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|GetInstanceTypesFromInstanceRequirements|2xx->4xx|$.GetInstanceTypesFromInstanceRequirementsResponse
Issue-Key: ec2|GetInstanceTypesFromInstanceRequirements|2xx->4xx|status
Issue-Key: ec2|GetInstanceTypesFromInstanceRequirements|4xx->2xx|$.Response
Issue-Key: ec2|GetInstanceTypesFromInstanceRequirements|4xx->2xx|status
Issue-Key: ec2|AcceptVpcPeeringConnection|2xx->2xx|$.AcceptVpcPeeringConnectionResponse.vpcPeeringConnection.tagSet
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 186e723e08212e543edb940c1482f4fd95c93aac

# EC2 instance-requirements validation inverted and AcceptVpcPeeringConnection echoes tagSet

> _Note: this issue was identified against the code base at commit `186e723e08212e543edb940c1482f4fd95c93aac`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetInstanceTypesFromInstanceRequirements

## Description
Three net-new divergence clusters on ec2: GetInstanceTypesFromInstanceRequirements refuses requests AWS accepts and accepts requests AWS refuses, and AcceptVpcPeeringConnection returns a tagSet AWS leaves empty. A fixer must close all three.

Cause 1 of 3 (fixture ec2-instance-requirements-allowed-type-length-limit, step task#5) — GetInstanceTypesFromInstanceRequirements with AllowedInstanceTypes / ExcludedInstanceTypes entries at their length bound. AWS: the request is accepted and answered HTTP 200 with a GetInstanceTypesFromInstanceRequirementsResponse carrying requestId and an instanceTypeSet (possibly empty); the member length bounds are what the model constrains (Smithy: GetInstanceTypesFromInstanceRequirements input ArchitectureTypes @length 0-3, VirtualizationTypes @length 0-2, InstanceRequirements required), and the per-entry length limit for allowed/excluded type patterns is recorded behavior only. Emulator: HTTP 400 with no response body at all for that element. Why: a client that enumerates candidate instance types with a legal allowed/excluded list is refused outright, so attribute-based selection cannot be exercised. Fix: the GetInstanceTypesFromInstanceRequirements validation stage (the allowed/excluded instance-type entry length check).
Cause 2 of 3 (fixture ec2-instance-requirements-virtualization-type-values, step task#3) — the same operation with a VirtualizationTypes value outside its enum. AWS: HTTP 400, Code 'InvalidParameterValue', message "Request contains an invalid value '<value>' for VirtualizationTypes. Valid values: [hvm, paravirtual]" — fixed text with the request's value substituted and the bracketed list fixed (Smithy VirtualizationType enum: hvm, paravirtual; the same shape of refusal applies to ArchitectureTypes). Emulator: HTTP 200 with a normal result, i.e. no validation at all.
Cause 3 of 3 (fixture ec2-vpc-peering-same-region-multipath-resilience-refused, step task#9) — AcceptVpcPeeringConnection on a tagged peering connection. AWS: the accepted connection in the response carries an empty tagSet (recorded behavior only; the model only shapes VpcPeeringConnection.Tags). Emulator: it serializes the requester's tag set into $.AcceptVpcPeeringConnectionResponse.vpcPeeringConnection.tagSet. Why: a client diffing the accept response against DescribeVpcPeeringConnections sees tags appear and disappear between calls. Fix: the AcceptVpcPeeringConnection response serializer.

The open issue "ec2 — 9 net-new causes: GetInstanceTypesFromInstanceRequirements validates almost nothing..." (20261226T185011Z) describes the same operation's validation gap for other inputs but carries neither of these two replay keys.

## Evidence
ec2-instance-requirements-allowed-type-length-limit#task#5: status expected 200, got 400; $.GetInstanceTypesFromInstanceRequirementsResponse missing (expected {'requestId': ..., 'instanceTypeSet': ''}, got None). Cluster also covers ec2-instance-requirements-excluded-type-length-bound#task#2 and #task#3.
ec2-instance-requirements-virtualization-type-values#task#3: status expected 400, got 200; $.Response missing (expected {'Errors': {'Error': {'Code': 'InvalidParameterValue', 'Message': "Request contains an invalid value 'hvm-nitro' for VirtualizationTypes. Valid values: [hvm, paravirtual]"}}}). Cluster also covers #task#4 and ec2-instance-types-from-requirements-architecture-value-refused#task#2 and #task#3.
ec2-vpc-peering-same-region-multipath-resilience-refused#task#9 (status 200 vs 200): $.AcceptVpcPeeringConnectionResponse.vpcPeeringConnection.tagSet expected '' (empty), got {'item': [{'key': 'Name', ...}, {'key': 'sim2real', ...}]} — the tag keys come from the request, the requirement is that the member is empty.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus.
2. Replay ec2-instance-requirements-allowed-type-length-limit step task#5 (allowed/excluded instance-type entry at its length bound) — the emulator answers 400 where the recording answers 200.
3. Replay ec2-instance-requirements-virtualization-type-values step task#3 (VirtualizationTypes outside its enum) — the emulator answers 200 where the recording answers 400 InvalidParameterValue.
4. Replay ec2-vpc-peering-same-region-multipath-resilience-refused step task#9 and inspect vpcPeeringConnection.tagSet in the AcceptVpcPeeringConnection response.
