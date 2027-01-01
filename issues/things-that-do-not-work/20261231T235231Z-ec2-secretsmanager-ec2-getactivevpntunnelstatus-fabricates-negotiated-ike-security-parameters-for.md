Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__secretsmanager.tunnel-status-for-an-address-outside-the-psk-secret-rejected
Issue-Key: ec2__secretsmanager.tunnel-status-for-an-address-outside-the-psk-secret-rejected|run#27|AssertionError|assert status == {"ProvisioningStatus": "available"}, (
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 570bfe0d7a94e7e89b30947885007ce3f71d74ca

# EC2 GetActiveVpnTunnelStatus fabricates negotiated IKE security parameters for a tunnel with no IKE peer

> _Note: this issue was identified against the code base at commit `570bfe0d7a94e7e89b30947885007ce3f71d74ca`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetActiveVpnTunnelStatus

## Description
Cause 1 of 1: GetActiveVpnTunnelStatus reports Phase 1/Phase 2 IKE negotiation results for a tunnel that has never completed an IKE negotiation.
Failing check id: ec2__secretsmanager.tunnel-status-for-an-address-outside-the-psk-secret-rejected

AWS: Smithy (services/service-com-amazonaws-ec2-amazonec2/smithy-model/com-amazonaws-ec2-amazonec2.json) models GetActiveVpnTunnelStatus -> GetActiveVpnTunnelStatusResult.ActiveVpnTunnelStatus of shape com.amazonaws.ec2#ActiveVpnTunnelStatus. The operation's own doc is "Returns the currently negotiated security parameters for an active VPN tunnel, including IKE version, DH groups, encryption algorithms, and integrity algorithms", and EVERY member of ActiveVpnTunnelStatus is optional: Phase1EncryptionAlgorithm ("The encryption algorithm negotiated in Phase 1 IKE negotiations"), Phase2EncryptionAlgorithm, Phase1IntegrityAlgorithm, Phase2IntegrityAlgorithm, Phase1DHGroup ("The Diffie-Hellman group number being used in Phase 1 IKE negotiations"), Phase2DHGroup, IkeVersion ("The version of the Internet Key Exchange (IKE) protocol being used"), ProvisioningStatus, ProvisioningStatusReason, Phase1AdditionalKeyExchanges, Phase2AdditionalKeyExchanges. These members report what an IKE session actually negotiated, not what the connection is permitted to negotiate. For a Site-to-Site VPN connection whose customer gateway address is an unreachable (RFC 5737 documentation) address, no IKE peer ever answers, so no Phase 1 or Phase 2 parameters have been negotiated and AWS populates only the provisioning state: the recorded response is exactly {"ProvisioningStatus": "available"}, every negotiation member absent. Recorded behavior only for the exact set of members AWS omits; the model states only that they carry negotiated values.

Emulator: the same call, for a tunnel of an ipsec.1 connection in state 'available' with PreSharedKeyStorage=SecretsManager and an unreachable customer gateway, returns HTTP 200 with a fully populated status: {'Phase1EncryptionAlgorithm': 'AES128', 'Phase2EncryptionAlgorithm': 'AES128', 'Phase1IntegrityAlgorithm': 'SHA1', 'Phase2IntegrityAlgorithm': 'SHA1', 'Phase1DHGroup': 2, 'Phase2DHGroup': 2, 'IkeVersion': 'ikev1', 'ProvisioningStatus': 'available'}. The handler's own module doc says the values are "read off this service's own state (the tunnels a connection was brought up with, and the lists of values each tunnel may negotiate with)" — i.e. the emulator reports the tunnel's PERMITTED algorithm/group/IKE-version lists (the first or weakest entry of each) as if they had been negotiated. The algorithm names, group numbers and IKE version in the quoted response are that run's values; the defect is that any negotiation member is present at all when no negotiation has happened, not that these particular values were chosen.

Why: a client cannot distinguish a tunnel whose IKE session is actually up from one that has never come up. Tooling that reads GetActiveVpnTunnelStatus to confirm a tunnel negotiated the policy it was configured with (or to alert when a tunnel has no live Phase 2 SA) reads a healthy, fully negotiated tunnel against a connection that has no peer. Reporting the permitted lists as negotiated results also makes the operation indistinguishable from reading DescribeVpnConnections' TunnelOptions, which is what it is supposed to complement. Because this failure is raised before the check reaches the foreign-address assertions, the InvalidParameter refusal for an address that is not one of the connection's tunnel outside addresses, and the assertion that a refused status call leaves the pre-shared key secret untouched, are left unverified by this run.

