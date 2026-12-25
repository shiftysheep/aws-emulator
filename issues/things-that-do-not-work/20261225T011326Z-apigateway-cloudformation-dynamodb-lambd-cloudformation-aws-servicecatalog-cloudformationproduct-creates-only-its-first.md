Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys
Issue-Key: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys|_run_cli#13|AssertionError|assert result.returncode == 0, (
Issue-Finder-Service: com.amazonaws.s3#AmazonS3
Issue-Trace-Services: com.amazonaws.apigateway#BackplaneControlService com.amazonaws.cloudformation#CloudFormation com.amazonaws.dynamodb#DynamoDB_20120810 com.amazonaws.lambda#AWSGirApiService com.amazonaws.lexruntimev2#AWSDeepSenseRunTimeServiceApi2_0 com.amazonaws.s3#AmazonS3 com.amazonaws.sfn#AWSStepFunctions com.amazonaws.ssm#AmazonSSM
Issue-Commit: 4de41c18eaa6f999092dbbc1a07aeca0adae3068

# cloudformation: AWS::ServiceCatalog::CloudFormationProduct creates only its first ProvisioningArtifactParameters entry, and AWS::ServiceCatalog::PortfolioPrincipalAssociation refuses the deployed IAM group ARN as "not an IAM ARN" (2 causes)

> _Note: this issue was identified against the code base at commit `4de41c18eaa6f999092dbbc1a07aeca0adae3068`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Two net-new root causes, both reached by the same `cdk deploy --all` of the reference estate's ServiceCatalog stack. Both must be closed before this issue is submitted.

Cause 1 of 2: a multi-version AWS::ServiceCatalog::CloudFormationProduct is refused instead of created.
Failing check ids: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys
AWS: Smithy (com-amazonaws-servicecatalog-aws242servicecatalogservice.json) models CreateProduct with ONE `ProvisioningArtifactParameters` (ProvisioningArtifactProperties) member, and CreateProvisioningArtifact(ProductId, Parameters, IdempotencyToken) for every further version; the modeled refusal class for a bad request is InvalidParametersException (400), and nothing in the model caps the number of provisioning artifacts a product may hold. The CloudFormation resource AWS::ServiceCatalog::CloudFormationProduct takes a LIST of ProvisioningArtifactParameters and creates EVERY entry (the first with the product, the rest as additional provisioning artifacts), so the resource reaches CREATE_COMPLETE and servicecatalog DescribeProductAsAdmin lists one ProvisioningArtifactSummaries entry per declared version — the recording shows the two declared versions (named v1 and v2 by this estate) both present.
Emulator: the resource's create fails with `Resource handler returned message: "this emulator creates only the first ProvisioningArtifactParameters entry of AWS::ServiceCatalog::CloudFormationProduct" (HandlerErrorCode: InvalidRequest)`, the stack rolls back, and `cdk deploy --all` exits 1 so nothing downstream of the stack is reached. The refusal text is emulator-authored prose that names the emulator itself; AWS emits no such message and no such refusal.
Why: a client cannot express a versioned Service Catalog product in IaC at all. Every product that carries more than one provisioning artifact — the normal shape for a catalog that publishes a new template version — fails its stack, and the client is told its template is an InvalidRequest rather than that the feature is unimplemented.
Fix: the AWS::ServiceCatalog::CloudFormationProduct resource handler in the CloudFormation emulator — create the product from the first ProvisioningArtifactParameters entry and issue CreateProvisioningArtifact for each remaining entry (and mirror that on update/delete), and drop the self-describing refusal.

Cause 2 of 2: AWS::ServiceCatalog::PortfolioPrincipalAssociation is refused because the IAM group ARN it is given carries a Region segment.
Failing check ids: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys
AWS: Smithy models AssociatePrincipalWithPortfolio.PrincipalARN as length 1..1000 with NO pattern, PrincipalType required, and InvalidParametersException (400) as the refusal class — so the service does not constrain the ARN's shape in the model. An IAM group ARN is `arn:<partition>:iam::<account-id>:group/<path><name>`: IAM is a global service and its ARNs carry an EMPTY region segment. CloudFormation's Fn::GetAtt `Arn` on an AWS::IAM::Group returns exactly that form, AWS::ServiceCatalog::PortfolioPrincipalAssociation accepts an IAM user/role/group ARN as its PrincipalARN, and the association is created with the stack (this is what CDK's `portfolio.giveAccessToGroup(group)` synthesizes).
Emulator: the resource's create fails with `Resource handler returned message: "Invalid principal ARN arn:aws:iam:<region>:<account-id>:group/<group-name>: not an IAM ARN" (HandlerErrorCode: InvalidRequest)`. The ARN quoted back in the refusal carries a Region segment between `iam:` and the account id, which no IAM ARN has, so the ARN the stack resolved for the deployed group is not an AWS-shaped IAM ARN. Message template: fixed text `Invalid principal ARN <arn>: not an IAM ARN`, with `<arn>` taken from the request; the region, account id and group name in any one run are per-run values. Hypothesis: a generic ARN builder that always interpolates the Region is used for the IAM group resource's `Arn` attribute, rather than IAM's own global ARN form (iam's own state builds the group ARN in services/service-com-amazonaws-iam-awsidentitymanagementv20100508/src/ops/create_group.rs via `crate::state::group_arn`, which the CloudFormation attribute does not appear to go through).
Why: two things break for a client. Any stack that grants a group access to a portfolio never deploys, and more broadly any template that consumes `Fn::GetAtt <IAM group>.Arn` hands a non-AWS ARN to whatever consumes it (a policy Principal, a trust statement, a tagging call), where it will either be refused or silently stored in a form no real AWS caller can match.
Fix: the CloudFormation AWS::IAM::Group resource handler's `Arn` attribute — it must resolve to the IAM global form `arn:<partition>:iam::<account-id>:group/<path><name>` with an empty region; and the AWS::ServiceCatalog::PortfolioPrincipalAssociation handler's principal validation must accept IAM user, role and group ARNs, since PrincipalARN is unpatterned in the model.

