Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation__lambda.deploy-lambda-capacity-provider-getatt-of-writable-name-rolls-back-twin-getatt-state-deploys cloudformation__lambda.deploy-lambda-capacity-provider-max-vcpu-change-updates-the-same-provider-in-place cloudformation__lambda.deploy-lambda-capacity-provider-name-change-replaces-the-provider cloudformation__lambda.deploy-lambda-capacity-provider-operator-role-change-replaces-while-tag-change-does-not cloudformation__lambda.deploy-lambda-capacity-provider-permissions-config-change-replaces-the-provider cloudformation__lambda.deploy-lambda-capacity-provider-template-written-state-ignored-getatt-reports-lambdas-state cloudformation__lambda.deploy-lambda-capacity-provider-vpc-config-change-replaces-the-provider cloudformation__lambda.deploy-lambda-named-capacity-provider-instance-requirements-change-rejected cloudformation__lambda.deploy-lambda-named-capacity-provider-vpc-config-change-rejected cloudformation__lambda.deploy-lambda-unnamed-capacity-provider-instance-requirements-change-replaces-it cloudformation__lambda.cfn-lambda-url-cors-empty-allow-header-update-rejected cloudformation__lambda.cfn-lambda-url-cors-expose-headers-over-100-rejected cloudformation__lambda.cfn-lambda-url-cors-origin-over-253-chars-update-rejected cloudformation__lambda.deploy-lambda-url-cors-allow-header-over-1024-chars-rejected cloudformation__lambda.deploy-lambda-url-cors-empty-allow-origin-rejected cloudformation__lambda.deploy-lambda-url-cors-expose-header-over-1024-chars-rejected cloudformation__lambda.deploy-lambda-url-cors-seven-allow-methods-rejected cloudformation__lambda.cfn-lambda-url-numeric-version-qualifier-rejected cloudformation__lambda.cfn-lambda-url-target-function-arn-off-pattern-update-rejected cloudformation__lambda.deploy-url-invoke-mode-outside-enum-change-set-rejected cloudformation__lambda.deploy-lambda-url-tags-property-rejected-untagged-twin-serves-config cloudformation__lambda.deploy-lambda-url-qualifier-change-replaces-the-url cloudformation__lambda.deploy-url-getatt-function-url-unsigned-request-rejected cloudformation__lambda.deploy-lambda-resource-policy-dotted-resource-arn-rejected cloudformation__lambda.deploy-lambda-resourcepolicy-tags-property-rejected cloudformation__lambda.deploy-lambda-resource-policy-untouched-by-stack-tag-update cloudformation__lambda.deploy-sam-function-url-cors-max-age-over-86400-rejected
Issue-Key: cloudformation__lambda|CreateStack|ValidationError
Issue-Key: cloudformation__lambda.cfn-lambda-url-cors-empty-allow-header-update-rejected|run#13|AssertionError|assert (cs["Status"], cs["ExecutionStatus"]) == ("FAILED", "UNAVAILABLE"), (
Issue-Key: cloudformation__lambda.cfn-lambda-url-cors-expose-headers-over-100-rejected|run#18|AssertionError|assert cs["Status"] == "FAILED", (
Issue-Key: cloudformation__lambda.cfn-lambda-url-cors-origin-over-253-chars-update-rejected|run#19|AssertionError|assert found == want, f"validation errors: expected {want!r}, got {found!r}"
Issue-Key: cloudformation__lambda.deploy-lambda-url-cors-allow-header-over-1024-chars-rejected|run#16|AssertionError|assert bad_status == "FAILED", (
Issue-Key: cloudformation__lambda.deploy-lambda-url-cors-empty-allow-origin-rejected|run#16|AssertionError|assert bad_status == "FAILED", (
Issue-Key: cloudformation__lambda.deploy-lambda-url-cors-expose-header-over-1024-chars-rejected|run#16|AssertionError|assert bad_status == "FAILED", (
Issue-Key: cloudformation__lambda.deploy-lambda-url-cors-seven-allow-methods-rejected|run#9|AssertionError|assert found == expected, f"validation errors {found!r}, expected {expected!r}"
Issue-Key: cloudformation__lambda.cfn-lambda-url-numeric-version-qualifier-rejected|run#19|AssertionError|assert rows == want, f"validation failures {rows!r}, expected {want!r}"
Issue-Key: cloudformation__lambda.cfn-lambda-url-target-function-arn-off-pattern-update-rejected|run#20|AssertionError|assert got == want, f"validation errors: expected {want!r}, got {got!r}"
Issue-Key: cloudformation__lambda.deploy-url-invoke-mode-outside-enum-change-set-rejected|run#16|AssertionError|assert (bad["Status"], bad["ExecutionStatus"]) == ("FAILED", "UNAVAILABLE"), (
Issue-Key: cloudformation__lambda.deploy-lambda-url-tags-property-rejected-untagged-twin-serves-config|run#12|AssertionError|assert failed == {tagged["StackName"]}, (
Issue-Key: cloudformation__lambda.deploy-lambda-url-qualifier-change-replaces-the-url|run#8|AssertionError|assert created == "CREATE_COMPLETE", f"the stack ended {created!r}, not CREATE_COMPLETE"
Issue-Key: cloudformation__lambda.deploy-url-getatt-function-url-unsigned-request-rejected|run#15|AssertionError|assert (parts.scheme, parts.path, parts.query) == ("https", "/", ""), (
Issue-Key: cloudformation__lambda.deploy-lambda-resource-policy-dotted-resource-arn-rejected|run#9|AssertionError|assert failures == want, f"validation events {failures!r}, expected {want!r}"
Issue-Key: cloudformation__lambda.deploy-lambda-resourcepolicy-tags-property-rejected|run#10|AssertionError|assert found == expected, f"validation errors {found!r}, expected {expected!r}"
Issue-Key: cloudformation__lambda.deploy-lambda-resource-policy-untouched-by-stack-tag-update|run#21|AssertionError|assert "Worker" in touched and "InvokeGrant" not in touched, (
Issue-Key: lambda|GetFunctionUrlConfig|ResourceNotFoundException
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 50259ecb41579669d9f749649fa38e23c2651277

