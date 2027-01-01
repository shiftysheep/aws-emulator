Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot-managed-integrations__lambda.account-association-refused-when-connector-returns-blank-user-rejected iot-managed-integrations__lambda.cloud-discovery-devices-reported-by-connector-function
Issue-Key: iot-managed-integrations__lambda.account-association-refused-when-connector-returns-blank-user-rejected|_refusal#19|AssertionError|raise AssertionError(f"expected a refusal, the call returned {result!r}")
Issue-Key: iot-managed-integrations__lambda.cloud-discovery-devices-reported-by-connector-function|run#33|AssertionError|assert association["AssociationState"] == "ASSOCIATION_SUCCEEDED", (
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 0a45cf4c602e8a9103b41bde6b3957553c02f154

# iot-managed-integrations: CreateAccountAssociation never runs the connector's AWS.ActivateUser — a blank userId is not refused ConflictException, and a successful activation never leaves ASSOCIATION_IN_PROGRESS (2 causes)

> _Note: this issue was identified against the code base at commit `0a45cf4c602e8a9103b41bde6b3957553c02f154`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAccountAssociation

## Description
CreateAccountAssociation on a connector destination whose cloud connector is backed by a Lambda function is accepted and answered purely from stored state: the connector function is never invoked with the AWS.ActivateUser operation, so neither the refusal that a blank activation produces nor the success state that a real activation produces is ever reached. Two distinct required behaviours are therefore wrong. The already-filed issues 20261029T193935Z-iot-managed-integrations-createaccountassociation-skips-connector-destination-resolution.md and 20261114T174703Z-iot-managed-integrations-createaccountassociation-mints-a-second-association.md are both resolved and cover destination resolution and duplicate-association conflict, not the connector invocation; neither covers what is reported here.

Cause 1 of 2: a connector that answers AWS.ActivateUser with a blank userId is not refused, and the rejected association is recorded anyway.
AWS: Smithy: CreateAccountAssociation input {ConnectorDestinationId required, GeneralAuthorization, Name, Description, Tags, ClientToken}; output {AccountAssociationId required, AssociationState required (enum AssociationState: ASSOCIATION_IN_PROGRESS | ASSOCIATION_FAILED | ASSOCIATION_SUCCEEDED | ASSOCIATION_DELETING | REFRESH_TOKEN_EXPIRED), OAuthAuthorizationUrl required, Arn}; http POST /account-associations, success code 201; modeled errors include ConflictException (errorKind client, httpError 409, member Message). Per the recorded behaviour the service calls the cloud connector's Lambda with payload.operationName = "AWS.ActivateUser"; when the connector answers responseCode 200 but no (or an empty) userId, the create is refused 409 ConflictException with Message "ActivateUser on the connector returned a blank userId." — the whole sentence is fixed text for this error class, it carries no request- or state-derived value — and nothing is recorded: ListAccountAssociations(ConnectorDestinationId=<the destination>) returns an empty Items list.
Emulator: the call succeeds. HTTP 201 with OAuthAuthorizationUrl "", a minted AccountAssociationId, AssociationState "ASSOCIATION_IN_PROGRESS" and a minted account-association Arn. No ConflictException is raised and the association is left on the destination.
Why: a client that treats a 201 as "the end user is linked" proceeds to StartDeviceDiscovery and every downstream call against an association that was never activated, and its error handling for the documented blank-activation conflict is dead code. The refused create also leaks a durable association record the caller never agreed to and must now clean up.
Fix: the CreateAccountAssociation handler and its connector-invocation step — the handler must invoke the destination's cloud-connector Lambda for AWS.ActivateUser, classify a blank/absent userId in the connector's payload as ConflictException, and record no association on that path.
Traces: iot-managed-integrations__lambda.account-association-refused-when-connector-returns-blank-user-rejected