Related open issues (neither carries this check's replay key, and neither covers either cause): 20261109T220008Z-cloudformation-s3-servicecatalog-sts-createstack-rejects-aws-servicecatalog.md (the PortfolioPrincipalAssociation resource TYPE was unregistered — here the type is handled and refuses the principal ARN), and 20261029T191224Z-servicecatalog-service-catalog-portfolio-and-product-operations-diverge-from.md (portfolio/product API wording).

Traces: apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys — the check asserts, after the estate deploys, that DescribeProductAsAdmin's ProvisioningArtifactSummaries names both declared versions; it never gets there because `cdk deploy --all` exits 1 on these two resource failures.

## Evidence
Replay report (simparity-behavioral-aws-v1), service heading `### apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions`.

[mismatch] apigateway__cloudformation__dynamodb__lambda__s3__ssm__stepfunctions.cdk-reference-estate-deploys-serves-and-destroys
  AssertionError: `cdk deploy --all` exited 1, expected 0; output tail:
    "❌  sim2real-ref-<id>-ServiceCatalog failed to deploy
     DeploymentError: Resource updates failed:
     sim2real-ref-<id>-ServiceCatalog/Ec2Product/Resource (AWS::ServiceCatalog::CloudFormationProduct Ec2Product298252B5)
       Resource handler returned message: \"this emulator creates only the first ProvisioningArtifactParameters entry of
       AWS::ServiceCatalog::CloudFormationProduct\" (HandlerErrorCode: InvalidRequest)
     sim2real-ref-<id>-ServiceCatalog/Portfolio/PortolioPrincipalAssociation... (AWS::ServiceCatalog::PortfolioPrincipalAssociation)
       Resource handler returned message: \"Invalid principal ARN arn:aws:iam:us-east-1:000000000000:group/sim2real-ref-<id>-Testers:
       not an IAM ARN\" (HandlerErrorCode: InvalidRequest)"

  Expected (AWS): both resources reach CREATE_COMPLETE; the stack deploys; servicecatalog DescribeProductAsAdmin(Id=<ProductId>) returns ProvisioningArtifactSummaries whose names are the two declared versions, and the group is associated with the portfolio.
  Actual (emulator): the two refusals above roll the stack back. The stack name, the group name, the account id and the Region in the quoted ARN are per-run values; the requirements are (a) that every ProvisioningArtifactParameters entry is created and (b) that an IAM group ARN resolved by the stack has an empty region segment and is accepted as a portfolio principal.

## Steps to Reproduce
1. Boot the emulator and bootstrap the CDK toolkit (or use raw CreateStack with the equivalent template).
2. Cause 1: CreateStack with a template containing an AWS::ServiceCatalog::CloudFormationProduct whose ProvisioningArtifactParameters list has TWO entries (e.g. Name: v1 and Name: v2, each with an Info.LoadTemplateFromURL). The resource fails with `Resource handler returned message: "this emulator creates only the first ProvisioningArtifactParameters entry of AWS::ServiceCatalog::CloudFormationProduct"` (HandlerErrorCode: InvalidRequest) and the stack rolls back. Expected: CREATE_COMPLETE, and servicecatalog describe_product_as_admin(Id=<product>) lists both artifact names.
3. Cause 2: CreateStack with a template containing an AWS::IAM::Group plus an AWS::ServiceCatalog::Portfolio and an AWS::ServiceCatalog::PortfolioPrincipalAssociation whose PrincipalARN is `{"Fn::GetAtt": ["<Group>", "Arn"]}` and PrincipalType IAM. The resource fails with `Resource handler returned message: "Invalid principal ARN arn:aws:iam:<region>:<account>:group/<name>: not an IAM ARN"`. Expected: the association is created; and the group's Arn attribute reads `arn:aws:iam::<account>:group/<name>` with no Region segment.
