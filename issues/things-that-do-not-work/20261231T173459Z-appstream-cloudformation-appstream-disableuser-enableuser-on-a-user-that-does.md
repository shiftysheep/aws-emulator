Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appstream__cloudformation.deploy-appstream-user-and-stack-association-round-trip-then-child-and-stack-delete
Issue-Key: appstream__cloudformation.deploy-appstream-user-and-stack-association-round-trip-then-child-and-stack-delete|run#35|AssertionError|assert dead == want_dead, f"DisableUser on the deleted user {dead!r}, expected {want_dead!r}"
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.appstream#PhotonAdminProxyService com.amazonaws.cloudformation#CloudFormation
Issue-Commit: 9a9161d54a1899b22a6341a3be0ae31eaf734c63

# appstream: DisableUser/EnableUser on a user that does not exist answers a hand-written ResourceNotFoundException message instead of AppStream's Cognito-wrapped 'User does not exist.' text

> _Note: this issue was identified against the code base at commit `9a9161d54a1899b22a6341a3be0ae31eaf734c63`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DisableUser

## Description
Cause 1 of 1: AppStream's USERPOOL user-not-found refusal message is not AWS's wording.

AWS: AppStream 2.0's user-pool operations are fronted by Amazon Cognito, and a USERPOOL user that does not exist is refused with the modeled error ResourceNotFoundException (Smithy: DisableUser errors = [ResourceNotFoundException], errorKind client, httpError 404; DeleteUser carries the same single error) whose Message is AppStream's verbatim pass-through of the underlying Cognito failure. The recording shows that message as the fixed text `User does not exist. (Service: AWSCognitoIdentityProvider; Status Code: 400; Error Code: UserNotFoundException; Request ID: <request-id>; Proxy: null)` — every token of it is fixed except `<request-id>`, which is the per-call Cognito request id (the harness masks it, so it is not part of the requirement). The reference service name, the inner status code 400, the inner error code UserNotFoundException and the trailing `Proxy: null` are all fixed text of this error class, not values of one run.

Emulator: the same call is refused with the right code and the wrong message — `('ResourceNotFoundException', 'A user with that username does not exist.')`. None of AWS's fixed text is present: no `(Service: AWSCognitoIdentityProvider; ...)` suffix, no inner `Error Code: UserNotFoundException`, and the sentence itself differs.

Why: a client that keys off the refusal text — the common pattern for distinguishing an AppStream user-pool miss from other ResourceNotFoundExceptions, and for surfacing the Cognito error code to an operator — sees neither `User does not exist.` nor `UserNotFoundException`, so its branch never fires and the real cause is hidden behind a message that exists nowhere in AWS. Log and alarm patterns written against AWS text never match.

Fix: the DisableUser handler's not-found refusal in the AppStream service (and the shared user-pool not-found path that EnableUser and DeleteUser take) — it must emit AppStream's Cognito-wrapped message for this error class rather than a locally invented sentence.

Traces: appstream__cloudformation.deploy-appstream-user-and-stack-association-round-trip-then-child-and-stack-delete — the divergence is asserted after the CloudFormation stack that owns the AWS::AppStream::User is deleted and DescribeUsers no longer lists the user; every earlier step of that check (stack create, Ref/GetAtt Arn, DescribeUsers view, stack association add/drop, delete) passed, so only this refusal text is at issue.

## Evidence
AssertionError: DisableUser on the deleted user ('ResourceNotFoundException', 'A user with that username does not exist.'), expected ('ResourceNotFoundException', 'User does not exist. (Service: AWSCognitoIdentityProvider; Status Code: 400; Error Code: UserNotFoundException; Request ID: <id>; Proxy: null)')

Expected (AWS): code ResourceNotFoundException, message 'User does not exist. (Service: AWSCognitoIdentityProvider; Status Code: 400; Error Code: UserNotFoundException; Request ID: <request-id>; Proxy: null)' — all fixed text except the request id.
Actual (emulator): code ResourceNotFoundException, message 'A user with that username does not exist.'

## Steps to Reproduce
1. CreateStack with an AWS::AppStream::User (AuthenticationType USERPOOL, UserName '<name>@example.com') plus an AWS::AppStream::Stack and an AWS::AppStream::StackUserAssociation; wait for CREATE_COMPLETE.
2. DeleteStack and wait for DELETE_COMPLETE; poll appstream DescribeUsers(AuthenticationType='USERPOOL') until the user is no longer listed.
3. Call appstream DisableUser(UserName='<name>@example.com', AuthenticationType='USERPOOL').
4. Read the ClientError's Code and Message: the code is ResourceNotFoundException but the message is 'A user with that username does not exist.' instead of AWS's Cognito-wrapped 'User does not exist. (Service: AWSCognitoIdentityProvider; Status Code: 400; Error Code: UserNotFoundException; Request ID: <request-id>; Proxy: null)'.
