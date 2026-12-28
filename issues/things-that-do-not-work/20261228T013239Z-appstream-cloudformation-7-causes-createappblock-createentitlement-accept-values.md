Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appstream__cloudformation.deploy-appstream-appblock-setup-script-timeout-over-maximum-rejected appstream__cloudformation.deploy-appstream-appblock-source-object-not-granted-to-appstream-rejected appstream__cloudformation.deploy-appstream-entitlement-second-attribute-rejected appstream__cloudformation.deploy-appstream-application-entitlement-association-round-trip-child-drop-and-stack-delete appstream__cloudformation.deploy-appstream-application-round-trip-attribute-delete-and-stack-delete appstream__cloudformation.deploy-appstream-application-missing-app-block-rejected appstream__cloudformation.deploy-appstream-directoryconfig-round-trip-ou-update-in-place-and-delete appstream__cloudformation.deploy-appstream-user-and-stack-association-round-trip-then-child-and-stack-delete
Issue-Key: appstream__cloudformation.deploy-appstream-appblock-setup-script-timeout-over-maximum-rejected|run#19|AssertionError|assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
Issue-Key: appstream__cloudformation.deploy-appstream-appblock-source-object-not-granted-to-appstream-rejected|run#19|AssertionError|assert status == "ROLLBACK_COMPLETE", f"rejected stack ended {status!r}"
Issue-Key: appstream__cloudformation.deploy-appstream-entitlement-second-attribute-rejected|run#16|AssertionError|assert status == "ROLLBACK_COMPLETE", f"two-attribute stack ended {status!r}"
Issue-Key: appstream__cloudformation.deploy-appstream-application-entitlement-association-round-trip-child-drop-and-stack-delete|run#41|AssertionError|assert got == want_gone, f"DescribeApplications by the deleted Arn refused {(code, msg)!r}"
Issue-Key: appstream__cloudformation.deploy-appstream-application-round-trip-attribute-delete-and-stack-delete|run#45|AssertionError|assert (code, masked(msg, ctx.account, app)) == want_gone, (
Issue-Key: appstream__cloudformation.deploy-appstream-application-missing-app-block-rejected|run#21|AssertionError|assert got == want, f"handler reason {got!r}, expected {want!r}"
Issue-Key: appstream__cloudformation.deploy-appstream-directoryconfig-round-trip-ou-update-in-place-and-delete|run#18|AssertionError|assert got == want, f"DirectoryConfig reads {got!r}, expected {want!r} (no password echoed)"
Issue-Key: appstream__cloudformation.deploy-appstream-user-and-stack-association-round-trip-then-child-and-stack-delete|run#16|AssertionError|assert out["UserArn"] == own[0]["Arn"], "GetAtt Arn differs from the DescribeUsers Arn"
Issue-Finder-Service: com.amazonaws.appstream#PhotonAdminProxyService
Issue-Trace-Services: com.amazonaws.appstream#PhotonAdminProxyService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 40ce16e6bdceaaf3cd662166a65009bb8355a644

# appstream__cloudformation: 7 causes — CreateAppBlock/CreateEntitlement accept values AppStream refuses (stacks reach CREATE_COMPLETE instead of ROLLBACK_COMPLETE), DescribeApplications' not-found message names the application instead of the ARN asked for, DescribeDirectoryConfigs echoes ServiceAccountCredentials.AccountPassword, the resource-handler failure reason drops its SDK suffix, and AWS::AppStream::User's GetAtt Arn differs from DescribeUsers' Arn

> _Note: this issue was identified against the code base at commit `40ce16e6bdceaaf3cd662166a65009bb8355a644`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateAppBlock

## Description
Seven independent root causes found while replaying the appstream__cloudformation behavioral checks. All are in the emulator's AppStream control plane except Cause 5, which is in CloudFormation's resource-handler failure reporting. Values below (names, ids, buckets, accounts) are per-run; only the fixed text, the status, the error code and the rule are requirements.

