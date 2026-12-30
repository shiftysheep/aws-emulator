Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appintegrations__connect.a2a-server-application-without-auth-config-rejected appintegrations__connect.delete-application-associated-with-connect-instance-rejected appintegrations__connect.integration-association-with-deleted-application-rejected
Issue-Key: appintegrations__connect.a2a-server-application-without-auth-config-rejected|run#10|AssertionError|assert (code, message) == (
Issue-Key: appintegrations__connect.delete-application-associated-with-connect-instance-rejected|_poll_clients#19|AssertionError|raise AssertionError(f"application association clients stayed {sorted(seen)!r}, expected {sorted(want)!r}")
Issue-Key: appintegrations__connect.integration-association-with-deleted-application-rejected|_refusal#16|AssertionError|raise AssertionError(f"the request was expected to be refused but returned {result!r}")
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Trace-Services: com.amazonaws.appintegrations#AmazonAppIntegrationService com.amazonaws.connect#AmazonConnectService
Issue-Commit: 1b9141039065f1dec25a3839dc0bc7321450b856

# appintegrations__connect: 3 net-new causes — A2A_SERVER AuthConfig refusal wording, Connect APPLICATION associations never reach ListApplicationAssociations, and an association naming a deleted application is accepted

> _Note: this issue was identified against the code base at commit `1b9141039065f1dec25a3839dc0bc7321450b856`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateIntegrationAssociation

## Description
Three distinct root causes on the AppIntegrations/Connect application-association seam, all grounded in failing behavioral checks. All three operations ARE served by the emulator (they answer 200s and modelled 400s), so these are fidelity defects, not bootstrap gaps.

Cause 1 of 3: CreateApplication's refusal of an A2A_SERVER application with no AuthConfig carries emulator-authored wording.
AWS: Smithy appintegrations#CreateApplication input carries optional members ApplicationType (enum STANDARD|SERVICE|MCP_SERVER|A2A_SERVER) and AuthConfig; AuthConfig.AuthType is documented "You must specify an authentication type for A2A_SERVER applications." The modelled refusal class is InvalidRequestException (httpError 400). Recorded behavior: the request is refused 400 InvalidRequestException with the message "AuthConfig is required for A2A server applications." — that sentence is entirely fixed text; it interpolates nothing from the request or from state.
Emulator: same code (InvalidRequestException) but the message "AuthConfig.AuthType must be specified when ApplicationType is A2A_SERVER." — it names the member AuthConfig.AuthType and the ApplicationType value instead of AWS's sentence.
Why: the message is part of the contract for this error class. A client (or an operator reading a log) that matches or displays AWS's sentence sees a different one, and anything keyed on the exact text does not recognise the refusal. The rule itself is present and the class and status are right — only the wording diverges. NOTE: a previously fixed issue (20261220T050700Z-appintegrations-createapplication-validation--r2.md, "An A2A_SERVER application is created with no authentication type") introduced this rule; it is not a REOPENS — the call is refused as AWS refuses it, with a non-AWS sentence. The resolved issue does not cover this wording.
Fix: the message emitted by the CreateApplication handler's AuthConfig/ApplicationType validation in the appintegrations crate.
Traces: appintegrations__connect.a2a-server-application-without-auth-config-rejected (the check's subsequent assertions — that the refused Name is absent from ListApplications and that the same request with AuthConfig={AuthType: CONNECT_JWT} is created — were never reached, so they are not claimed here).

Cause 2 of 3: a Connect APPLICATION integration association is never recorded as an AppIntegrations application association.
AWS: connect#CreateIntegrationAssociation(InstanceId, IntegrationType=APPLICATION, IntegrationArn=<app-integrations application ARN>) answers 200 with a UUID IntegrationAssociationId, and AppIntegrations then reports that association on the application: ListApplicationAssociations(ApplicationId=<application Id>) (Smithy appintegrations#ListApplicationAssociations, GET /applications/{ApplicationId}/associations, items ApplicationAssociations of ApplicationAssociationSummary{ApplicationAssociationArn, ApplicationArn, ClientId}) returns one summary whose ClientId is the Connect service principal "connect.amazonaws.com" and whose ApplicationArn is the associated application. Recorded behavior: the listing reports exactly that one client shortly after the association is created, and it goes back to empty once Connect's DeleteIntegrationAssociation removes it.
Emulator: CreateIntegrationAssociation answers 200, but ListApplicationAssociations for the named application stays empty for the whole 60 s poll window — the cross-service association record is never written, so no ClientId is ever reported.
Why: a client cannot discover which Connect instances hold an application, and every behavior gated on that record is unreachable: in particular AWS's refusal of DeleteApplication while an association exists (400 InvalidRequestException, message "Failed to delete Application with name: <Name>. An Application with ApplicationAssociations cannot be deleted." — fixed text around <Name>, the application's name from state) can never fire, so a held application is silently deletable. That downstream refusal was never reached by the check and is not separately asserted here; it is gated behind this cause.
Fix: the state the APPLICATION branch of Connect's CreateIntegrationAssociation handler writes (and DeleteIntegrationAssociation removes) — the shared application-association store that appintegrations' ListApplicationAssociations and DeleteApplication read.
Traces: appintegrations__connect.delete-application-associated-with-connect-instance-rejected ("application association clients stayed [], expected ['connect.amazonaws.com']").

