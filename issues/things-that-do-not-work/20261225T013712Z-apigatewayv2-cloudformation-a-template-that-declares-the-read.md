Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-integration-template-integrationid-ignored-service-mints-id
Issue-Key: apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-integration-template-integrationid-ignored-service-mints-id|run#6|AssertionError|assert status == "CREATE_COMPLETE", f"the stack naming an IntegrationId ended {status!r}"
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 8d04428dbe43c4f5f68479a6bf0518631fca3cd4

# apigatewayv2__cloudformation: a template that declares the read-only IntegrationId on AWS::ApiGatewayV2::Integration rolls the stack back instead of ignoring the declared value and minting an id

> _Note: this issue was identified against the code base at commit `8d04428dbe43c4f5f68479a6bf0518631fca3cd4`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
One net-new root cause in the CloudFormation emulator's AWS::ApiGatewayV2::Integration resource handler.

Cause 1 of 1: a stack whose AWS::ApiGatewayV2::Integration Properties include IntegrationId does not deploy — it ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE.
Failing check: apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-integration-template-integrationid-ignored-service-mints-id.

AWS: IntegrationId is a read-only attribute of the Integration resource, not an input. Smithy: CreateIntegration's input (CreateIntegrationRequest, POST /v2/apis/{ApiId}/integrations, 201) declares no IntegrationId member at all; IntegrationId (target Id, jsonName integrationId) exists only on CreateIntegrationResult / GetIntegrationResult / the Integration items of GetIntegrations. So the id is minted by API Gateway and can never be supplied. A CloudFormation template that nevertheless declares IntegrationId still deploys: the handler drops the declared value from the create input, API Gateway mints its own id, the stack reaches CREATE_COMPLETE, and that minted id — not the declared one — is what Ref, Fn::GetAtt [<logical-id>, IntegrationId] and the resource's PhysicalResourceId all carry, what GetIntegrations lists (with the template's IntegrationType and Description intact), and what a consumer's route Target "integrations/<minted-id>" resolves to. GetIntegration for the value the template asked for is then refused 404 NotFoundException with message "Invalid Integration identifier specified" (Smithy: GetIntegration errors NotFoundException, httpError 404). Recorded behavior only for the CloudFormation handler contract — resource-schema read-only semantics are not described by any Smithy model; the recording shows the create succeeding and the ids diverging.

Emulator: the stack create does not succeed. DescribeStacks reports StackStatus 'ROLLBACK_COMPLETE' for the template that names an IntegrationId, so none of the downstream behaviour (Ref/GetAtt/PhysicalResourceId equal to the minted id, GetIntegrations holding only the minted id, GetIntegration of the declared id refused NotFoundException "Invalid Integration identifier specified", the route target carrying the minted id) is reachable. This is the same class of defect already reported for Cognito in the open issue 20261220T132744Z-cloudformation-cognito-idp-3-net-new-causes-aws.md (a declared read-only Terms TermsId rolls the stack back); that issue does not carry this check's replay key and names a different resource type and service, so it does not cover this.

Why: an otherwise valid template is undeployable. Templates and CDK/IaC output routinely carry read-only attributes (round-tripped from a drift export, a hand-written template, or a generated one), and AWS deploys them unchanged. A client gets a rolled-back stack and a failure reason attributing the fault to its template, so it cannot deploy an Integration at all through this path, and any consumer resource whose route Target depends on Fn::GetAtt IntegrationId fails with it.

Fix: the CloudFormation emulator's AWS::ApiGatewayV2::Integration resource handler and its property-schema handling — classify IntegrationId as read-only: strip it from the CreateIntegration input rather than refusing or failing the resource, and surface the id API Gateway mints as the resource's Ref, its Fn::GetAtt IntegrationId attribute and its PhysicalResourceId.

## Evidence
Check apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-integration-template-integrationid-ignored-service-mints-id, line 213:
  assert status == "CREATE_COMPLETE", f"the stack naming an IntegrationId ended {status!r}"
  AssertionError: the stack naming an IntegrationId ended 'ROLLBACK_COMPLETE'

Expected (AWS): DescribeStacks StackStatus 'CREATE_COMPLETE'; then
  - Outputs EchoRef (Ref) == EchoAttr (Fn::GetAtt [Echo, IntegrationId]) == the id API Gateway minted, and != the template's declared IntegrationId;
  - DescribeStackResource(LogicalResourceId='Echo').StackResourceDetail.PhysicalResourceId == that minted id;
  - GetIntegrations(ApiId) lists exactly [(minted id, 'MOCK', '<the template's Description>')];
  - GetIntegration(ApiId, IntegrationId=<declared value>) -> 404 NotFoundException, message 'Invalid Integration identifier specified' (fixed text; no variable part);
  - GetRoutes(ApiId) lists [('$default', 'integrations/<minted id>')].

Actual (emulator): the stack never reaches CREATE_COMPLETE — it rolls back, so no Outputs, no minted id and none of the above assertions are reachable.

Smithy (apigatewayv2): CreateIntegration input members = ApiId (httpLabel, required), ConnectionId, ConnectionType, ContentHandlingStrategy, CredentialsArn, Description, IntegrationMethod, IntegrationSubtype, IntegrationType (required), IntegrationUri, PassthroughBehavior, PayloadFormatVersion, RequestParameters, RequestTemplates, ResponseParameters, TemplateSelectionExpression, TimeoutInMillis, TlsConfig — IntegrationId is absent. IntegrationId appears only in CreateIntegrationResult/GetIntegrationResult. GetIntegration errors: NotFoundException (404), TooManyRequestsException (429).

## Steps to Reproduce
1. CreateStack with a template whose Resources are:
   - Socket: AWS::ApiGatewayV2::Api (ProtocolType WEBSOCKET, RouteSelectionExpression '$request.body.op');
   - Echo: AWS::ApiGatewayV2::Integration with Properties ApiId {Ref: Socket}, IntegrationType 'MOCK', Description '<any>', and IntegrationId set to any value of the id's own shape (a 7-char lowercase/alphanumeric token);
   - Fallback: AWS::ApiGatewayV2::Route with RouteKey '$default' and Target Fn::Join ['/', ['integrations', {Fn::GetAtt: [Echo, IntegrationId]}]];
   and Outputs SocketId {Ref: Socket}, EchoRef {Ref: Echo}, EchoAttr {Fn::GetAtt: [Echo, IntegrationId]}.
2. Poll DescribeStacks by StackId until a terminal StackStatus.
3. Observe 'ROLLBACK_COMPLETE' where AWS reports 'CREATE_COMPLETE'. (Read DescribeStackEvents for the Echo resource's CREATE_FAILED ResourceStatusReason to see the handler's refusal.)
4. On a CREATE_COMPLETE stack, verify Ref/GetAtt IntegrationId/PhysicalResourceId all equal the id API Gateway minted (not the declared one), that GetIntegrations(ApiId) holds only that minted id with the template's IntegrationType and Description, that GetIntegration(ApiId, IntegrationId=<declared value>) is refused 404 NotFoundException 'Invalid Integration identifier specified', and that GetRoutes(ApiId) shows Target 'integrations/<minted id>'.
