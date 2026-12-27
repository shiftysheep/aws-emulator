Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation.deploy-cfn-authorizer-carries-no-stack-system-tags-beside-tagged-rest-api apigateway__cloudformation.deploy-cfn-documentation-version-template-tags-rejected apigateway__cloudformation.deploy-cfn-gateway-response-template-setting-read-only-id-rejected apigateway__cloudformation.deploy-sam-api-definition-body-aws-include-expands-into-rest-api apigateway__cloudformation.sam-api-include-of-absent-s3-key-change-set-execute-rejected
Issue-Key: apigateway__cloudformation.deploy-cfn-authorizer-carries-no-stack-system-tags-beside-tagged-rest-api|run#18|AssertionError|assert api_tags == want_api, (
Issue-Key: apigateway__cloudformation.deploy-cfn-documentation-version-template-tags-rejected|run#19|AssertionError|assert rows == want, f"validation rows {rows!r}, expected {want!r}"
Issue-Key: apigateway__cloudformation.deploy-cfn-gateway-response-template-setting-read-only-id-rejected|run#20|AssertionError|assert got == ("Id is a read only property", "InvalidRequest"), f"handler reason {got!r}"
Issue-Key: apigateway__cloudformation.deploy-sam-api-definition-body-aws-include-expands-into-rest-api|run#23|AssertionError|assert status == "CREATE_COMPLETE", f"stack ended {status!r}"
Issue-Key: apigateway__cloudformation.sam-api-include-of-absent-s3-key-change-set-execute-rejected|run#15|AssertionError|assert settled == "CREATE_COMPLETE", f"control stack ended at {settled!r}"
Issue-Finder-Service: com.amazonaws.apigateway#BackplaneControlService
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 81a4d5b237a69fc66bf66bd673b6b367dcabbf57

# apigateway__cloudformation: 4 causes — missing stack system tags on the REST API, no Unsupported-property validation row, wrong read-only-Id refusal reason, AWS::Include rolls the stack back

> _Note: this issue was identified against the code base at commit `81a4d5b237a69fc66bf66bd673b6b367dcabbf57`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Four distinct root causes in the CloudFormation handling of API Gateway resources. A fixer must close all four.

Cause 1 of 4: a CloudFormation-managed REST API does not carry the stack's system tags.
AWS: every resource CloudFormation provisions that supports tags carries the three system tags aws:cloudformation:logical-id, aws:cloudformation:stack-id and aws:cloudformation:stack-name alongside the template's own tags, so GetTags/GetRestApi on the REST API lists them beside the user tags. The keys are fixed; their values are the resource's logical id and the stack's id and name.
Emulator: the REST API's tag keys are only the template's own ('sim2real', 'team') — the three aws:cloudformation:* tags are absent.
Why: tooling that finds stack-owned resources by tag, cost allocation and drift tools see an untagged resource and treat it as unmanaged.
Fix: the tag propagation in the CloudFormation resource handler for AWS::ApiGateway::RestApi (and its siblings). Open issue 20261127T214652Z-apigateway-cloudformation-5-net-new-causes-api-gateway reports the same gap for AWS::ApiGateway::ClientCertificate; this cause is the REST API resource and is not covered by its replay key.
Traces: apigateway__cloudformation.deploy-cfn-authorizer-carries-no-stack-system-tags-beside-tagged-rest-api.

Cause 2 of 4: template validation reports no row for an unsupported property.
AWS: a template that sets Tags on AWS::ApiGateway::DocumentationVersion, which has no Tags property, produces a validation finding — a PROPERTY_VALIDATION row with status FAILED, result FAIL, description 'Unsupported property [Tags]' and the property path '/Resources/<logical id>/Properties/Tags'. The description's fixed text is 'Unsupported property [<name>]'; the member name and the resource path come from the template.
Emulator: the validation result carries no rows at all.
Why: a client validating a template before deploying gets a clean bill for a template AWS flags, and only discovers the problem (or silently loses the property) at deploy time.
Fix: the property-level template validator in the CloudFormation emulator — unknown properties of a resource type must emit a PROPERTY_VALIDATION FAILED row.
Traces: apigateway__cloudformation.deploy-cfn-documentation-version-template-tags-rejected.

