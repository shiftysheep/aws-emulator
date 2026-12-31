Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: secretsmanager__transfer.vpc-lattice-connector-without-host-key-learns-it-from-test-connection secretsmanager__transfer.connector-secret-named-by-name-rejected secretsmanager__transfer.update-connector-duplicate-secret-version-stages-rejected secretsmanager__transfer.connector-authenticates-through-the-second-ordered-secret-version-stage secretsmanager__transfer.update-connector-user-secret-id-swaps-the-credentials-test-connection-presents
Issue-Key: secretsmanager__transfer.vpc-lattice-connector-without-host-key-learns-it-from-test-connection|run#35|KeyError|endpoint_id = server["EndpointDetails"]["VpcEndpointId"]
Issue-Key: secretsmanager__transfer.connector-secret-named-by-name-rejected|_refusal#14|AssertionError|raise AssertionError(f"expected a refusal, but the call succeeded: {result!r}")
Issue-Key: secretsmanager__transfer.update-connector-duplicate-secret-version-stages-rejected|run#10|AssertionError|assert got == ("InvalidRequestException",
Issue-Key: secretsmanager__transfer.connector-authenticates-through-the-second-ordered-secret-version-stage|_until#40|Timeout|time.sleep(pause_s)
Issue-Key: secretsmanager__transfer.update-connector-user-secret-id-swaps-the-credentials-test-connection-presents|_until#34|Timeout|time.sleep(pause_s)
Issue-Finder-Service: com.amazonaws.transfer#TransferService
Issue-Trace-Services: com.amazonaws.secretsmanager#secretsmanager com.amazonaws.transfer#TransferService
Issue-Commit: 5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c

# secretsmanager__transfer: 4 causes — DescribeServer omits EndpointDetails.VpcEndpointId for a VPC server, CreateConnector accepts a non-ARN UserSecretId, duplicate OrderedUserSecretVersionStages refused with the wrong error class, and TestConnection never reports Status OK

