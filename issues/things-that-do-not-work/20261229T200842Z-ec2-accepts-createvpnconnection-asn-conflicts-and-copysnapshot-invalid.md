Issue-Source: trace-sweep-divergence
Issue-Trace: ec2-vpn-connection-same-asn-gateways-refused
Issue-Step: task#7
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: ec2-vpn-connection-same-asn-gateways-refused ec2-volume-snapshot-copy-lifecycle
Issue-Shape-Id: com.amazonaws.ec2#AmazonEC2
Issue-Key: ec2|CreateVpnConnection|4xx->2xx|$.Response
Issue-Key: ec2|CreateVpnConnection|4xx->2xx|status
Issue-Key: ec2|DescribeVpnConnections|2xx->2xx|$.DescribeVpnConnectionsResponse.vpnConnectionSet
Issue-Key: ec2|CopySnapshot|4xx->2xx|$.Response
Issue-Key: ec2|CopySnapshot|4xx->2xx|status
Issue-Finder-Service: com.amazonaws.ec2#AmazonEC2
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2
Issue-Commit: 62c91f1366a03d602b7b1a8c3e830cca4e175faf

# ec2 accepts CreateVpnConnection ASN conflicts and CopySnapshot invalid snapshot ids as 200 (3 causes)

> _Note: this issue was identified against the code base at commit `62c91f1366a03d602b7b1a8c3e830cca4e175faf`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpnConnection

## Description
Three net-new causes where the emulator creates a resource AWS refuses to create: a cross-member consistency check and an identifier syntax check are both missing from the create path, so the call succeeds with 200 and the emulator's state then carries a resource that cannot exist in AWS. A fixer must close ALL THREE before submitting.

Cause 1 of 3: CreateVpnConnection accepts a customer gateway and a virtual private gateway that share an ASN.
AWS: Smithy: CreateVpnConnection.CustomerGatewayId (required, CustomerGatewayId), VpnGatewayId (VpnGatewayId), Type (required); the operation declares no modelled errors, so the refusal is common-error shaped - recorded behavior only for the rule itself. EC2 requires the two ends of an IPsec/BGP tunnel to sit in different autonomous systems and refuses the create when the customer gateway's BgpAsn equals the virtual private gateway's AmazonSideAsn. Recorded response: HTTP 400, Code 'AsnConflict', Message 'The ASN of the specified customer gateway and virtual private gateway are the same.' - entirely fixed text, naming neither ASN nor either gateway id.
Emulator: HTTP 200 - the VPN connection is created.
Why: the check is the only thing that tells a caller its two ASNs collide. A client (or an IaC provider) building a hybrid-network topology gets a connection object back, records it as healthy, and only discovers the misconfiguration when BGP never establishes - which the emulator never models, so the failure is invisible in the emulator forever.
Fix: CreateVpnConnection's validation - compare the resolved customer gateway's BgpAsn against the virtual private gateway's AmazonSideAsn after both are looked up and refuse with AsnConflict before any connection state is written.
Traces: ec2-vpn-connection-same-asn-gateways-refused#task#7.

Cause 2 of 3: because cause 1 writes state, DescribeVpnConnections then serves a connection that must not exist.
AWS: Smithy: DescribeVpnConnections.VpnConnections -> VpnConnectionList (xmlName vpnConnectionSet). Recorded response after the refused create: HTTP 200 with an EMPTY vpnConnectionSet.
Emulator: HTTP 200 with a populated vpnConnectionSet - one item carrying the whole connection (category 'VPN', gatewayAssociationState 'associating', the full options/tunnelOptionSet tree including generated pre-shared keys and outside addresses).
Why: this is how the missing refusal becomes durable. Any reconciliation loop or drift detector listing VPN connections now sees a resource it never successfully created, and an idempotent 'create if absent' flow stops creating the real one.
Fix: the VPN-connection state written by CreateVpnConnection - once cause 1 refuses before the write, this read-back follows; no separate change to DescribeVpnConnections' serializer should be needed beyond confirming it emits an empty vpnConnectionSet rather than omitting the element.
Traces: ec2-vpn-connection-same-asn-gateways-refused#task#9.

Cause 3 of 3: CopySnapshot accepts a SourceSnapshotId that is not a well-formed snapshot id.
AWS: Smithy: CopySnapshot.SourceSnapshotId (required, String) and SourceRegion (required); no modelled errors, so the refusal is common-error shaped - recorded behavior only for the classification. EC2 validates the source id's syntax before it starts the copy. Recorded response: HTTP 400, Code 'InvalidParameterValue', Message 'The specified snapshotId is invalid' - entirely fixed text; AWS does NOT echo the rejected value here, so the message has no variable part.
Emulator: HTTP 200 - a copy is started and a destination SnapshotId is minted for a source that does not exist.
Why: the caller is handed a snapshot id for a copy whose source was never valid. Every subsequent describe/delete/register against that id operates on a phantom snapshot, and a backup or AMI-promotion workflow that treats a 200 from CopySnapshot as 'the data is being copied' reports success for data that was never read.
Fix: CopySnapshot's validation - validate SourceSnapshotId's syntax (and the source's existence in the named SourceRegion) and refuse with InvalidParameterValue and AWS's fixed sentence before any destination snapshot is minted.
Traces: ec2-volume-snapshot-copy-lifecycle#task#2.

Related open issues that do NOT cover these: 20261226T031847Z-ec2-createvpnconcentrator-rejects-an-out-of-enum-type.md concerns CreateVpnConcentrator's enum/DryRun ordering, not the ASN cross-check; neither of these fixtures' steps is owned by an open issue.

## Evidence
Cause 1 - ec2-vpn-connection-same-asn-gateways-refused#task#7 (CreateVpnConnection): expected status 400 with {'Errors': {'Error': {'Code': 'AsnConflict', 'Message': 'The ASN of the specified customer gateway and virtual private gateway are the same.'}}}; actual status 200 with no error document.
Cause 2 - ec2-vpn-connection-same-asn-gateways-refused#task#9 (DescribeVpnConnections): expected $.DescribeVpnConnectionsResponse.vpnConnectionSet to be empty (''); actual a populated set - {'item': {'category': 'VPN', 'gatewayAssociationState': 'associating', 'options': {...'tunnelOptionSet': {...}}}} (status 200 both sides).
Cause 3 - ec2-volume-snapshot-copy-lifecycle#task#2 (CopySnapshot): expected status 400 with {'Errors': {'Error': {'Code': 'InvalidParameterValue', 'Message': 'The specified snapshotId is invalid'}}}; actual status 200 with no error document.

## Steps to Reproduce
1. git_clone the repo and boot the emulator built from that checkout.
2. Replay the simparity-wire-aws-v1 wire corpus (replay_wire_corpus).
3. Inspect fixture ec2-vpn-connection-same-asn-gateways-refused at steps task#7 (CreateVpnConnection) and task#9 (DescribeVpnConnections), and fixture ec2-volume-snapshot-copy-lifecycle at step task#2 (CopySnapshot).
4. Both creates return 200 instead of the recorded 400 refusal, and the VPN describe then lists the connection the create should have refused.