Cause 3 of 4: the refusal reason for a read-only property is the emulator's own prose.
AWS: setting Id on AWS::ApiGateway::GatewayResponse fails the resource with HandlerErrorCode InvalidRequest and the status reason 'Id is a read only property'. The whole reason text is fixed except the property name.
Emulator: refuses with InvalidRequest but the reason 'this emulator does not apply the Id property of AWS::ApiGateway::GatewayResponse'.
Why: the reason text is what a client reads from DescribeStackEvents to learn why the resource failed; emulator-specific prose cannot be matched by tooling and reveals the emulator.
Fix: the AWS::ApiGateway::GatewayResponse handler's read-only-property refusal message.
Traces: apigateway__cloudformation.deploy-cfn-gateway-response-template-setting-read-only-id-rejected.

Cause 4 of 4: Fn::Transform AWS::Include in a SAM DefinitionBody rolls the stack back.
AWS: Fn::Transform {"Name": "AWS::Include", "Parameters": {"Location": "s3://<bucket>/<key>"}} inside an AWS::Serverless::Api DefinitionBody is expanded at transform time, the OpenAPI fragment becomes the REST API's definition and the stack reaches CREATE_COMPLETE; only an absent S3 key makes the change set's execution fail, and then it fails naming the missing location.
Emulator: the stack whose include location exists ends ROLLBACK_COMPLETE, and the control stack of the absent-key check also ends ROLLBACK_COMPLETE — the include is never expanded, so both the success path and the specific refusal are wrong.
Why: any SAM/CloudFormation template that factors its API definition into an included S3 document cannot be deployed at all.
Fix: AWS::Include transform expansion in the CloudFormation template processor, before the AWS::Serverless transform runs.
Traces: apigateway__cloudformation.deploy-sam-api-definition-body-aws-include-expands-into-rest-api, apigateway__cloudformation.sam-api-include-of-absent-s3-key-change-set-execute-rejected.

## Evidence
Cause 1: AssertionError: REST API tag keys ['sim2real', 'team'], expected ['aws:cloudformation:logical-id', 'aws:cloudformation:stack-id', 'aws:cloudformation:stack-name', 'sim2real', 'team'].
Cause 2: AssertionError: validation rows [], expected [('Version', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', 'Unsupported property [Tags]', '/Resources/Version/Properties/Tags')].
Cause 3: AssertionError: handler reason ('this emulator does not apply the Id property of AWS::ApiGateway::GatewayResponse', 'InvalidRequest'); expected ('Id is a read only property', 'InvalidRequest').
Cause 4: AssertionError: stack ended 'ROLLBACK_COMPLETE' (expected CREATE_COMPLETE with the included paths present); AssertionError: control stack ended at 'ROLLBACK_COMPLETE'.

## Steps to Reproduce
Cause 1: deploy a stack with AWS::ApiGateway::RestApi (template Tags set) plus an AWS::ApiGateway::Authorizer, then GetTags on the REST API ARN and list the keys.
Cause 2: ValidateTemplate/CreateChangeSet for a template whose AWS::ApiGateway::DocumentationVersion resource sets Properties.Tags, then read the validation rows.
Cause 3: deploy a stack whose AWS::ApiGateway::GatewayResponse sets the Id property and read the failed resource's status reason from DescribeStackEvents.
Cause 4: upload an OpenAPI fragment to S3; deploy a SAM template whose AWS::Serverless::Api DefinitionBody is {"Fn::Transform": {"Name": "AWS::Include", "Parameters": {"Location": "s3://<bucket>/<key>"}}} and watch the stack status.