Cause 2 of 2: when the connector does return a userId, the association never reaches ASSOCIATION_SUCCEEDED.
AWS: Smithy: CreateAccountAssociation.AssociationState and GetAccountAssociation.AssociationState are both required members of enum AssociationState. Per the recorded behaviour, when the connector answers AWS.ActivateUser with responseCode 200 and a non-empty userId, the create's own response already carries AssociationState "ASSOCIATION_SUCCEEDED", and GetAccountAssociation on the returned id reads back "ASSOCIATION_SUCCEEDED" with ConnectorDestinationId naming the destination the create was sent for.
Emulator: AssociationState is "ASSOCIATION_IN_PROGRESS" on the create response and stays there; the association never advances, so the CLOUD device-discovery flow that is only startable on a succeeded association cannot proceed.
Why: a client polling GetAccountAssociation for a terminal association state never gets one — it spins until its own timeout — and a client that gates StartDeviceDiscovery on ASSOCIATION_SUCCEEDED never starts a discovery at all.
Fix: the CreateAccountAssociation handler and the account-association state it writes — the state must be derived from the connector's AWS.ActivateUser answer, not pinned to the initial in-progress value.
Traces: iot-managed-integrations__lambda.cloud-discovery-devices-reported-by-connector-function

## Evidence
Cause 1 — check iot-managed-integrations__lambda.account-association-refused-when-connector-returns-blank-user-rejected.
Expected: ClientError with Error.Code == "ConflictException" (HTTP 409) and Error.Message == "ActivateUser on the connector returned a blank userId.", followed by ListAccountAssociations(ConnectorDestinationId=<destination>)["Items"] == [].
Actual: no exception. The call returned HTTPStatusCode 201 with body {'OAuthAuthorizationUrl': '', 'AccountAssociationId': <minted id>, 'AssociationState': 'ASSOCIATION_IN_PROGRESS', 'Arn': 'arn:aws:iotmanagedintegrations:eu-west-1:<account>:account-association/<minted id>'} — the check reports it as "expected a refusal, the call returned {...}". (The id, account and region in that body are per-run values, not part of the requirement.)
The connector function in this check answers AWS.ActivateUser with {"header": {"responseCode": 200}, "payload": {"responseMessage": "handled AWS.ActivateUser", "userId": ""}} because its ACTIVATED_USER environment variable is the empty string.

Cause 2 — check iot-managed-integrations__lambda.cloud-discovery-devices-reported-by-connector-function.
Expected: CreateAccountAssociation response AssociationState == "ASSOCIATION_SUCCEEDED" for a connector whose handler answers AWS.ActivateUser with a non-empty userId.
Actual: AssociationState == "ASSOCIATION_IN_PROGRESS" — the check fails with "an association whose connector answered ActivateUser is 'ASSOCIATION_IN_PROGRESS'", before it can reach StartDeviceDiscovery / ListDiscoveredDevices.

## Steps to Reproduce
1. In eu-west-1, create an IAM role trusted by lambda.amazonaws.com and a python3.13 Lambda function whose handler returns {"header": {"responseCode": 200}, "payload": {"responseMessage": "...", "userId": os.environ["ACTIVATED_USER"]}} when event["payload"]["operationName"] == "AWS.ActivateUser". Grant iotmanagedintegrations.amazonaws.com lambda:InvokeFunction on it.
2. iot-managed-integrations CreateCloudConnector with EndpointConfig={"lambda": {"arn": <function arn>}}.
3. Create a Secrets Manager secret and CreateConnectorDestination with AuthConfig.GeneralAuthorization=[{AuthMaterialName: "token", SecretsManager: {arn, versionId}}] against that connector.
4. Cause 1: with ACTIVATED_USER="" on the function, call CreateAccountAssociation(ConnectorDestinationId=<destination>, GeneralAuthorization={AuthMaterialName: "token"}). Observe HTTP 201 and AssociationState ASSOCIATION_IN_PROGRESS instead of a 409 ConflictException with Message "ActivateUser on the connector returned a blank userId."; then call ListAccountAssociations(ConnectorDestinationId=<destination>) and observe a record was left.
5. Cause 2: UpdateFunctionConfiguration to set ACTIVATED_USER to a non-empty user id, wait for the function to settle, and call CreateAccountAssociation again. Observe AssociationState "ASSOCIATION_IN_PROGRESS" instead of "ASSOCIATION_SUCCEEDED", and GetAccountAssociation reading back the same non-terminal state.