=== Cause 1 of 7: CreateAppBlock does not enforce the SetupScriptDetails.TimeoutInSeconds maximum ===
AWS: Smithy (com.amazonaws.appstream) models ScriptDetails.TimeoutInSeconds as a required Integer with NO @range, so the bound is recorded behavior only: AppStream refuses a setup-script timeout above 60 s with HTTP 400 and the message "The value for TimeoutInSeconds (<value>) must be between 1 and 60." — fixed text "The value for TimeoutInSeconds (" / ") must be between 1 and 60.", with <value> taken verbatim from the request. Deployed through CloudFormation, the AWS::AppStream::AppBlock handler surfaces that 400 as CREATE_FAILED with HandlerErrorCode InvalidRequest and the stack settles ROLLBACK_COMPLETE; 60 s is accepted.
Emulator: CreateAppBlock accepts TimeoutInSeconds=61, the app block is created, and the stack settles 'CREATE_COMPLETE' (assertion: "rejected stack ended 'CREATE_COMPLETE'"). No validation error at all.
Why: a client that relies on AppStream to reject an out-of-range setup-script timeout gets a stack that deploys green here and fails on real AWS; negative-path and rollback logic is never exercised, and an app block that AWS would never hold exists in state.
Fix: CreateAppBlock's input validation in the appstream service handler (the ScriptDetails validation shared with PostSetupScriptDetails), returning the 400 refusal before any state is written.
Traces: appstream__cloudformation.deploy-appstream-appblock-setup-script-timeout-over-maximum-rejected

=== Cause 2 of 7: CreateAppBlock does not verify the AppStream service principal can read the source S3 object ===
AWS: recorded behavior only (no modeled constraint). AppStream reads SourceS3Location at create time and refuses an object its service principal has no s3:GetObject grant for, with HTTP 400 and the message "Your AWS account does not own the S3 object '<key>' in bucket '<bucket>', or the WorkSpaces Applications service does not have s3:GetObject permission to access this object. For more details, please refer https://docs.aws.amazon.com/appstream2/latest/developerguide/store-s3-bucket.html" — everything outside <key> and <bucket> is fixed text; <key> and <bucket> come from the request's SourceS3Location. Through CloudFormation the AppBlock resource ends CREATE_FAILED with HandlerErrorCode InvalidRequest and the stack ends ROLLBACK_COMPLETE. The same template whose bucket policy grants the prefix holding the objects deploys.
Emulator: the app block whose bucket policy grants appstream.amazonaws.com only an unrelated prefix ('other/*', while the objects live under 'pkg/') is created and the stack settles 'CREATE_COMPLETE' (assertion: "rejected stack ended 'CREATE_COMPLETE'"). The source object's readability is never checked.
Why: a template with a mis-scoped bucket policy deploys clean against the emulator and then fails at CREATE on AWS — exactly the misconfiguration this check exists to catch — so packaging/grant mistakes are invisible until production.
Fix: CreateAppBlock's handler in the appstream service: before persisting the app block, resolve SourceS3Location (and the setup-script location) against S3's bucket policy for the appstream.amazonaws.com principal and refuse with the 400 above when the grant is absent.
Traces: appstream__cloudformation.deploy-appstream-appblock-source-object-not-granted-to-appstream-rejected

=== Cause 3 of 7: CreateEntitlement accepts more than one attribute ===
AWS: Smithy models CreateEntitlement.Attributes as a required EntitlementAttributeList with @length min 1; the maximum of one is recorded behavior only — AppStream refuses a second attribute with HTTP 400 and the message "Entitlement attributes size must be 1." (entirely fixed text). Through CloudFormation the AWS::AppStream::Entitlement resource ends CREATE_FAILED with HandlerErrorCode InvalidRequest and the stack ends ROLLBACK_COMPLETE, leaving no entitlement on the parent stack; the same template with one attribute deploys.
Emulator: the two-attribute entitlement is created and the stack settles 'CREATE_COMPLETE' (assertion: "two-attribute stack ended 'CREATE_COMPLETE'").
Why: clients see an entitlement that cannot exist on AWS, and the refusal path (plus the guarantee that the parent stack still lists only the valid entitlement) is never reproduced.
Fix: CreateEntitlement's input validation in the appstream service handler (same rule applies to UpdateEntitlement).
Traces: appstream__cloudformation.deploy-appstream-entitlement-second-attribute-rejected