# cloudformation__lambda: 10 net-new causes — AWS::Lambda::CapacityProvider is an unrecognized resource type, and AWS::Lambda::Url / AWS::Lambda::ResourcePolicy skip every modelled property constraint

> _Note: this issue was identified against the code base at commit `50259ecb41579669d9f749649fa38e23c2651277`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateChangeSet

## Description
Ten distinct net-new root causes in CloudFormation's Lambda resource providers, all grounded in failing behavioral checks under the `cloudformation__lambda` heading. None is covered by the open issues 20261127T225047Z-cloudformation-lambda-9-net-new-causes-resource-schema.md (which owns a neighbouring set of AWS::Lambda::Url/Permission/Version schema checks but not these replay keys), 20261209T095639Z-cloudformation-lambda-resources-5-net-new-causes-eventinvokeconfig.md, or 20261201T231516Z-cloudformation-lambda-2-causes-the-sam-transform-never.md.

Cause 1 of 10: AWS::Lambda::CapacityProvider is not a registered CloudFormation resource type.
AWS: CloudFormation registers AWS::Lambda::CapacityProvider and provisions it through the Lambda capacity-provider API (CreateCapacityProvider/GetCapacityProvider/UpdateCapacityProvider/DeleteCapacityProvider are present in the Lambda Smithy model served by this emulator, and a capacity provider is createable directly). A template naming it is accepted and the stack reaches CREATE_COMPLETE; create-only property changes (Name, OperatorRole, PermissionsConfig, VpcConfig, InstanceRequirements) plan a replacement, mutable ones (MaxVCpu, Tags) update in place, and a named provider refuses a replacement that would reuse its name.
Emulator: every CreateStack carrying the type is refused 400 ValidationError with `Template format error: Unrecognized resource types: [AWS::Lambda::CapacityProvider]`, so no capacity-provider behaviour is reachable at all. Fixed text of the message is `Template format error: Unrecognized resource types: [...]`; the bracketed list is the request's unrecognized type names — here it should not be produced at all.
Why: a client that models Lambda managed-instance capacity in CloudFormation cannot deploy at all; the template is rejected before any resource is created.
Fix: the CloudFormation type registry / resource-provider table must register AWS::Lambda::CapacityProvider and route its create/read/update/delete to the Lambda capacity-provider handlers. Related but NOT the same work item: open issue 20261109T163411Z-cloudformation-ec2-iam-lambda-cloudformation-does-not-recognize-aws-lambda-capacityprovider-so.md carries the `cloudformation__ec2__iam__lambda` replay keys only.
Traces: cloudformation__lambda.deploy-lambda-capacity-provider-getatt-of-writable-name-rolls-back-twin-getatt-state-deploys, .deploy-lambda-capacity-provider-max-vcpu-change-updates-the-same-provider-in-place, .deploy-lambda-capacity-provider-name-change-replaces-the-provider, .deploy-lambda-capacity-provider-operator-role-change-replaces-while-tag-change-does-not, .deploy-lambda-capacity-provider-permissions-config-change-replaces-the-provider, .deploy-lambda-capacity-provider-template-written-state-ignored-getatt-reports-lambdas-state, .deploy-lambda-capacity-provider-vpc-config-change-replaces-the-provider, .deploy-lambda-named-capacity-provider-instance-requirements-change-rejected, .deploy-lambda-named-capacity-provider-vpc-config-change-rejected, .deploy-lambda-unnamed-capacity-provider-instance-requirements-change-replaces-it

