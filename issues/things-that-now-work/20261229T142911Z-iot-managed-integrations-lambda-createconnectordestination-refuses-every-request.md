Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: iot-managed-integrations__lambda.account-association-refused-when-connector-returns-blank-user-rejected iot-managed-integrations__lambda.cloud-discovery-devices-reported-by-connector-function
Issue-Key: iot-managed-integrations|CreateConnectorDestination|ValidationException
Issue-Finder-Service: com.amazonaws.lambda#AWSGirApiService
Issue-Trace-Services: com.amazonaws.iotmanagedintegrations#IotManagedIntegrations com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 78259c51607ac82766bb27d9df56f1bd61b1566e

# iot-managed-integrations__lambda: CreateConnectorDestination refuses every request without SecretsManagerArn, so no cloud connector destination can be created

> _Note: this issue was identified against the code base at commit `78259c51607ac82766bb27d9df56f1bd61b1566e`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateConnectorDestination

## Description
Cause 1 of 1: CreateConnectorDestination rejects a well-formed request as if an optional member were required.
AWS: Smithy (iotmanagedintegrations): CreateConnectorDestination's required members are CloudConnectorId and AuthConfig only; SecretsManager is an OPTIONAL member (and the request carries no member named 'SecretsManagerArn' at all). Name, Description, AuthType and ClientToken are optional. A request supplying CloudConnectorId and AuthConfig is accepted with HTTP 201 and answers the destination Id; the modelled refusal for a genuinely invalid request is ValidationException (400).
Emulator: every such call is refused 400 ValidationException with the message 'SecretsManagerArn cannot be null or empty', naming a field that is not a member of the request shape.
Why: the whole managed-integrations connector surface is unreachable — a client cannot create a connector destination at all, so account associations and cloud-discovery flows that depend on one can never be exercised. The message also names a non-existent member, so a client cannot repair the request.
Fix: CreateConnectorDestination's input validation in the iot-managed-integrations handler — drop the SecretsManagerArn precondition (SecretsManager is optional) and validate only the modelled required members, reporting ValidationException with the offending member name when one really is missing.
Traces: iot-managed-integrations__lambda.account-association-refused-when-connector-returns-blank-user-rejected, iot-managed-integrations__lambda.cloud-discovery-devices-reported-by-connector-function.

## Evidence
botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateConnectorDestination operation: SecretsManagerArn cannot be null or empty — raised for both checks before any scenario-specific step ran. Smithy: CreateConnectorDestinationRequest required = {CloudConnectorId, AuthConfig}; SecretsManager optional; http POST /connector-destinations, success code 201.

## Steps to Reproduce
1. Create a cloud connector (CreateCloudConnector) and a Lambda connector function.
2. Call CreateConnectorDestination with CloudConnectorId and AuthConfig only (no SecretsManager).
3. Observe the 400 ValidationException instead of a 201 with the destination Id.
