Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cognito-idp__ses.email-mfa-without-ses-sender-rejected
Issue-Key: cognito-idp__ses.email-mfa-without-ses-sender-rejected|run#12|AssertionError|assert got == _MFA_OFF_REFUSED, f"an email MFA template with MFA off was answered {got!r}"
Issue-Finder-Service: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService
Issue-Trace-Services: com.amazonaws.cognitoidentityprovider#AWSCognitoIdentityProviderService com.amazonaws.ses#SimpleEmailService
Issue-Commit: 8872dbba5e892ba25e33e667f45d30d0b4642bb7

# cognito-idp__ses: SetUserPoolMfaConfig checks the email-sender rule before the MFA-off rule, so a template sent with MfaConfiguration OFF is refused with the COGNITO_DEFAULT sender message

> _Note: this issue was identified against the code base at commit `8872dbba5e892ba25e33e667f45d30d0b4642bb7`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
SetUserPoolMfaConfig

## Description
Cause 1 of 1: the validation precedence inside SetUserPoolMfaConfig is inverted between two InvalidParameterException rules.
AWS: when a SetUserPoolMfaConfig request both turns MFA off and carries a factor configuration, the MFA-off rule decides the refusal FIRST, ahead of the email-sender rule — HTTP 400 InvalidParameterException "Invalid MFA configuration given, can't turn off MFA and configure an MFA together." (fixed text, no variable parts). The sender rule, HTTP 400 InvalidParameterException "Cannot set EmailMfaConfiguration when user pool EmailConfiguration contains an EmailSendingAccount of COGNITO_DEFAULT. Update the value of EmailSendingAccount." (also fixed text), applies only when MfaConfiguration is ON or OPTIONAL — the same request with MfaConfiguration='OPTIONAL' on that same pool is correctly refused with the sender message, which is why the ordering is the only thing that differs. Smithy: SetUserPoolMfaConfig errors include InvalidParameterException (errorKind client, httpError 400) and FeatureUnavailableInTierException (client, 403); input members MfaConfiguration -> UserPoolMfaType and EmailMfaConfiguration -> EmailMfaConfigType. The precedence itself is recorded behavior only.
Emulator: SetUserPoolMfaConfig(MfaConfiguration='OFF', EmailMfaConfiguration=<template>) on an ESSENTIALS pool whose EmailConfiguration.EmailSendingAccount is COGNITO_DEFAULT is refused InvalidParameterException with the COGNITO_DEFAULT sender message instead — the sender rule is evaluated before the MFA-off rule.
Why: the caller is told to change EmailSendingAccount when the actual defect in the request is that it turns MFA off while configuring a factor; following that guidance (pointing the pool at a verified SES identity) still leaves the request refused, so the error does not lead to a fixed request. A client keying on the message to decide which field to correct corrects the wrong one.
Fix: the ordering of the combination checks in SetUserPoolMfaConfig's validation — evaluate the MfaConfiguration=OFF-with-a-factor rule before the EmailMfaConfiguration/EmailSendingAccount rule. (The resolved issue 20261216T215422Z-cognito-idp-ses-the-pool-s-email-sender.md fixed the email-sender validations themselves; this is the residual ordering defect the same check now stops on. The call is refused where AWS also refuses, only with the wrong rule, so this is not a REOPENS.)
Traces: cognito-idp__ses.email-mfa-without-ses-sender-rejected.

## Evidence
AssertionError: an email MFA template with MFA off was answered ('InvalidParameterException', 'Cannot set EmailMfaConfiguration when user pool EmailConfiguration contains an EmailSendingAccount of COGNITO_DEFAULT. Update the value of EmailSendingAccount.'). Expected ('InvalidParameterException', "Invalid MFA configuration given, can't turn off MFA and configure an MFA together."). The two preceding calls in the same check pass: email MFA on a LITE pool is refused FeatureUnavailableInTierException 'The following feature is not available for the LITE pricing tier configured: Email MFA', and email MFA with MfaConfiguration='OPTIONAL' on the ESSENTIALS pool is refused with exactly the COGNITO_DEFAULT sender message — so only the MFA='OFF' request takes the wrong branch.

## Steps to Reproduce
1. CreateUserPool(UserPoolTier='ESSENTIALS', EmailConfiguration={'EmailSendingAccount': 'COGNITO_DEFAULT'}).
2. SetUserPoolMfaConfig(UserPoolId=<pool>, MfaConfiguration='OPTIONAL', EmailMfaConfiguration={'Message': 'Your sign-in code is {####}', 'Subject': 'Sign-in code'}) — refused with the COGNITO_DEFAULT sender message (correct).
3. SetUserPoolMfaConfig(UserPoolId=<pool>, MfaConfiguration='OFF', EmailMfaConfiguration={same template}) — the emulator repeats the sender message; AWS answers InvalidParameterException "Invalid MFA configuration given, can't turn off MFA and configure an MFA together."
4. GetUserPoolMfaConfig(UserPoolId=<pool>) still reads {'MfaConfiguration': 'OFF'} after all three refusals.