=== Cause 4 of 7: DescribeApplications' ResourceNotFoundException message names the bare application name instead of the ARN that was asked for ===
AWS: Smithy: DescribeApplications takes Arns (ArnList) and declares ResourceNotFoundException with httpError 404. When an ARN in Arns resolves to nothing, the message echoes the identifier AS SUPPLIED — the full ARN: "The application arn:<partition>:appstream:<region>:<account>:application/<name> for account <account> does not exist." Fixed text is "The application " / " for account " / " does not exist."; the ARN is copied from the request and the account from the caller's credentials. (The name-keyed form "The application <name> for account <account> does not exist." is what UpdateApplication(Name=...) returns, because that request supplies a name.)
Emulator: DescribeApplications(Arns=[<arn>]) on a deleted application answers ResourceNotFoundException with 'The application sim2real-asent-app-3bf63dff5bbb for account 000000000000 does not exist.' — the ARN is reduced to its resource name before being interpolated, so the message does not name what the caller asked about.
Why: callers and operators match or log the identifier in the message; echoing a name where AWS echoes an ARN breaks message-based assertions and makes multi-ARN batch lookups ambiguous about which ARN was missing.
Fix: DescribeApplications' not-found path in the appstream service handler — interpolate the request's ARN string, not the parsed resource name.
Traces: appstream__cloudformation.deploy-appstream-application-entitlement-association-round-trip-child-drop-and-stack-delete, appstream__cloudformation.deploy-appstream-application-round-trip-attribute-delete-and-stack-delete

=== Cause 5 of 7: CloudFormation's resource-handler failure reason omits the AWS SDK exception suffix ===
AWS: a registry-handler failure is recorded in DescribeStackEvents as ResourceStatusReason of the form: Resource handler returned message: "<service message> (Service: <Service>, Status Code: <code>, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <uuid>, HandlerErrorCode: <code>). The " (Service: ..., Status Code: ..., Request ID: ...) (SDK Attempt Count: ...)" tail is fixed structure the handler always appends; Service, Status Code, Request ID and the count are values from the failed call (recorded behavior only — not modeled).
Emulator: the reason carries the bare service message with no tail. For the missing-app-block case the emulator produced message 'The App block arn:aws:appstream:us-west-2:<account>:app-block/<name> for account <account> does not exist.' where AWS produces 'The App block arn:aws:appstream:us-west-2:<account>:app-block/<name> for account <account> does not exist. (Service: AppStream, Status Code: 404, Request ID: <id>) (SDK Attempt Count: <n>)'. HandlerErrorCode (NotFound) and the outer wrapper are correct; only the suffix is missing.
Why: the status code and originating service are the only machine-readable classification of a handler failure in the event stream; tooling that parses the reason to recover the HTTP status (404 vs 400) or the service cannot do so, and event text never matches AWS.
Fix: CloudFormation's resource-handler error-to-ResourceStatusReason formatting (where the handler's service exception is rendered into the event reason) — append the (Service, Status Code, Request ID) and (SDK Attempt Count) segments from the underlying call.
Traces: appstream__cloudformation.deploy-appstream-application-missing-app-block-rejected

