Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__kms__lambda.admin-password-email-mfa-wrong-code-rejected-sender-code-signs-in
Issue-Key: cognito-identity-provider|CreateUserPool|InvalidEmailRoleAccessPolicyException
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.kms#TrentService com.amazonaws.lambda#AWSGirApiService
Issue-Commit: 5c1087c104ec6624f1eaaa081faa6ea0782094ae

# cognito-idp__kms__lambda: CreateUserPool refuses a DEVELOPER email sender whose SourceArn names a verified SES domain identity

> _Note: this issue was identified against the code base at commit `5c1087c104ec6624f1eaaa081faa6ea0782094ae`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateUserPool

## Description
Cause 1 of 1: a legal DEVELOPER email configuration is refused as an identity-policy failure.
AWS: a pool may send from any address of a verified SES DOMAIN identity when EmailConfiguration.SourceArn names that domain identity and From is an address in it — CreateUserPool with {'EmailSendingAccount': 'DEVELOPER', 'SourceArn': 'arn:<partition>:ses:<region>:<account>:identity/<domain>', 'From': '<local>@<domain>'} succeeds and the pool reads back that configuration. InvalidEmailRoleAccessPolicyException (Smithy: CreateUserPool/UpdateUserPool error InvalidEmailRoleAccessPolicyException, httpError 400) is for an identity whose policy does not authorize Cognito.
Emulator: the call is refused with InvalidEmailRoleAccessPolicyException 'Cognito is not allowed to use your email identity' even though the identity is verified and authorized for Cognito. The quoted message is the fixed text of that error class — the defect is that the class is raised at all.
Why: no pool with a developer SES sender on a domain identity can be created, so every downstream flow that depends on a real email sender (here, email-MFA delivery through a CustomEmailSender trigger) is unreachable; the caller is also told its SES identity policy is wrong when it is not.
Fix: the CreateUserPool/UpdateUserPool EmailConfiguration validation — accept a SourceArn naming a verified domain identity (and a From address inside that domain) and reserve InvalidEmailRoleAccessPolicyException for identities whose policy really does not allow Cognito.
Traces: cognito-idp__kms__lambda.admin-password-email-mfa-wrong-code-rejected-sender-code-signs-in.

## Evidence
botocore.errorfactory.InvalidEmailRoleAccessPolicyException: An error occurred (InvalidEmailRoleAccessPolicyException) when calling the CreateUserPool operation: Cognito is not allowed to use your email identity — raised for CreateUserPool(UserPoolTier='ESSENTIALS', EmailConfiguration={'EmailSendingAccount': 'DEVELOPER', 'SourceArn': 'arn:aws:ses:<region>:<account>:identity/<verified domain>', 'From': 'mfa-from-<id>@<verified domain>'}, LambdaConfig={'CustomEmailSender': {...}, 'KMSKeyID': ...}).

## Steps to Reproduce
1. Verify a domain identity in SES and authorize Cognito on it. 2. Call CreateUserPool with EmailConfiguration={'EmailSendingAccount':'DEVELOPER','SourceArn':'arn:aws:ses:<region>:<account>:identity/<domain>','From':'<anything>@<domain>'} plus a CustomEmailSender LambdaConfig and KMS key. 3. Observe InvalidEmailRoleAccessPolicyException instead of a created pool.