Cause 2 of 10: AWS::Lambda::Url Cors member constraints are never validated, so a change set that AWS fails stays CREATE_COMPLETE/AVAILABLE.
AWS: Smithy (Lambda) — Cors.AllowHeaders @length max 100 of Header (@length min 0 max 1024), Cors.ExposeHeaders @length max 100 of Header, Cors.AllowMethods @length max 6 of Method, Cors.AllowOrigins @length max 100 of Origin (@length min 1 max 253), Cors.MaxAge @range 0..86400. CloudFormation enforces these as schema constraints before provisioning: CreateChangeSet/DescribeChangeSet report Status FAILED with ExecutionStatus UNAVAILABLE and emit a PROPERTY_VALIDATION validation failure naming the offending property path (/Resources/<LogicalId>/Properties/Cors/<Member>); a CreateStack with the same body ends ROLLBACK_COMPLETE with the resource CREATE_FAILED.
Emulator: every one of these bodies is accepted — the change set reads Status CREATE_COMPLETE and ExecutionStatus AVAILABLE (and reports no validation failures at all), e.g. an empty AllowHeaders entry, 101 ExposeHeaders, a 1025-character AllowHeaders entry, a 254-character AllowOrigins entry, an empty AllowOrigins entry, a 1025-character ExposeHeaders entry and seven AllowMethods.
Why: a client gets a change set it believes is safe to execute and a URL configured outside the service's own limits; the CORS misconfiguration surfaces only in the browser, never as the modelled refusal.
Fix: the AWS::Lambda::Url resource provider's pre-provision property validation (the change-set/stack schema validator), which must apply the Cors member length/range constraints and raise PROPERTY_VALIDATION.
Traces: cloudformation__lambda.cfn-lambda-url-cors-empty-allow-header-update-rejected, .cfn-lambda-url-cors-expose-headers-over-100-rejected, .cfn-lambda-url-cors-origin-over-253-chars-update-rejected, .deploy-lambda-url-cors-allow-header-over-1024-chars-rejected, .deploy-lambda-url-cors-empty-allow-origin-rejected, .deploy-lambda-url-cors-expose-header-over-1024-chars-rejected, .deploy-lambda-url-cors-seven-allow-methods-rejected