=== Cause 6 of 7: DescribeDirectoryConfigs echoes ServiceAccountCredentials.AccountPassword ===
AWS: Smithy marks ServiceAccountCredentials.AccountPassword @sensitive and required on input; DirectoryConfig.ServiceAccountCredentials as READ BACK by DescribeDirectoryConfigs carries only AccountName — AWS never returns the password member at all, not even a masked value.
Emulator: DescribeDirectoryConfigs returns {'AccountName': 'EXAMPLECORP\\appstream-joiner', 'AccountPassword': '<the stored password>'} (the harness shows it as '[REDACTED:aws-secret]' because a secret was present to redact), both after create and after an OU-only update. Expected {'AccountName': 'EXAMPLECORP\\appstream-joiner'} with no password member.
Why: the response shape differs from AWS (an extra member clients never expect), and the emulator returns a credential AWS deliberately withholds — anything logging or diffing DescribeDirectoryConfigs output now carries a domain-join password, and a NoEcho CloudFormation parameter is defeated on the read side.
Fix: the appstream DescribeDirectoryConfigs serializer / the DirectoryConfig projection out of state — omit AccountPassword from every read path (CreateDirectoryConfig and UpdateDirectoryConfig responses included).
Traces: appstream__cloudformation.deploy-appstream-directoryconfig-round-trip-ou-update-in-place-and-delete

=== Cause 7 of 7: AWS::AppStream::User's Fn::GetAtt Arn does not equal the Arn DescribeUsers reports ===
AWS: one user has one ARN. The Arn attribute CloudFormation exposes for AWS::AppStream::User is the same string DescribeUsers(AuthenticationType=USERPOOL) returns for that user, of the form arn:<partition>:appstream:<region>:<account>:user/userpool/<uuid> (Smithy: User.Arn, pattern ^arn:aws(-cn|-iso-b|-iso|-us-gov)?:...). Ref is "<UserName>|<AuthenticationType>".
Emulator: for a user created by the stack, stack output Fn::GetAtt [PoolUser, Arn] and DescribeUsers' Arn for the same user disagree (assertion: "GetAtt Arn differs from the DescribeUsers Arn"); Ref and the user's scalar attributes (FirstName/LastName/AuthenticationType/Enabled) are correct, so only the ARN the handler publishes diverges from the one the service stores.
Why: templates pass that GetAtt into policies, tags and downstream resources; an ARN that no AppStream read returns cannot be resolved back to the user, and cross-referencing CloudFormation outputs against DescribeUsers fails.
Fix: the AWS::AppStream::User resource handler's Arn attribute (it must return the ARN the appstream CreateUser/DescribeUsers state holds — the user/userpool/<uuid> form — rather than deriving its own).
Traces: appstream__cloudformation.deploy-appstream-user-and-stack-association-round-trip-then-child-and-stack-delete

Note: open issue 20261228T004619Z-appstream-describedirectoryconfigs-resourcenotfoundexception-message-uses-the-generic-for... concerns DescribeDirectoryConfigs' NOT-FOUND message and does not cover Cause 6 (the password echoed on a successful read).

## Evidence
Suite: 53/61 passed; appstream__cloudformation 8/16 (8 failed). Per-cause expected vs actual:

Cause 1 — expected stack status ROLLBACK_COMPLETE with CREATE_FAILED reason: Resource handler returned message: "The value for TimeoutInSeconds (61) must be between 1 and 60. (Service: AppStream, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)" (RequestToken: <token>, HandlerErrorCode: InvalidRequest). Actual: AssertionError: rejected stack ended 'CREATE_COMPLETE' (check line 323). The 60 s control stack deploys in both.

Cause 2 — expected ROLLBACK_COMPLETE with handler message "Your AWS account does not own the S3 object 'pkg/disk.vhdx' in bucket '<bucket>', or the WorkSpaces Applications service does not have s3:GetObject permission to access this object. For more details, please refer https://docs.aws.amazon.com/appstream2/latest/developerguide/store-s3-bucket.html (Service: AppStream, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)", HandlerErrorCode InvalidRequest. Actual: AssertionError: rejected stack ended 'CREATE_COMPLETE' (check line 326).

Cause 3 — expected ROLLBACK_COMPLETE with handler message "Entitlement attributes size must be 1. (Service: AppStream, Status Code: 400, Request ID: <id>) (SDK Attempt Count: <n>)", HandlerErrorCode InvalidRequest. Actual: AssertionError: two-attribute stack ended 'CREATE_COMPLETE' (check line 255).

