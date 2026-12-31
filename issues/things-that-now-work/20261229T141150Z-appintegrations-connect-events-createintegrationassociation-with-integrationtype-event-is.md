Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appintegrations__connect__events.delete-event-integration-associated-with-connect-instance-rejected appintegrations__connect__events.managed-rule-from-event-integration-association-delete-rejected
Issue-Key: connect|CreateIntegrationAssociation|InvalidRequestException
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Trace-Services: com.amazonaws.appintegrations#AmazonAppIntegrationService com.amazonaws.connect#AmazonConnectService com.amazonaws.eventbridge#AWSEvents
Issue-Commit: 1b9141039065f1dec25a3839dc0bc7321450b856

# appintegrations__connect__events: CreateIntegrationAssociation with IntegrationType=EVENT is refused for a missing SourceApplicationUrl, an optional member, so every event-integration association lifecycle is unreachable

> _Note: this issue was identified against the code base at commit `1b9141039065f1dec25a3839dc0bc7321450b856`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIntegrationAssociation

## Description
Cause 1 of 1: Connect's CreateIntegrationAssociation requires SourceApplicationUrl for IntegrationType=EVENT and refuses the request when it is absent, although the member is optional and AWS accepts an EVENT association that names an AppIntegrations event integration with SourceType alone.

AWS: Smithy connect#CreateIntegrationAssociation input is InstanceId (@required, httpLabel), IntegrationType (@required, enum), IntegrationArn (@required), and the OPTIONAL members SourceApplicationUrl (URI, length 1-2000), SourceApplicationName (length 1-100, pattern ^[a-zA-Z0-9_ -]+$), SourceType (enum) and Tags. None of the three Source* members is @required, so no modelled constraint makes SourceApplicationUrl mandatory; the member's own doc ("The URL for the external application. This field is only required for the EVENT integration type.") describes the EVENT association of an external application, and is prose only. Recorded behavior: an EVENT association created as CreateIntegrationAssociation(InstanceId=<active instance>, IntegrationType='EVENT', IntegrationArn=<app-integrations event-integration ARN>, SourceType='CASES', Tags={...}) — with NO SourceApplicationUrl and NO SourceApplicationName — is accepted, answering 200 with a UUID-shaped IntegrationAssociationId, and the association goes on to appear in appintegrations ListEventIntegrationAssociations (ClientId 'connect.amazonaws.com', ClientAssociationMetadata.instanceId = the instance id, EventBridgeRuleName shaped ManagedRule-<uuid>) and to put one managed rule on the integration's EventBridge bus (EventPattern {"source": [<integration's EventFilter.Source>]}, State ENABLED, ManagedBy 'app-integrations.amazonaws.com').
Emulator: the call is refused outright — 400 InvalidRequestException with the message "SourceApplicationUrl is required for the EVENT integration type" (botocore: "An error occurred (InvalidRequestException) when calling the CreateIntegrationAssociation operation: SourceApplicationUrl is required for the EVENT integration type").
Why: a client that associates an AppIntegrations event integration with a Connect instance the way AWS allows cannot create the association at all, and every behavior that hangs off it is unreachable: the managed EventBridge rule on the integration's bus is never created; appintegrations ListEventIntegrationAssociations never reports the association or its EventBridgeRuleName; and AppIntegrations' refusal of DeleteEventIntegration while an association exists (400 InvalidRequestException, "Failed to delete EventIntegration with name: <Name>. An EventIntegration with EventIntegrationAssociations cannot be deleted." — fixed text around <Name>, the integration's name from the request) can never fire, so an associated event integration is silently deletable. Both failing checks die at this one call before reaching any of it.
Fix: the request validation of Connect's CreateIntegrationAssociation handler — drop the unconditional SourceApplicationUrl requirement on the EVENT branch and let an EVENT association that names an AppIntegrations event-integration ARN with SourceType proceed (the EVENT branch's state/managed-rule work behind it is then exercised for the first time by these checks).
Traces: appintegrations__connect__events.delete-event-integration-associated-with-connect-instance-rejected and appintegrations__connect__events.managed-rule-from-event-integration-association-delete-rejected — both error on the same call with the identical message.

## Evidence
Suite: appintegrations__connect__events 0/2 (0%), 2 failed; both [error], identical cause.

Both checks:
  botocore.errorfactory.InvalidRequestException: An error occurred (InvalidRequestException) when calling the CreateIntegrationAssociation operation: SourceApplicationUrl is required for the EVENT integration type

The refused request (from the check source):
  connect.create_integration_association(InstanceId=<ACTIVE instance id>, IntegrationType='EVENT', IntegrationArn=<arn:aws:app-integrations:<region>:<account>:event-integration/<name>>, SourceType='CASES', Tags={...})

Expected (AWS): 200 with IntegrationAssociationId matching ^[a-f0-9]{8}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{4}-[a-f0-9]{12}$, followed by:
  - appintegrations ListEventIntegrationAssociations(EventIntegrationName=<name>) -> [(ClientId 'connect.amazonaws.com', ClientAssociationMetadata.instanceId == <instance id>)], EventBridgeRuleName matching ManagedRule-<uuid>
  - events ListRules(EventBusName=<bus>) -> exactly that rule, EventPattern {"source": ["aws.cases"]}, State 'ENABLED', ManagedBy 'app-integrations.amazonaws.com'
  - appintegrations DeleteEventIntegration(Name=<name>) refused 400 InvalidRequestException 'Failed to delete EventIntegration with name: <name>. An EventIntegration with EventIntegrationAssociations cannot be deleted.'

Model grounding: connect#CreateIntegrationAssociation required members are only InstanceId, IntegrationType and IntegrationArn; SourceApplicationUrl, SourceApplicationName, SourceType and Tags are optional. SourceApplicationUrl member doc: "The URL for the external application. This field is only required for the EVENT integration type." Errors include InvalidRequestException (400). appintegrations#DeleteEventIntegration errors include InvalidRequestException (400) and ResourceNotFoundException (404).

## Steps to Reproduce
1. events CreateEventBus(Name=<bus>).
2. appintegrations CreateEventIntegration(Name=<name>, Description=..., EventFilter={'Source': 'aws.cases'}, EventBridgeBus=<bus>) -> EventIntegrationArn.
3. connect CreateInstance(IdentityManagementType='CONNECT_MANAGED', InstanceAlias=<alias>, InboundCallsEnabled=False, OutboundCallsEnabled=False); poll DescribeInstance until InstanceStatus == 'ACTIVE'.
4. connect CreateIntegrationAssociation(InstanceId=<id>, IntegrationType='EVENT', IntegrationArn=<EventIntegrationArn>, SourceType='CASES') — no SourceApplicationUrl, no SourceApplicationName.
   Emulator: 400 InvalidRequestException 'SourceApplicationUrl is required for the EVENT integration type'. AWS: 200 with a UUID IntegrationAssociationId.
5. (unreachable today) appintegrations ListEventIntegrationAssociations(EventIntegrationName=<name>) and events ListRules(EventBusName=<bus>) should report the association and its ManagedRule-<uuid>; appintegrations DeleteEventIntegration(Name=<name>) should be refused while it exists, and should succeed after connect DeleteIntegrationAssociation removes it (which also removes the managed rule).