Cause 3 of 10: AWS::Lambda::Url TargetFunctionArn / Qualifier patterns and the InvokeMode enum are not enforced.
AWS: Smithy (Lambda) — FunctionUrlQualifier @length 1..128 @pattern `^((?!^\d+$)^[0-9a-zA-Z-_]+$)$` (so a purely numeric version qualifier is off-pattern), the function-name/ARN member of CreateFunctionUrlConfig carries the function-ARN pattern, and InvokeMode is an enum of exactly BUFFERED and RESPONSE_STREAM. CloudFormation reports each as a PROPERTY_VALIDATION / FAILED / FAIL validation failure on the property path (/Resources/<LogicalId>/Properties/Qualifier, .../Properties/TargetFunctionArn) and the change set settles Status FAILED, ExecutionStatus UNAVAILABLE.
Emulator: the validation-failure list comes back empty and the change set settles CREATE_COMPLETE/AVAILABLE — an all-digits Qualifier, an off-pattern TargetFunctionArn on update, and an InvokeMode of `STREAMED` are all accepted.
Why: a template with a typo'd qualifier, a malformed target ARN or an invented invoke mode is executed instead of refused, and the resulting URL points nowhere or streams against the caller's expectation.
Fix: the AWS::Lambda::Url resource provider's property validation for TargetFunctionArn, Qualifier and InvokeMode.
Traces: cloudformation__lambda.cfn-lambda-url-numeric-version-qualifier-rejected, .cfn-lambda-url-target-function-arn-off-pattern-update-rejected, .deploy-url-invoke-mode-outside-enum-change-set-rejected

Cause 4 of 10: AWS::Lambda::Url does not reject the undeclared `Tags` property.
AWS: AWS::Lambda::Url declares no Tags property (the Lambda function-URL API has no tagging surface), so CloudFormation refuses the template with a validation error `Unsupported property [Tags]` on /Resources/<LogicalId>/Properties/Tags and only the stack carrying it fails to create; its untagged twin stack creates and serves the URL configuration.
Emulator: the tagged stack is not the only failure — the run reports one failing logical id rather than the stack itself, i.e. the undeclared property is not refused as an unsupported property at validation time.
Why: a client that mistakenly tags a function URL gets a silently-accepted template instead of the modelled refusal, so the drift between template and service state is never reported.
Fix: the AWS::Lambda::Url resource schema's unknown-property rejection in the template validator.
Traces: cloudformation__lambda.deploy-lambda-url-tags-property-rejected-untagged-twin-serves-config

Cause 5 of 10: a Qualifier change on AWS::Lambda::Url rolls the stack back instead of replacing the URL.
AWS: Qualifier is a create-only property of AWS::Lambda::Url; changing it replaces the resource — the update stack reaches CREATE_COMPLETE (and then UPDATE_COMPLETE on the change) with a new function URL for the new qualifier.
Emulator: the stack ends ROLLBACK_COMPLETE instead of CREATE_COMPLETE, so the replacement never happens.
Why: a client cannot move a function URL onto a different alias/version; the deploy fails and the previous URL is left as the only reachable endpoint.
Fix: the AWS::Lambda::Url handler's create/replacement path and the create-only classification of Qualifier.
Traces: cloudformation__lambda.deploy-lambda-url-qualifier-change-replaces-the-url

Cause 6 of 10: the FunctionUrl a stack publishes is a path-style loopback URL, not a host-form function URL.
AWS: Smithy (Lambda) — FunctionUrl @length 40..100; AWS publishes `https://<url-id>.lambda-url.<region>.on.aws/`, i.e. scheme https, path `/`, empty query, with the url-id in the HOST.
Emulator: Fn::GetAtt FunctionUrl yields scheme/path/query of ('https', '/_aws/lambda-url/<url-id>/', '') — the identifier is in the PATH and the path is not `/`.
Why: a client that appends its own request path to the published URL, or signs the request for the published host, addresses the wrong resource; an unsigned request to a sigv4-protected URL cannot be refused the way AWS refuses it.
Fix: the function-URL address the Lambda handler mints and the stack output serializes. Related open issue naming the same shape for the Lambda service itself: 20261222T114024Z-cloudfront-lambda-logs-createfunctionurlconfig-publishes-a-path-style.md — it does not carry this check's replay key.
Traces: cloudformation__lambda.deploy-url-getatt-function-url-unsigned-request-rejected