Cause 4 — expected ('ResourceNotFoundException', 'The application arn:aws:appstream:<region>:<account>:application/<app> for account <account> does not exist.'). Actual: ('ResourceNotFoundException', 'The application sim2real-asent-app-3bf63dff5bbb for account 000000000000 does not exist.') and ('ResourceNotFoundException', 'The application sim2real-asapp-app-fe38b69bc6a5 for account 000000000000 does not exist.') — code and status are right, the interpolated identifier is the name, not the requested ARN.

Cause 5 — expected handler reason ('The App block arn:aws:appstream:us-west-2:<account>:app-block/<name> for account <account> does not exist. (Service: AppStream, Status Code: 404, Request ID: <id>) (SDK Attempt Count: <n>)', 'NotFound'). Actual: ('The App block arn:aws:appstream:us-west-2:<account>:app-block/<name> for account <account> does not exist.', 'NotFound') — the whole " (Service: ..., Status Code: ..., Request ID: ...) (SDK Attempt Count: ...)" suffix is absent.

Cause 6 — expected DescribeDirectoryConfigs read ('<directory>.example.com', ['OU=Streaming,DC=corp,DC=example,DC=com'], {'AccountName': 'EXAMPLECORP\\appstream-joiner'}). Actual: ('<directory>.example.com', ['OU=Streaming,DC=corp,DC=example,DC=com'], {'AccountName': 'EXAMPLECORP\\appstream-joiner', 'AccountPassword': '[REDACTED:aws-secret]'}) — AccountPassword present where AWS omits the member.

Cause 7 — expected stack output Fn::GetAtt [PoolUser, Arn] == DescribeUsers(...)[0]['Arn'] (both arn:<partition>:appstream:<region>:<account>:user/userpool/<uuid>). Actual: AssertionError: GetAtt Arn differs from the DescribeUsers Arn (check line 227); Ref '<user>|USERPOOL' and the user attributes were correct.

## Steps to Reproduce
Boot the emulator and replay the appstream__cloudformation behavioral checks listed in trace_ids. Per cause:
1. CreateStack with an AWS::AppStream::AppBlock whose SetupScriptDetails.TimeoutInSeconds is 61 (one over the maximum) and poll DescribeStacks: the stack reaches CREATE_COMPLETE instead of ROLLBACK_COMPLETE. Repeat with 60 for the positive control.
2. CreateStack with an AWS::S3::BucketPolicy granting appstream.amazonaws.com s3:GetObject on <bucket>/other/* plus an AWS::AppStream::AppBlock whose SourceS3Location is <bucket>/pkg/disk.vhdx: the stack reaches CREATE_COMPLETE instead of failing the AppBlock resource.
3. CreateStack with an AWS::AppStream::Entitlement carrying two Attributes entries on an existing AppStream stack: it reaches CREATE_COMPLETE instead of ROLLBACK_COMPLETE.
4. Deploy an AWS::AppStream::Application, delete the stack, then call DescribeApplications(Arns=[<the application ARN>]) and read Error.Message: it names the bare application name instead of the ARN passed.
5. Deploy an AWS::AppStream::Application whose AppBlockArn does not exist, then read the CREATE_FAILED row's ResourceStatusReason from DescribeStackEvents: the quoted handler message has no (Service/Status Code/Request ID) or (SDK Attempt Count) suffix.
6. Deploy an AWS::AppStream::DirectoryConfig with ServiceAccountCredentials (AccountPassword from a NoEcho parameter), then call DescribeDirectoryConfigs(DirectoryNames=[<directory>]) and inspect DirectoryConfigs[0].ServiceAccountCredentials: AccountPassword is present.
7. Deploy an AWS::AppStream::User (AuthenticationType USERPOOL) with an Output of Fn::GetAtt [User, Arn], then compare that output to DescribeUsers(AuthenticationType='USERPOOL') Arn for the same UserName: they differ.
