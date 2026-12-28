Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__wafv2.deploy-loggingconfiguration-resourcearn-change-replaces-configuration
Issue-Key: cloudformation__wafv2.deploy-loggingconfiguration-resourcearn-change-replaces-configuration|run#9|AssertionError|assert status == "CREATE_COMPLETE", (
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 1043ded3d239bcec00e3369849d638929656cbdc

# cloudformation__wafv2: a stack carrying an AWS::S3::Bucket log destination beside two AWS::WAFv2::WebACLs ends ROLLBACK_COMPLETE — the bucket resource ends CREATE_FAILED, so the LoggingConfiguration move is never deployable

> _Note: this issue was identified against the code base at commit `1043ded3d239bcec00e3369849d638929656cbdc`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStack

## Description
Cause 1 of 1: a CreateStack whose template declares two AWS::WAFv2::WebACL resources (Left, Right), one AWS::S3::Bucket with an explicit BucketName and a PublicAccessBlockConfiguration, and an AWS::WAFv2::LoggingConfiguration pointing at one of the web ACLs with LogDestinationConfigs = [Fn::GetAtt Bucket.Arn], settles at ROLLBACK_COMPLETE instead of CREATE_COMPLETE. The two web ACLs provision fine; the Bucket resource ends CREATE_FAILED and takes the whole stack down with it. Failing check: cloudformation__wafv2.deploy-loggingconfiguration-resourcearn-change-replaces-configuration.

AWS: CloudFormation provisions AWS::S3::Bucket by calling S3 CreateBucket for the named bucket in the stack's own region (CreateBucketConfiguration.LocationConstraint = that region outside us-east-1), applies PublicAccessBlockConfiguration, and the resource reaches ResourceStatus CREATE_COMPLETE with Fn::GetAtt Bucket.Arn resolving to arn:aws:s3:::<bucket>; the stack then reaches StackStatus CREATE_COMPLETE, the WAFv2 LoggingConfiguration is attached to the referenced web ACL, Ref(Logs) resolves to that web ACL's ARN, and GetLoggingConfiguration for the other web ACL is refused WAFNonexistentItemException "AWS WAF couldn’t perform the operation because your resource doesn’t exist." Smithy (cloudformation): StackStatus carries CREATE_COMPLETE and ROLLBACK_COMPLETE and ResourceStatus carries CREATE_COMPLETE/CREATE_FAILED — the values are well-formed, the terminal state is wrong. Smithy (s3): CreateBucket models only BucketAlreadyExists and BucketAlreadyOwnedByYou; AuthorizationHeaderMalformed is S3's refusal for a SigV4 credential scope whose region does not match the addressed endpoint and is not a correct answer for a CreateBucket addressed to and signed for the caller's own region.

Emulator: DescribeStacks settles the stack at ROLLBACK_COMPLETE. The decisive event rows are [('Right','CREATE_COMPLETE'), ('Left','CREATE_COMPLETE'), ('Bucket','CREATE_FAILED'), ('Bucket','DELETE_COMPLETE'), ('Left','DELETE_COMPLETE'), ('Right','DELETE_COMPLETE'), ('<stack name>','ROLLBACK_COMPLETE')] — i.e. the WAFv2 resources create and only the bucket fails. Sibling checks deploying a bucket in other templates record the per-resource reason verbatim as Resource handler returned message: "The authorization header is malformed; the region '<signing region>' is wrong; expecting '<expected region>' (Service: S3, Status Code: 400, Request ID: <id>, Extended Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest), where the fixed text is "The authorization header is malformed; the region '...' is wrong; expecting '...'" and the two region names are values (the region signed for and the region the emulator expects); ids, token, attempt count and bucket name are per-run. Hypothesis (stated by neither the model nor the recording): the same region gate reported for other front doors also refuses this template's bucket.

Why: a client cannot deploy the documented WAFv2 logging shape — web ACL plus its S3 log destination plus the LoggingConfiguration in one stack — at all. The stack comes back ROLLBACK_COMPLETE with every resource torn down, so none of the create-only ResourceArn semantics can be exercised: Ref(Logs) is never resolvable, the UpdateStack that repoints ResourceArn at the other web ACL (which AWS satisfies by replacing the configuration, leaving the old web ACL with no logging configuration and ListLoggingConfigurations reporting only the new one) is never reached, and the delete-removes-logging behaviour is never observable.

