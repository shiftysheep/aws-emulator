Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: ec2__secretsmanager.one-tunnel-moved-to-secrets-manager-storage-leaves-the-other-key-standard ec2__secretsmanager.tunnel-key-with-a-leading-zero-never-reaches-the-key-secret-rejected ec2__secretsmanager.tunnel-status-for-an-address-outside-the-psk-secret-rejected
Issue-Key: ec2|ModifyVpnTunnelOptions|MissingParameter
Issue-Key: ec2|CreateVpnConnection|InvalidParameterValue
Issue-Finder-Service: com.amazonaws.secretsmanager#secretsmanager
Issue-Trace-Services: com.amazonaws.ec2#AmazonEC2 com.amazonaws.secretsmanager#secretsmanager
Issue-Commit: 8c51e8625d8880c2e9c63109ee2eba8eda305a6f

# ec2__secretsmanager: 2 causes — PreSharedKeyStorage=SecretsManager is refused as an invalid value, and ModifyVpnTunnelOptions demands TunnelOptions members for a storage-only change

> _Note: this issue was identified against the code base at commit `8c51e8625d8880c2e9c63109ee2eba8eda305a6f`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateVpnConnection

## Description
Two net-new root causes behind the three failing ec2__secretsmanager checks (none marked ALREADY FILED or OWNED). The open issues 20261114T033033Z (VPN/Client VPN refusal paths), 20261129T073638Z (ModifyVpnTunnelOptions DPD refusal wording) and 20261205T030653Z (ModifyVpnTunnelCertificate) cover other VPN causes and not these; the fixed issue 20261216T053217Z-ec2-request-validation-refusals… covers other request-validation messages, not preSharedKeyStorage.

Cause 1 of 2: Secrets Manager pre-shared-key storage is not supported at all.
AWS: Smithy ec2 CreateVpnConnection input member PreSharedKeyStorage — "Specifies the storage mode for the pre-shared key (PSK). Valid values are Standard (stored in the Site-to-Site VPN service) or SecretsManager (stored in Amazon Web Services Secrets Manager)." A connection created with SecretsManager becomes available carrying VpnConnection.PreSharedKeyArn, "The Amazon Resource Name (ARN) of the Secrets Manager secret storing the pre-shared key(s) for the VPN connection", and that secret's SecretString is a JSON object keyed by each tunnel's OutsideIpAddress holding that tunnel's key.
Emulator: CreateVpnConnection with PreSharedKeyStorage="SecretsManager" is refused InvalidParameterValue "Value (SecretsManager) for parameter preSharedKeyStorage is invalid. Expected: Standard." — the emulator's own sentence, naming the only mode it implements. (In that message the fixed text is "Value (…) for parameter preSharedKeyStorage is invalid. Expected: …"; the parenthesised value is the request's and would be a genuinely invalid value in AWS's own refusal, which SecretsManager is not.)
Why: the entire Secrets-Manager-backed PSK surface is unreachable — no connection ever publishes PreSharedKeyArn, so no key secret exists to read, rotate or diff, and every downstream check (per-tunnel key updates, GetActiveVpnTunnelStatus against the secret's addresses) is blocked at setup.
Fix: CreateVpnConnection's parameter validation plus the connection's PSK storage state — accept SecretsManager, mint the per-connection key secret, and serialize PreSharedKeyArn on the VpnConnection.
Traces: ec2__secretsmanager.tunnel-key-with-a-leading-zero-never-reaches-the-key-secret-rejected, ec2__secretsmanager.tunnel-status-for-an-address-outside-the-psk-secret-rejected.

Cause 2 of 2: a storage-only ModifyVpnTunnelOptions is rejected as missing its TunnelOptions.
AWS: Smithy ec2 ModifyVpnTunnelOptions takes a required TunnelOptions (ModifyVpnTunnelOptionsSpecification) beside VpnConnectionId, VpnTunnelOutsideIpAddress and PreSharedKeyStorage. Recorded behavior: a request that states TunnelOptions as an empty specification and PreSharedKeyStorage=SecretsManager is accepted — it moves that one tunnel's key into the connection's Secrets Manager secret (the connection comes back available with PreSharedKeyArn) and leaves the other tunnel on Standard storage with its generated key.
Emulator: the same call is refused MissingParameter "The request must include the TunnelOptions parameter. Add the required parameter and retry the request." (fixed text naming the member), so the modify never happens.
Why: the only API path that migrates one tunnel's key to Secrets Manager is closed; a caller cannot change PSK storage without also restating tunnel options.
Fix: ModifyVpnTunnelOptions' input validation — an empty TunnelOptions specification is present, not missing, and PreSharedKeyStorage alone is a valid change.
Traces: ec2__secretsmanager.one-tunnel-moved-to-secrets-manager-storage-leaves-the-other-key-standard.

## Evidence
Cause 1: botocore.exceptions.ClientError: An error occurred (InvalidParameterValue) when calling the CreateVpnConnection operation: Value (SecretsManager) for parameter preSharedKeyStorage is invalid. Expected: Standard. — raised on create_vpn_connection(Type="ipsec.1", CustomerGatewayId=…, VpnGatewayId=…, PreSharedKeyStorage="SecretsManager", Options={"StaticRoutesOnly": True}). Expected: the connection is created and becomes available with Options.TunnelOptions and a PreSharedKeyArn naming a secret whose JSON maps each tunnel's OutsideIpAddress to its key.
Cause 2: botocore.exceptions.ClientError: An error occurred (MissingParameter) when calling the ModifyVpnTunnelOptions operation: The request must include the TunnelOptions parameter. Add the required parameter and retry the request. — raised on modify_vpn_tunnel_options(VpnConnectionId=…, VpnTunnelOutsideIpAddress=<the tunnel's outside address>, TunnelOptions={}, PreSharedKeyStorage="SecretsManager"). Expected: accepted, after which DescribeVpnConnections reports the connection available with PreSharedKeyArn and only the named tunnel moved.

## Steps to Reproduce
Cause 1: CreateCustomerGateway + CreateVpnGateway, attach, then CreateVpnConnection(Type="ipsec.1", PreSharedKeyStorage="SecretsManager", Options={StaticRoutesOnly: true}) — refused InvalidParameterValue.
Cause 2: create a Standard-storage VPN connection, wait for available, then ModifyVpnTunnelOptions(VpnConnectionId, VpnTunnelOutsideIpAddress=<first tunnel's outside address>, TunnelOptions={}, PreSharedKeyStorage="SecretsManager") — refused MissingParameter.
