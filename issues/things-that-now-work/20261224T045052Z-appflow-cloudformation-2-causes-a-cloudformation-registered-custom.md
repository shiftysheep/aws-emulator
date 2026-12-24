Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete appflow__cloudformation.deploy-appflow-custom-connector-lambda-reporting-failure-rejected
Issue-Key: appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete|run#16|AssertionError|assert [
Issue-Key: appflow__cloudformation.deploy-appflow-custom-connector-lambda-reporting-failure-rejected|run#14|AssertionError|assert seen == (good_label, "sim2real-verdict-probe"), f"control connector reads {seen!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.appflow#SandstoneConfigurationServiceLambda com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 75f428ee636989b8cb5bc651b5b3feea14371a48

# appflow__cloudformation: 2 causes — a CloudFormation-registered custom connector reads back without connectorVersion (ListConnectors) and without connectorName (DescribeConnector)

> _Note: this issue was identified against the code base at commit `75f428ee636989b8cb5bc651b5b3feea14371a48`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
RegisterConnector

## Description
2 net-new root causes in the AppFlow custom-connector registration surface, grounded in the two failing behavioral checks the replay report lists under the heading '### appflow__cloudformation'. Neither check is marked ALREADY FILED or OWNED in this report, so no open issue carries their replay key. Both causes are the same shape — metadata the connector's provisioning Lambda returns in its ConnectorConfiguration is not carried onto the registered connector record, so a read of that connector omits a modeled member — but they are two distinct members on two distinct read operations, so they are numbered separately and each carries its own failing check id.

=== Cause 1 of 2: ListConnectors omits connectorVersion for a Lambda-provisioned custom connector. Failing check: appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete ===

