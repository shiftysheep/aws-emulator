Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-authorizer-template-authorizerid-kept-as-physical-id-not-minted apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-deployment-template-id-ref-refused-by-create-stage-rejected apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-authorizer-template-authorizerid-guarding-a-route-rejected
Issue-Key: apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-authorizer-template-authorizerid-kept-as-physical-id-not-minted|run#9|AssertionError|assert physical == _ASKED_ID, (
Issue-Key: apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-deployment-template-id-ref-refused-by-create-stage-rejected|run#9|AssertionError|assert out["SnapshotRef"] == _ASKED_ID, (
Issue-Key: apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-authorizer-template-authorizerid-guarding-a-route-rejected|run#15|AssertionError|assert status == "ROLLBACK_COMPLETE", f"the stack naming an AuthorizerId ended {status!r}"
Issue-Finder-Service: com.amazonaws.apigatewayv2#ApiGatewayV2
Issue-Trace-Services: com.amazonaws.apigatewayv2#ApiGatewayV2 com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 5c8463bb73772a0aec29148ce0bf3934685d04d6

# apigatewayv2__cloudformation: 2 net-new causes — a template value for a read-only AuthorizerId/DeploymentId is replaced by the minted id as the resource's physical id and Ref, so a stack that must roll back reaches CREATE_COMPLETE

> _Note: this issue was identified against the code base at commit `5c8463bb73772a0aec29148ce0bf3934685d04d6`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two distinct root causes in how CloudFormation handles read-only identifier properties on AWS::ApiGatewayV2 resources.

Cause 1 of 2: a template-supplied read-only id is not kept as the resource's PhysicalResourceId / Ref.
  AWS: AuthorizerId on AWS::ApiGatewayV2::Authorizer and DeploymentId on AWS::ApiGatewayV2::Deployment are read-only properties. CloudFormation does not pass them to API Gateway and does not reconcile them: it takes the template's literal value as the resource's physical id, so DescribeStackResource's PhysicalResourceId and Ref both report the value the template asked for, while API Gateway independently mints a different real id. GetAuthorizers/GetDeployments list exactly one resource under the MINTED id, and GetAuthorizer/GetDeployment on the asked-for id is refused NotFoundException ('Invalid Authorizer identifier specified' / 'Invalid Deployment identifier specified'). Recorded behavior only.
  Emulator: the physical id and Ref are the minted id — DescribeStackResource('Guard') returned a minted authorizer id where the template's literal was required, and Ref of the Deployment returned the minted deployment id instead of the template's literal.
  Why: the asked-for id must name nothing; a template that (wrongly) uses it elsewhere must fail. With the emulator's behavior those broken templates appear valid, so the emulator cannot reproduce the class of CFN failure this property causes — and anything comparing Ref/PhysicalResourceId against the template reads a different value than AWS reports.
  Fix: the CloudFormation resource provider for AWS::ApiGatewayV2::Authorizer and ::Deployment — a read-only id property present in the template becomes the physical id and is not sent to apigatewayv2.
  Traces: apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-authorizer-template-authorizerid-kept-as-physical-id-not-minted, apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-deployment-template-id-ref-refused-by-create-stage-rejected.

Cause 2 of 2: a stack whose Route is guarded by Ref of such an authorizer must fail and roll back, but reaches CREATE_COMPLETE.
  AWS: with the Authorizer carrying a template AuthorizerId, {"Ref": "Guard"} resolves to that literal, which names no authorizer, so the AWS::ApiGatewayV2::Route resource fails: the stack ends ROLLBACK_COMPLETE, publishes no Outputs, and the decisive resource events are Guard CREATE_COMPLETE, Orders CREATE_FAILED, Orders DELETE_COMPLETE, Guard DELETE_COMPLETE, with the API removed. The control template — the same stack with no AuthorizerId — reaches CREATE_COMPLETE with the route guarded by the minted authorizer id. Recorded behavior only.
  Emulator: the stack naming an AuthorizerId ends CREATE_COMPLETE (because, per cause 1, Ref resolves to a real minted id), so the rollback path and its event sequence never occur.
  Why: a template with this defect deploys clean against the emulator and fails in the real account; rollback/outputs behavior cannot be tested at all.
  Fix: the CloudFormation engine's Ref resolution for these resources plus the apigatewayv2 CreateRoute validation of AuthorizerId — a route naming an authorizer id that does not exist must be refused and must fail the stack.
  Traces: apigatewayv2__cloudformation.deploy-cfn-apigatewayv2-authorizer-template-authorizerid-guarding-a-route-rejected.

## Evidence
Cause 1:
- AssertionError: the Guard physical id is 'x26iqi', expected the template's 'wv8tmpl' (DescribeStackResource(LogicalResourceId='Guard').PhysicalResourceId). The template literal is an arbitrary value of the id's own shape; AWS keeps whatever the template wrote, and GetAuthorizer on it is refused NotFoundException 'Invalid Authorizer identifier specified'.
- AssertionError: Ref of the Deployment is 'wjslhw', expected the template's 'qx7tpl' (stack Output {"Value": {"Ref": "Snapshot"}} for an AWS::ApiGatewayV2::Deployment whose Properties set DeploymentId). GetDeployment on the template value must be refused NotFoundException 'Invalid Deployment identifier specified', and CreateStage(DeploymentId=<template value>) must be refused BadRequestException 'Deployment id does not exist'.
Cause 2: AssertionError: the stack naming an AuthorizerId ended 'CREATE_COMPLETE' — expected 'ROLLBACK_COMPLETE', no Outputs, and decisive events [('Guard','CREATE_COMPLETE'), ('Orders','CREATE_FAILED'), ('Orders','DELETE_COMPLETE'), ('Guard','DELETE_COMPLETE')].

## Steps to Reproduce
1. CreateStack with Resources: Api (AWS::ApiGatewayV2::Api, HTTP), Pool/Client (Cognito), Guard (AWS::ApiGatewayV2::Authorizer, JWT, Properties including AuthorizerId: '<literal>'), Outputs ApiId: {Ref: Api}. Wait for CREATE_COMPLETE, then DescribeStackResource(LogicalResourceId='Guard') -> PhysicalResourceId must be '<literal>', while GetAuthorizers lists one authorizer under a different, minted id.
2. CreateStack with a WEBSOCKET Api, a MOCK integration, a $default Route and Snapshot (AWS::ApiGatewayV2::Deployment, Properties DeploymentId: '<literal>'), Output SnapshotRef: {Ref: Snapshot} -> the output must be '<literal>'.
3. CreateStack with the authorizer from step 1 plus Orders (AWS::ApiGatewayV2::Route, AuthorizationType JWT, AuthorizerId: {Ref: Guard}) -> the stack must end ROLLBACK_COMPLETE; the same template without AuthorizerId must reach CREATE_COMPLETE with the route guarded by the minted id.
