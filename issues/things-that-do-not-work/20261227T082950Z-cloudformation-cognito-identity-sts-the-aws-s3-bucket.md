Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__cognito-identity__sts.xsvc-cognito-identity-3-cfn-principal-tag-mapping-gates-s3-read-by-session-tag
Issue-Key: cloudformation__cognito-identity__sts.xsvc-cognito-identity-3-cfn-principal-tag-mapping-gates-s3-read-by-session-tag|_wait_stack#10|AssertionError|raise AssertionError(f"stack {stack} reached {status!r}, wanted {want!r}; failures: "
Issue-Finder-Service: com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.cognitoidentity#AWSCognitoIdentityService com.amazonaws.sts#AWSSecurityTokenServiceV20110615
Issue-Commit: b67c690bd9d8a6af22ad47c178534c0850b6c78c

# cloudformation__cognito-identity__sts: the AWS::S3::Bucket resource in a Cognito principal-tag stack is refused by S3 with AuthorizationHeaderMalformed ('expecting us-east-1'), so the whole stack ends ROLLBACK_COMPLETE

> _Note: this issue was identified against the code base at commit `b67c690bd9d8a6af22ad47c178534c0850b6c78c`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares an AWS::S3::Bucket (with an explicit, valid BucketName) alongside a Cognito user pool, identity pool, principal-tag mapping and a federated IAM role settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE, because CloudFormation's own AWS::S3::Bucket provisioning call is refused by the emulator's S3 with a SigV4 credential-scope region error. Failing check: cloudformation__cognito-identity__sts.xsvc-cognito-identity-3-cfn-principal-tag-mapping-gates-s3-read-by-session-tag.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own region (CreateBucketConfiguration.LocationConstraint set to that region outside us-east-1). The resource reaches ResourceStatus CREATE_COMPLETE, Fn::GetAtt on its Arn resolves, the bucket policy declared over it is applied, and the stack reaches StackStatus CREATE_COMPLETE. Smithy (s3): CreateBucket models only BucketAlreadyExists and BucketAlreadyOwnedByYou; AuthorizationHeaderMalformed is S3's refusal for a request whose SigV4 credential-scope region does not match the region of the addressed endpoint/bucket, and it is not a correct answer for a CreateBucket that is addressed to and signed for the caller's own region. Smithy (cloudformation): StackStatus carries CREATE_COMPLETE and ROLLBACK_COMPLETE and ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED — the values are well-formed, the terminal state is wrong. Recorded behavior: the same check's direct s3 clients, signed for the request region, are accepted by this emulator; only the call CloudFormation makes for itself is refused.

Emulator: DescribeStacks settles the stack at ROLLBACK_COMPLETE and DescribeStackEvents carries the bucket's logical id CREATE_FAILED with ResourceStatusReason: Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest). In that message the fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'"; the two region names are values (the region signed for and the region the emulator expects — us-west-2 and us-east-1 in this run), and the request ids, request token, attempt count and generated bucket name are per-run values, not part of the requirement. Status 400 and code AuthorizationHeaderMalformed are what S3 returned; the requirement is that no such refusal occurs at all for a regional CreateBucket.

Why: a client cannot deploy the documented Cognito identity-pool principal-tag estate — the bucket whose resource policy carries the aws:PrincipalTag condition never exists, every resource is torn down, and the downstream behaviour the check grades (a federated session's tag gating s3:GetObject by prefix) can never be observed. Any stack that merely contains an S3 bucket is undeployable outside us-east-1.

Hypothesis (stated by neither the model nor the recording): the provisioner's in-process S3 client resolves an endpoint the emulator treats as us-east-1 while signing for the stack's region, or the S3 SigV4 credential-scope region gate fixes the expected region at us-east-1 for internally originated calls.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the region/endpoint its in-process S3 client resolves — equivalently the S3 SigV4 credential-scope region check that insists on us-east-1 for a regional bucket.

Traces: cloudformation__cognito-identity__sts.xsvc-cognito-identity-3-cfn-principal-tag-mapping-gates-s3-read-by-session-tag.

Open issues that do NOT cover this check (none of them carries its replay key, and the suite did not mark it OWNED): 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md, 20261227T075343Z-cloudformation-s3-s3control-an-aws-s3-bucket-in.md, 20261227T074935Z-cloudformation-events-sqs-cdk-bootstrap-fails-the-staging.md and 20261227T075830Z-cloudformation-dynamodb-s3-every-s3-call-cloudformation-makes.md report the same region gate behind other front doors and other service headings.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 382/435 passed; cloudformation__cognito-identity__sts scored 1/2.

Expected (AWS): DescribeStacks(...).Stacks[0].StackStatus == 'CREATE_COMPLETE' with the AWS::S3::Bucket resource CREATE_COMPLETE, after which the federated Cognito session's principal tag gates s3:GetObject on the templated tenant prefixes.

Actual (emulator): AssertionError: stack sim2real-xsvc-ci3-ptag-<suffix> reached 'ROLLBACK_COMPLETE', wanted 'CREATE_COMPLETE'; failures: ['Bucket: Resource handler returned message: "The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: 1); the bucket it created could not be deleted again: AuthorizationHeaderMalformed: The authorization header is malformed; the region 'us-west-2' is wrong; expecting 'us-east-1' ..." (RequestToken: <token>, HandlerErrorCode: InvalidRequest)']

The region pair, ids, token and generated stack/bucket names are this run's values; the requirement is that CloudFormation's CreateBucket for a bucket in the request's region succeeds and the stack reaches CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout in a non-us-east-1 region and replay simparity-behavioral-aws-v1, re-running cloudformation__cognito-identity__sts.xsvc-cognito-identity-3-cfn-principal-tag-mapping-gates-s3-read-by-session-tag.
2. Or directly: CreateStack with a template whose Resources include {"Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "<unique lower-case name>"}}} together with AWS::Cognito::UserPool / ::UserPoolClient / ::IdentityPool / ::IdentityPoolRoleAttachment / ::IdentityPoolPrincipalTag and an AWS::IAM::Role trusted by cognito-identity.amazonaws.com.
3. Poll DescribeStacks until terminal — observe ROLLBACK_COMPLETE, and DescribeStackEvents showing the bucket's logical id CREATE_FAILED with S3's 400 AuthorizationHeaderMalformed "the region '<request region>' is wrong; expecting 'us-east-1'" as its ResourceStatusReason.
4. Requirement: the bucket resource and the stack both reach CREATE_COMPLETE; a direct s3 CreateBucket signed for the same region already succeeds against this emulator, so only the call CloudFormation makes for itself diverges.