AWS: Smithy (com.amazonaws.appflow) — ListConnectors returns connectors as a list of ConnectorDetail, whose members are connectorDescription, connectorName, connectorOwner, connectorVersion (target ConnectorVersion, @length min 0 max 256, pattern ^\S+$, documented 'The connector version'), applicationType, connectorType, connectorLabel, registeredAt, registeredBy, connectorProvisioningType, connectorModes and supportedDataTransferTypes. For a LAMBDA-provisioned custom connector the version is the one the connector's provisioning Lambda reports in its ConnectorConfiguration, and every ListConnectors entry for that connector carries it. The recording shows the entry for the connector a stack's AWS::AppFlow::Connector registered reading (connectorType, connectorVersion, connectorDescription) = ('CustomConnector', the version the Lambda reported, the template's Description).
Emulator: the ListConnectors entry for that connector carries connectorDescription, connectorType, connectorLabel, registeredAt, registeredBy and connectorProvisioningType, and no connectorVersion member at all — the member is absent from the serialized entry, so a client reads it as None.
Why: a client that enumerates registered connectors to discover or pin the version of a custom connector (the normal way to select a connector profile or a flow's connector version) can never read a version from the listing, and code that compares the listed version against the version its Lambda publishes always mismatches.
Fix: the appflow crate's connector state plus the ListConnectors handler/serializer — the registration path (RegisterConnector, which the AWS::AppFlow::Connector provider calls) must retain the connectorVersion the provisioning Lambda returned and ListConnectors must serialize it on each ConnectorDetail.
Traces: appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete.

=== Cause 2 of 2: the registered connector's description reports no connectorName. Failing check: appflow__cloudformation.deploy-appflow-custom-connector-lambda-reporting-failure-rejected ===

AWS: Smithy (com.amazonaws.appflow) — ConnectorConfiguration (the shape DescribeConnector answers with) declares connectorName (target ConnectorName, @length min 0 max 256, pattern .*, documented 'The connector name') beside connectorLabel, connectorDescription, connectorOwner, connectorVersion, connectorArn, connectorProvisioningType and connectorProvisioningConfig. For a LAMBDA-provisioned custom connector the name is the one the provisioning Lambda returns in its ConnectorConfiguration — it is the connector's own name, distinct from the connectorLabel the registration supplies — and the read reports (connectorLabel, connectorName) = (the label the stack registered, the name the Lambda reported).
Emulator: for the control stack whose Lambda answers the configuration request successfully, the connector reads (connectorLabel, connectorName) = (the registered label, None): the label is right and connectorName is absent.
Why: the connector name is what a console or client displays and what identifies which connector implementation backs a label; a client reading it gets nothing, and the only distinguishing identity left is the caller-supplied label.
Fix: the appflow crate's connector state plus the DescribeConnector handler/serializer — the registration path must store the connectorName from the provisioning Lambda's ConnectorConfiguration and the read must serialize it.
Traces: appflow__cloudformation.deploy-appflow-custom-connector-lambda-reporting-failure-rejected.

## Evidence
Replay report, service heading '### appflow__cloudformation' (2 of 5 checks failed; both unowned and not ALREADY FILED):

Cause 1:
  #### [mismatch] appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete
  File "check_appflow__cloudformation_deploy_appflow_custom_connector_lambda_registration_round_trip_and_delete.py", line 322, in run
  AssertionError: ListConnectors for '<connector label>' found [{'connectorDescription': 'first issue', 'connectorType': 'CustomConnector', 'connectorLabel': '<connector label>', 'registeredAt': <timestamp>, 'registeredBy': 'arn:aws:iam::<account>:user/emulator', 'connectorProvisioningType': 'LAMBDA'}]

  Expected (AWS): [(connectorType, connectorVersion, connectorDescription)] == [('CustomConnector', <the version the provisioning Lambda reported>, <the template's Description>)].
  Actual (emulator): the single listed entry has no connectorVersion member, so the tuple reads ('CustomConnector', None, 'first issue'). The connector label, the account id, the registeredAt timestamp and the description string in the quoted entry are per-run values from the request and the environment — only the ABSENCE of connectorVersion is the requirement at stake.

Cause 2:
  #### [mismatch] appflow__cloudformation.deploy-appflow-custom-connector-lambda-reporting-failure-rejected
  File "check_appflow__cloudformation_deploy_appflow_custom_connector_lambda_reporting_failure_rejected.py", line 337, in run
  assert seen == (good_label, "sim2real-verdict-probe"), f"control connector reads {seen!r}"
  AssertionError: control connector reads ('<registered label>', None)

  Expected (AWS): (connectorLabel, connectorName) == (the label the stack registered, the connector name the Lambda's ConnectorConfiguration reported).
  Actual (emulator): (the label, None) — connectorName absent. The label value is a per-run generated name and is not a requirement; the missing connectorName member is.

Model evidence (services/service-com-amazonaws-appflow-sandstoneconfigurationservicelambda/smithy-model/com-amazonaws-appflow-sandstoneconfigurationservicelambda.json): ConnectorDetail.connectorVersion -> ConnectorVersion, @length 0-256, pattern ^\S+$; ConnectorConfiguration.connectorName -> ConnectorName, @length 0-256, pattern .*; both documented members of the shapes ListConnectors and DescribeConnector answer with.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the behavioral suite (simparity-behavioral-aws-v1), checks appflow__cloudformation.deploy-appflow-custom-connector-lambda-registration-round-trip-and-delete and appflow__cloudformation.deploy-appflow-custom-connector-lambda-reporting-failure-rejected.

Cause 1:
2. CreateStack (Capabilities CAPABILITY_IAM) with a Lambda function that answers an AppFlow connector configuration request with a ConnectorConfiguration naming a connector name and a connector version, plus an AWS::AppFlow::Connector whose ConnectorLabel is <label>, ProvisioningType LAMBDA, ConnectorProvisioningConfig.Lambda.LambdaArn the function's ARN and Description '<description>'. Poll DescribeStacks to CREATE_COMPLETE.
3. Call ListConnectors (all pages) and find the entry whose connectorLabel is <label>: it carries connectorDescription, connectorType, connectorLabel, registeredAt, registeredBy and connectorProvisioningType, and no connectorVersion.
4. Expected after a fix: that entry also carries connectorVersion, equal to the version the provisioning Lambda returned.

Cause 2:
5. With the same stack deployed, call DescribeConnector for <label>.
6. Read connectorLabel and connectorName: the label is correct, connectorName is absent.
7. Expected after a fix: connectorName equals the connector name the provisioning Lambda returned in its ConnectorConfiguration.