Fix: the CloudFormation crate's AWS::S3::Bucket provisioning arm and the region/endpoint its in-process S3 client resolves — equivalently the S3 sigv4 credential-scope region check that refuses a regional CreateBucket made on CloudFormation's behalf; the WAFv2 WebACL and LoggingConfiguration arms are not implicated by this check's event rows.

Traces: cloudformation__wafv2.deploy-loggingconfiguration-resourcearn-change-replaces-configuration.

Open issues that do NOT cover this (none carries this check's replay key, and the report marked this failure neither ALREADY FILED nor OWNED): 20261227T075343Z-cloudformation-s3-a-stack-declaring-an-aws-s3.md, 20261227T074935Z-events-firehose-s3-every-cloudformation-deploy-in-this.md, 20261227T073111Z-cloudformation-ivs-realtime-a-plain-aws-s3-bucket.md and 20261227T070823Z-cloudformation-transfer-an-aws-s3-bucket-declared-with.md report the same bucket-create refusal behind other front doors; 20261226T225300Z-cloudformation-wafv2-4-net-new-causes-aws-wafv2.md and 20261217T043256Z-cloudformation-wafv2-3-net-new-causes-aws-wafv2-6b7609.md cover other cloudformation__wafv2 causes (WebACL update handler, duplicate-rule refusal, Scope-less RegexPatternSet) and not a bucket-blocked LoggingConfiguration deploy.

## Evidence
Behavioral suite replayed against the emulator built from this checkout: 320/338 passed; cloudformation__wafv2 scored 5/17.

Expected (AWS): DescribeStacks(...).Stacks[0].StackStatus == 'CREATE_COMPLETE' with the Bucket resource CREATE_COMPLETE; Outputs LogsRef == the Left web ACL ARN; GetLoggingConfiguration(ResourceArn=left).LoggingConfiguration.LogDestinationConfigs == [the bucket ARN]; GetLoggingConfiguration(ResourceArn=right) refused WAFNonexistentItemException "AWS WAF couldn’t perform the operation because your resource doesn’t exist."

Actual (emulator): AssertionError: stack ended 'ROLLBACK_COMPLETE': [('Right', 'CREATE_COMPLETE'), ('Left', 'CREATE_COMPLETE'), ('Bucket', 'CREATE_FAILED'), ('Bucket', 'DELETE_COMPLETE'), ('Left', 'DELETE_COMPLETE'), ('Right', 'DELETE_COMPLETE'), ('<stack name>', 'ROLLBACK_COMPLETE')] (check_cloudformation__wafv2_deploy_loggingconfiguration_resourcearn_change_replaces_configuration.py line 244). The stack name in the row list is this run's generated value; the requirement is that the bucket resource and the stack reach CREATE_COMPLETE.

## Steps to Reproduce
1. Build and boot the emulator from this checkout and replay simparity-behavioral-aws-v1, re-running cloudformation__wafv2.deploy-loggingconfiguration-resourcearn-change-replaces-configuration.
2. Or directly: CreateStack with Resources = {"Left": AWS::WAFv2::WebACL (Scope REGIONAL, DefaultAction Allow), "Right": the same, "Bucket": {"Type": "AWS::S3::Bucket", "Properties": {"BucketName": "aws-waf-logs-<unique lower-case suffix>", "PublicAccessBlockConfiguration": {"BlockPublicAcls": true, "BlockPublicPolicy": true, "IgnorePublicAcls": true, "RestrictPublicBuckets": true}}}, "Logs": {"Type": "AWS::WAFv2::LoggingConfiguration", "Properties": {"ResourceArn": {"Fn::GetAtt": ["Left", "Arn"]}, "LogDestinationConfigs": [{"Fn::GetAtt": ["Bucket", "Arn"]}]}}}.
3. Poll DescribeStacks until terminal — observe ROLLBACK_COMPLETE, and DescribeStackEvents showing the Bucket logical id CREATE_FAILED while Left and Right reached CREATE_COMPLETE.
4. Requirement: CREATE_COMPLETE for the bucket and the stack; then UpdateStack with ResourceArn repointed to Right reaches UPDATE_COMPLETE, Ref(Logs) becomes the Right ARN, GetLoggingConfiguration(right) reports the same bucket, and GetLoggingConfiguration(left) is refused WAFNonexistentItemException.