Cause 7 of 10: AWS::Lambda::ResourcePolicy ResourceArn is not validated against the Lambda resource-ARN pattern.
AWS: Smithy (Lambda) — PutResourcePolicy.ResourceArn @length 0..512 @pattern `^arn:(aws[a-zA-Z-]*)?:lambda:(eusc-)?[a-z]{2}((-gov)|(-iso([a-z]?)))?-[a-z]+-\d{1}:\d{12}:(function:[a-zA-Z0-9-_]+(:(\$LATEST(\.PUBLISHED)?|[a-zA-Z0-9-_])+)?|runtime/[a-zA-Z0-9-_./]+)$`, so a function name containing a dot is off-pattern. CloudFormation reports a PROPERTY_VALIDATION / FAILED / FAIL validation failure on /Resources/<LogicalId>/Properties/ResourceArn (once per change set it is submitted in).
Emulator: the validation-failure list is empty — the dotted resource ARN is accepted.
Why: a policy is attached to an ARN Lambda cannot own, so the grant silently applies to nothing and the template error is never reported.
Fix: the AWS::Lambda::ResourcePolicy provider's ResourceArn property validation.
Traces: cloudformation__lambda.deploy-lambda-resource-policy-dotted-resource-arn-rejected

Cause 8 of 10: AWS::Lambda::ResourcePolicy does not reject the undeclared `Tags` property.
AWS: the resource declares no Tags property, so CloudFormation refuses the template with validation error `Unsupported property [Tags]` on /Resources/<LogicalId>/Properties/Tags.
Emulator: the validation-error list is empty; the property is accepted.
Why: the template is executed with a property the service never stores, so the client's tagging intent is silently dropped instead of being reported.
Fix: the AWS::Lambda::ResourcePolicy resource schema's unknown-property rejection.
Traces: cloudformation__lambda.deploy-lambda-resourcepolicy-tags-property-rejected

Cause 9 of 10: a tag-only stack update touches the AWS::Lambda::ResourcePolicy resource.
AWS: AWS::Lambda::ResourcePolicy has no tag surface, so propagating changed stack tags updates only the taggable resources (the function and its role); the resource-policy resource is not in the update's resource set.
Emulator: the tag-only update touches the resource policy too — the touched set was ['InvokeGrant', 'Worker', 'WorkerRole', <stack-tag resource>] where only the taggable resources belong.
Why: a tag-only update rewrites a live resource policy, which can churn its revision id and can fail an update that should have been a no-op for that resource.
Fix: the tag-propagation pass in the stack-update planner, which must skip resources with no tag surface.
Traces: cloudformation__lambda.deploy-lambda-resource-policy-untouched-by-stack-tag-update