Cause 3 of 3: Connect accepts an APPLICATION integration association whose IntegrationArn names a deleted AppIntegrations application.
AWS: CreateIntegrationAssociation resolves the IntegrationArn with the owning service before creating anything; when AppIntegrations answers 404 ResourceNotFoundException for the ARN, Connect refuses the request 400 InvalidRequestException (a modelled error of the operation) and adds nothing to the instance. Recorded behavior: the message is AWS's wrapped-lookup sentence "Unable to validate IntegrationArn: <IntegrationArn> due to exception: Could not find Application with identifier: <IntegrationArn>. (Service: AmazonAppIntegrationService; Status Code: 404; Error Code: ResourceNotFoundException; Request ID: <lookup request id>; Proxy: null)". Fixed text: "Unable to validate IntegrationArn: ", " due to exception: ", and the parenthesised wrapper with the literal Service/Status Code/Error Code fields shown. Variable parts: <IntegrationArn> twice, taken from the request; the inner sentence, which is AppIntegrations' own GetApplication not-found text for that identifier; and <lookup request id>, a per-call UUID the lookup generates (never a fixed value — the check only requires it be UUID-shaped).
Emulator: the request succeeds — HTTP 200 with an IntegrationAssociationId and IntegrationAssociationArn ("the request was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200 ...}, 'IntegrationAssociationId': ..., 'IntegrationAssociationArn': 'arn:aws:connect:...:instance/.../integration-association/...'}").
Why: the instance is left holding an association pointing at an application that does not exist. A client that relies on CreateIntegrationAssociation to validate the ARN gets a dangling link instead of a 400, and the instance's association listing then advertises a resource nobody can read.
Fix: the IntegrationArn resolution in Connect's CreateIntegrationAssociation handler (APPLICATION branch) — resolve the ARN against AppIntegrations state before minting the association, and map its 404 into the wrapped InvalidRequestException above.
Traces: appintegrations__connect.integration-association-with-deleted-application-rejected.

## Evidence
Suite: appintegrations__connect 0/3 (0%), 3 failed.