> _Note: this issue was identified against the code base at commit `5fe00ab4708bd52ae7e90c479cd5ca5b9f7fb51c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeServer, CreateConnector, UpdateConnector, TestConnection

## Description
Four distinct root causes in the Transfer Family SFTP-connector surface, all grounded in failing checks listed under the suite's `secretsmanager__transfer` heading. They are independent and must each be closed.

Cause 1 of 4 — DescribeServer omits EndpointDetails.VpcEndpointId for an EndpointType=VPC server (failing check: secretsmanager__transfer.vpc-lattice-connector-without-host-key-learns-it-from-test-connection).
AWS: Smithy: EndpointDetails$VpcEndpointId, target VpcEndpointId, @length min=max=22, @pattern ^vpce-[0-9a-f]{17}$; EndpointDetails$SecurityGroupIds documents the contract explicitly — "To retrieve current security group information, use the EC2 DescribeVpcEndpoints API with the VpcEndpointId returned in the response". So a server created with EndpointType=VPC and EndpointDetails {VpcId, SubnetIds} is described with EndpointDetails.VpcEndpointId naming a VPC endpoint that EC2 holds in that same VPC and subnet, whose ServiceName is a cell of com.amazonaws.<region>.transfer.server (i.e. com.amazonaws.<region>.transfer.server.c-<digits>).
Emulator: the DescribeServer response for such a server carries an EndpointDetails structure with no VpcEndpointId member at all — the check fails with KeyError: 'VpcEndpointId' reading server["EndpointDetails"]["VpcEndpointId"] after the server reached ONLINE. No vpce- resource appears to be created in EC2 state for the server either.
Why: a client that stands a VPC-hosted server up and then has to reach EC2 for the endpoint (to attach security groups, resolve the private DNS name, or check the endpoint's state) has nothing to look up; every VPC-endpoint-based flow dead-ends at this read.
Fix: the CreateServer handler's EndpointType=VPC path (it must materialise a VPC endpoint in EC2 state, in the requested VpcId/SubnetIds and under the transfer.server endpoint service) plus the DescribeServer response projection for EndpointDetails.

Cause 2 of 4 — CreateConnector accepts an SftpConfig.UserSecretId that is a secret NAME instead of an ARN (failing check: secretsmanager__transfer.connector-secret-named-by-name-rejected).
AWS: Smithy: SftpConnectorConfig$UserSecretId -> SecretId, @length 1..2048, documented as "The identifier must be the Amazon Resource Name (ARN) of the secret"; the model carries no @pattern, so the refusal itself is recorded behavior only. Recorded: CreateConnector with a bare secret name is refused with ValidationException and the message "1 validation error detected: Value at 'sftpConfig.userSecretId' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\w-]+:secretsmanager:[\w-]+:[0-9]{12}:secret:[0-9a-zA-Z-\/_+=.@!]+". Fixed text of that message: "1 validation error detected: Value at '" ... "' failed to satisfy constraint: Member must satisfy regular expression pattern: " plus the pattern; the only variable part is the member path, here sftpConfig.userSecretId. No connector is created (ListConnectors at that Url stays empty).
Emulator: the call succeeds with HTTP 200 and mints a connector (response {'ConnectorId': 'c-...'}), so the invalid secret reference is persisted.
Why: a client that mis-specifies the secret by name gets a connector that can never authenticate instead of an immediate, actionable 400, and the leaked connector then shows up in ListConnectors.
Fix: CreateConnector input validation for SftpConfig.UserSecretId (the ARN-shape check and its ValidationException wording), before any connector is written to state.

Cause 3 of 4 — UpdateConnector refuses duplicate OrderedUserSecretVersionStages with the wrong error code and message (failing check: secretsmanager__transfer.update-connector-duplicate-secret-version-stages-rejected).
AWS: Smithy: SftpConnectorConfig$OrderedUserSecretVersionStages -> SecretVersionStageList, @length 1..2, uniqueItems=true. Recorded: UpdateConnector with ["AWSPREVIOUS", "AWSPREVIOUS"] is refused with error code InvalidRequestException and the message "OrderedUserSecretVersionStages must not contain duplicate values" — the whole sentence is fixed text, it has no variable parts — and the connector keeps the stage list it already had.
Emulator: answers ValidationException with "1 validation error detected: Value at 'sftpConfig.orderedUserSecretVersionStages' failed to satisfy constraint: Member must have unique values" — i.e. it reports the model's uniqueItems constraint as a generic validation error instead of the service-level InvalidRequestException AWS raises for this rule.
Why: clients that branch on the error code (retry/repair logic keyed on InvalidRequestException) never see it, and the surfaced message is not the one AWS words for this rule.
Fix: UpdateConnector's SftpConfig validation — the duplicate-stage rule belongs in the operation's own validation raising InvalidRequestException, not in the generic constraint reporter.

Cause 4 of 4 — TestConnection never reports Status "OK" for an SFTP connector aimed at a SERVICE_MANAGED Transfer server whose user holds the matching public key, so the checks exhaust their budget (failing checks: secretsmanager__transfer.connector-authenticates-through-the-second-ordered-secret-version-stage, secretsmanager__transfer.update-connector-user-secret-id-swaps-the-credentials-test-connection-presents).
AWS: recorded behavior only — TestConnection on a connector whose Url is sftp://<serverId>.server.transfer.<region>.amazonaws.com, whose TrustedHostKeys hold the server's host key and whose UserSecretId holds {Username, PrivateKey} for a user registered with the matching SshPublicKeyBody, answers Status "OK"; a key the server does not accept answers Status "ERROR" with a StatusMessage distinct from the success message.
Emulator: both checks are killed at the harness's 60.0 s budget while polling TestConnection for Status "OK" ("Check timed out after 60.0s"); the OK answer never arrives. Hypothesis: TestConnection actually dials the connector Url and the emulator serves no SSH listener at that address — the same gap open issue 20261117T194758Z-transfer-sftp-data-plane-is-unreachable-no-address.md describes for the server's public endpoint; that issue does not carry these two check keys, so they are filed here.
Why: every connector credential/rotation flow is unverifiable — a client cannot confirm a connector works, and cannot distinguish a good secret from a bad one, because no TestConnection ever succeeds.
Fix: the TestConnection handler and the SFTP data plane it probes (the server address/SSH listener a SERVICE_MANAGED server is reachable on, and the user-key comparison TestConnection reports through Status/StatusMessage).

## Evidence
Cause 1: expected DescribeServer(ServerId=s-...)["Server"]["EndpointDetails"]["VpcEndpointId"] to be a vpce-<17 hex> that EC2 DescribeVpcEndpoints resolves into the request's VpcId/SubnetIds; actual: KeyError: 'VpcEndpointId' — the member is absent from the response (check ...vpc-lattice-connector-without-host-key-learns-it-from-test-connection, line 231).
Cause 2: expected ClientError ValidationException "1 validation error detected: Value at 'sftpConfig.userSecretId' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\w-]+:secretsmanager:[\w-]+:[0-9]{12}:secret:[0-9a-zA-Z-\/_+=.@!]+"; actual: HTTP 200 with {'ConnectorId': 'c-...'} — AssertionError: expected a refusal, but the call succeeded.
Cause 3: expected ('InvalidRequestException', 'OrderedUserSecretVersionStages must not contain duplicate values'); actual ('ValidationException', "1 validation error detected: Value at 'sftpConfig.orderedUserSecretVersionStages' failed to satisfy constraint: Member must have unique values").
Cause 4: expected TestConnection(ConnectorId=c-...) -> {'Status': 'OK', ...}; actual: no OK within the budget — "Error: Check timed out after 60.0s" for both checks while polling _test(tf, connector_id) for Status == 'OK'.

## Steps to Reproduce
Cause 1: ec2.CreateVpc + CreateSubnet, then transfer.CreateServer(Protocols=['AS2'] or ['SFTP'], EndpointType='VPC', EndpointDetails={'VpcId': vpc, 'SubnetIds': [subnet]}); poll DescribeServer until State=='ONLINE' and read Server.EndpointDetails.VpcEndpointId, then ec2.DescribeVpcEndpoints(VpcEndpointIds=[that id]).
Cause 2: secretsmanager.CreateSecret(Name='<base>-login', ...), then transfer.CreateConnector(AccessRole=<transfer role>, Url='sftp://<host>', SftpConfig={'UserSecretId': '<secret NAME>'}) — expect ValidationException, not 200.
Cause 3: create a secret with two versions and a connector on it, UpdateConnector(SftpConfig={'OrderedUserSecretVersionStages': ['AWSPREVIOUS','AWSCURRENT']}) (accepted), then UpdateConnector(SftpConfig={'OrderedUserSecretVersionStages': ['AWSPREVIOUS','AWSPREVIOUS']}) and inspect Error.Code/Error.Message.
Cause 4: CreateServer(EndpointType='PUBLIC', IdentityProviderType='SERVICE_MANAGED', Protocols=['SFTP'], HostKey=<pem>), CreateUser with SshPublicKeyBody=<pub of the secret's PrivateKey>, CreateSecret holding {'Username','PrivateKey'}, CreateConnector(Url='sftp://<serverId>.server.transfer.<region>.amazonaws.com', SftpConfig={'UserSecretId': <arn>, 'TrustedHostKeys': [<host pub>]}), then poll TestConnection(ConnectorId=...) for Status=='OK'.