Cause 10 of 10: a SAM AWS::Serverless::Function with an over-limit FunctionUrlConfig.Cors.MaxAge is neither refused nor given a function URL.
AWS: Smithy (Lambda) — Cors.MaxAge @range 0..86400; a SAM FunctionUrlConfig whose MaxAge exceeds 86400 is refused at change-set validation (the transform's generated AWS::Lambda::Url fails property validation and the stack does not create the URL), while the valid control is created and GetFunctionUrlConfig answers for it.
Emulator: the over-limit MaxAge is not refused, and the subsequent GetFunctionUrlConfig is answered 404 ResourceNotFoundException `The resource you requested does not exist.` — no function URL exists for the transformed function at all.
Why: a SAM client gets neither the modelled refusal nor a working URL; the deploy appears to succeed while the endpoint is absent.
Fix: the SAM transform's AWS::Serverless::Function FunctionUrlConfig expansion plus the generated AWS::Lambda::Url validation. Related open issue (different causes, does not carry this replay key): 20261201T231516Z-cloudformation-lambda-2-causes-the-sam-transform-never.md.
Traces: cloudformation__lambda.deploy-sam-function-url-cors-max-age-over-86400-rejected

## Evidence
All quotes are from the behavioral replay output.

Cause 1 — `botocore.exceptions.ClientError: An error occurred (ValidationError) when calling the CreateStack operation: Template format error: Unrecognized resource types: [AWS::Lambda::CapacityProvider]` (identical for all ten capacity-provider checks). Expected: the stack is accepted and reaches CREATE_COMPLETE.

Cause 2 — `AssertionError: the empty-header change set reads ('CREATE_COMPLETE', 'AVAILABLE'), expected ('FAILED', 'UNAVAILABLE')`; `AssertionError: 101 ExposeHeaders must fail validation, change set ended 'CREATE_COMPLETE'`; `AssertionError: a 1025-character AllowHeaders entry must fail validation; change set ended 'CREATE_COMPLETE' (None)`; `AssertionError: an empty AllowOrigins entry must fail validation; change set ended 'CREATE_COMPLETE' (None)`.

Cause 3 — `AssertionError: validation failures [], expected [('Url', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '/Resources/Url/Properties/Qualifier')]`; `AssertionError: validation errors: expected [('Url', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL', '/Resources/Url/Properties/TargetFunctionArn')], got []`; `AssertionError: an InvokeMode of 'STREAMED' left the change set 'CREATE_COMPLETE'/'AVAILABLE': None`.

Cause 4 — `AssertionError: logical ids that failed to create: 1, the stack itself expected`.

Cause 5 — `AssertionError: the stack ended 'ROLLBACK_COMPLETE', not CREATE_COMPLETE`.

Cause 6 — `AssertionError: FunctionUrl scheme/path/query are ('https', '/_aws/lambda-url/<url-id>/', ''), expected https, '/', ''` (the url-id shown is per-run; the path-style shape is the defect).

Cause 7 — `AssertionError: validation events [], expected [('Grant', '/Resources/Grant/Properties/ResourceArn', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL'), ('Grant', '/Resources/Grant/Properties/ResourceArn', 'PROPERTY_VALIDATION', 'FAILED', 'FAIL')]`.

Cause 8 — `AssertionError: validation errors [], expected [('Access', '/Resources/Access/Properties/Tags', 'Unsupported property [Tags]')]`.

Cause 9 — `AssertionError: the tag update must touch Worker and leave InvokeGrant alone; it touched ['InvokeGrant', 'Worker', 'WorkerRole', <stack-tag resource>]`.

Cause 10 — `botocore.errorfactory.ResourceNotFoundException: An error occurred (ResourceNotFoundException) when calling the GetFunctionUrlConfig operation: The resource you requested does not exist.`

## Steps to Reproduce
1. git_clone() and run_behavioral_suite().
2. Re-replay the 27 check ids listed in trace_ids (all under the `### cloudformation__lambda` heading).
3. Cause 1: CreateStack with a template whose only resource is AWS::Lambda::CapacityProvider — observe the 400 ValidationError `Template format error: Unrecognized resource types: [AWS::Lambda::CapacityProvider]` instead of a stack that reaches CREATE_COMPLETE.
4. Causes 2/3/4/7/8: CreateChangeSet (or UpdateStack) over a template whose AWS::Lambda::Url or AWS::Lambda::ResourcePolicy carries an out-of-constraint Cors member, an off-pattern Qualifier/TargetFunctionArn/ResourceArn, an InvokeMode outside {BUFFERED, RESPONSE_STREAM}, or an undeclared Tags property; then DescribeChangeSet and DescribeStackEvents — the change set is CREATE_COMPLETE/AVAILABLE with no PROPERTY_VALIDATION failure, where AWS answers FAILED/UNAVAILABLE naming the property path.
5. Cause 5: deploy an AWS::Lambda::Url, then UpdateStack changing only Qualifier — the stack reaches ROLLBACK_COMPLETE, not CREATE_COMPLETE/UPDATE_COMPLETE.
6. Cause 6: read the stack's Fn::GetAtt FunctionUrl output — the url-id is in the path (`/_aws/lambda-url/<url-id>/`) rather than the host.
7. Cause 9: UpdateStack changing only stack tags over a stack holding a function, its role and an AWS::Lambda::ResourcePolicy — the resource policy appears in the updated resource set.
8. Cause 10: deploy an AWS::Serverless::Function whose FunctionUrlConfig.Cors.MaxAge is 86401 — the template is accepted and GetFunctionUrlConfig for the function answers 404 ResourceNotFoundException.