Cause 1 — check a2a-server-application-without-auth-config-rejected:
  AssertionError: CreateApplication of an A2A_SERVER without AuthConfig answered ('InvalidRequestException', 'AuthConfig.AuthType must be specified when ApplicationType is A2A_SERVER.')
  Expected: ('InvalidRequestException', 'AuthConfig is required for A2A server applications.')
  Request: CreateApplication(Name=<unique>, Namespace=<unique>, ApplicationSourceConfig={ExternalUrlConfig:{AccessUrl: wss://agent.example.com}}, ApplicationType='A2A_SERVER') with no AuthConfig.

Cause 2 — check delete-application-associated-with-connect-instance-rejected:
  AssertionError: application association clients stayed [], expected ['connect.amazonaws.com']
  Sequence: appintegrations CreateApplication -> connect CreateInstance (ACTIVE) -> connect CreateIntegrationAssociation(InstanceId, IntegrationType='APPLICATION', IntegrationArn=<application ARN>) returns a UUID association id -> appintegrations ListApplicationAssociations(ApplicationId=<application Id>) polled for 60 s, always empty.
  Expected: one ApplicationAssociationSummary with ClientId 'connect.amazonaws.com'.

Cause 3 — check integration-association-with-deleted-application-rejected:
  AssertionError: the request was expected to be refused but returned {'ResponseMetadata': {'HTTPStatusCode': 200, ...}, 'IntegrationAssociationId': '<uuid>', 'IntegrationAssociationArn': 'arn:aws:connect:<region>:<account>:instance/<uuid>/integration-association/<uuid>'}
  Sequence: CreateApplication -> DeleteApplication(Arn) -> GetApplication(Arn) correctly refuses 404 ResourceNotFoundException 'Could not find Application with identifier: <arn>.' -> connect CreateIntegrationAssociation(IntegrationType='APPLICATION', IntegrationArn=<deleted application ARN>).
  Expected: 400 InvalidRequestException, message 'Unable to validate IntegrationArn: <arn> due to exception: Could not find Application with identifier: <arn>. (Service: AmazonAppIntegrationService; Status Code: 404; Error Code: ResourceNotFoundException; Request ID: <uuid>; Proxy: null)'.

Model grounding: appintegrations#CreateApplication errors include InvalidRequestException (400); AuthConfig.AuthType doc: "You must specify an authentication type for A2A_SERVER applications"; ApplicationType enum values STANDARD, SERVICE, MCP_SERVER, A2A_SERVER. appintegrations#ListApplicationAssociations output ApplicationAssociations: list of ApplicationAssociationSummary{ApplicationAssociationArn, ApplicationArn, ClientId}; errors include ResourceNotFoundException (404). connect#CreateIntegrationAssociation errors include InvalidRequestException (400) and ResourceNotFoundException (404).

## Steps to Reproduce
Cause 1:
1. appintegrations CreateApplication(Name=<n>, Namespace=<ns>, ApplicationSourceConfig={'ExternalUrlConfig': {'AccessUrl': 'wss://agent.example.com'}}, ApplicationType='A2A_SERVER') with no AuthConfig.
2. Observe the 400 InvalidRequestException message: emulator says 'AuthConfig.AuthType must be specified when ApplicationType is A2A_SERVER.', AWS says 'AuthConfig is required for A2A server applications.'

Cause 2:
1. appintegrations CreateApplication(... ApplicationSourceConfig={'ExternalUrlConfig': {'AccessUrl': 'https://example.com/held'}}) -> note Arn and Id.
2. connect CreateInstance(IdentityManagementType='CONNECT_MANAGED', InstanceAlias=<alias>, InboundCallsEnabled=False, OutboundCallsEnabled=False); poll DescribeInstance until InstanceStatus == 'ACTIVE'.
3. connect CreateIntegrationAssociation(InstanceId=<id>, IntegrationType='APPLICATION', IntegrationArn=<application Arn>).
4. appintegrations ListApplicationAssociations(ApplicationId=<application Id>) (paginated) — AWS lists ClientId 'connect.amazonaws.com'; the emulator stays empty.
5. appintegrations DeleteApplication(Arn=<application Arn>) — AWS refuses 400 InvalidRequestException 'Failed to delete Application with name: <n>. An Application with ApplicationAssociations cannot be deleted.'

Cause 3:
1. appintegrations CreateApplication -> Arn; DeleteApplication(Arn); confirm GetApplication(Arn) is 404 ResourceNotFoundException.
2. connect CreateInstance and wait for ACTIVE (as above).
3. connect CreateIntegrationAssociation(InstanceId=<id>, IntegrationType='APPLICATION', IntegrationArn=<deleted Arn>) — AWS refuses 400 InvalidRequestException with the wrapped lookup message; the emulator returns 200 and mints an association.