Fix: the status derivation in the ec2 service's state layer, state::active_vpn_tunnel_status (called from the handler), must not synthesise negotiation results from the tunnel's permitted option lists. It should carry negotiated Phase 1/Phase 2 parameters only when the emulator models an established IKE session for that tunnel, and otherwise emit ActiveVpnTunnelStatus with only ProvisioningStatus (plus ProvisioningStatusReason where one applies), leaving every negotiation member unset.

Note on the already-filed set: 20261114T033033Z-ec2-getactivevpntunnelstatus-stub.md (status fixed) implemented this operation out of its 501 scaffold; that fix made the call answer 200, and this is a fidelity defect in the body it now serves, not a refusal, so it is filed as a new defect rather than a reopen. No open ec2 issue names GetActiveVpnTunnelStatus.

## Evidence
Check: ec2__secretsmanager.tunnel-status-for-an-address-outside-the-psk-secret-rejected [mismatch]

Assertion (check line 146, run over each of the connection's two tunnel outside addresses):
    status = ec2.get_active_vpn_tunnel_status(VpnConnectionId=vpn_id, VpnTunnelOutsideIpAddress=ip)["ActiveVpnTunnelStatus"]
    # No IKE peer ever answers, so only the provisioning state is reported.
    assert status == {"ProvisioningStatus": "available"}

Expected (AWS): {'ProvisioningStatus': 'available'}
Actual (emulator): {'Phase1EncryptionAlgorithm': 'AES128', 'Phase2EncryptionAlgorithm': 'AES128', 'Phase1IntegrityAlgorithm': 'SHA1', 'Phase2IntegrityAlgorithm': 'SHA1', 'Phase1DHGroup': 2, 'Phase2DHGroup': 2, 'IkeVersion': 'ikev1', 'ProvisioningStatus': 'available'}

AssertionError: GetActiveVpnTunnelStatus for tunnel 3.0.0.2 answered {'Phase1EncryptionAlgorithm': 'AES128', 'Phase2EncryptionAlgorithm': 'AES128', 'Phase1IntegrityAlgorithm': 'SHA1', 'Phase2IntegrityAlgorithm': 'SHA1', 'Phase1DHGroup': 2, 'Phase2DHGroup': 2, 'IkeVersion': 'ikev1', 'ProvisioningStatus': 'available'}
(The tunnel address 3.0.0.2 and the algorithm values are this run's values; the divergence is the presence of the negotiation members.)

Status code: 200 in both AWS and the emulator — only the response body diverges; no error code or message is involved.

Model: com.amazonaws.ec2#ActiveVpnTunnelStatus — all eleven members optional; the eight negotiation-related members are documented as what was "negotiated in Phase 1/Phase 2 IKE negotiations" / "being used".

Handler: services/service-com-amazonaws-ec2-amazonec2/src/ops/get_active_vpn_tunnel_status.rs lines 204-219 build the output from state::active_vpn_tunnel_status(record, tunnel); the module header (lines 8-13) states the values come from "the lists of values each tunnel may negotiate with".

## Steps to Reproduce
1. Boot the emulator (ec2 + secretsmanager).
2. CreateCustomerGateway with Type=ipsec.1 and a PublicIp that no IKE peer answers on (e.g. an RFC 5737 198.51.100.x address), and CreateVpnGateway with Type=ipsec.1; wait for the gateway to be 'available'.
3. CreateVpnConnection(CustomerGatewayId, VpnGatewayId, Type='ipsec.1', PreSharedKeyStorage='SecretsManager', Options={'StaticRoutesOnly': True, 'TunnelOptions': [{'PreSharedKey': k1}, {'PreSharedKey': k2}]}); wait until DescribeVpnConnections reports State='available'.
4. Read the two tunnels' OutsideIpAddress values from the connection's Options.TunnelOptions.
5. For each outside address, call GetActiveVpnTunnelStatus(VpnConnectionId=<id>, VpnTunnelOutsideIpAddress=<address>).
6. Observe the returned ActiveVpnTunnelStatus carries Phase1/Phase2 encryption and integrity algorithms, Phase1/Phase2 DH groups and IkeVersion alongside ProvisioningStatus. AWS returns {'ProvisioningStatus': 'available'} only, because no IKE negotiation has taken place with the unreachable peer.
