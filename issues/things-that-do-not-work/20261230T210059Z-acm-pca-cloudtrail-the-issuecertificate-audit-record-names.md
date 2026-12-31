Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: acm-pca__cloudtrail.issue-certificate-denied-by-identity-policy-audited-under-the-caller
Issue-Key: acm-pca__cloudtrail.issue-certificate-denied-by-identity-policy-audited-under-the-caller|run#18|AssertionError|assert who == {"type": "IAMUser", "arn": user_arn, "userName": user,
Issue-Finder-Service: com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Trace-Services: com.amazonaws.acmpca#ACMPrivateCA com.amazonaws.cloudtrail#CloudTrail_20131101
Issue-Commit: 14b99ed21c875a714452f034cf9e239fba030140

# acm-pca__cloudtrail: the IssueCertificate audit record names the ambient IAM user, not the IAM user whose access key signed the refused call

> _Note: this issue was identified against the code base at commit `14b99ed21c875a714452f034cf9e239fba030140`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
IssueCertificate

## Description
ONE net-new root cause (Cause 1 of 1), grounded in the single failing check below. The replay report marked this check neither ALREADY FILED nor OWNED. The open issue 20261031T171713Z-cloudtrail-audit-records-are-attributed-to-the-ambient.md describes the same shared recorder in its Cause 1 but does not carry this check's replay key, so it is named here only so a fixer can see the neighbourhood; it does not cover this check.

Cause 1 of 1: the userIdentity of an acm-pca management event names the account's single ambient IAM user instead of the IAM user that made the call.

AWS: CloudTrail records a call signed with an IAM user's long-term access key with userIdentity.type = "IAMUser", userIdentity.userName = the name of THAT IAM user, userIdentity.arn = arn:aws:iam::<account-id>:user/<that user name>, and userIdentity.accessKeyId = the AKIA key the request was signed with — this holds for a refused call exactly as for an admitted one, so a denial is auditable against the principal that was denied. The Smithy model carries the identity only indirectly (Smithy: com.amazonaws.cloudtrail#Event$CloudTrailEvent, "A JSON string that contains a representation of the event returned", and Event$Username, "A user name or role name of the requester that called the API in the event returned"), so the member contents are documented-behaviour requirements rather than model constraints. The fixed text is the member names and the ARN template arn:aws:iam::<account-id>:user/<user-name>; the variable parts — user name, account id, access key id — come from the credential the request was signed with and from IAM state.

Emulator: for ANY long-term (non-ASIA) access key the record is attributed to the one ambient IAM user: services/common/src/management_events.rs recorded_caller() sets user_name to AMBIENT_USER_NAME unconditionally for that key class (and the userIdentity assembly derives the ARN/principalId from the same ambient principal). type ("IAMUser") and accessKeyId ARE recorded correctly, so only the principal the key belongs to is wrong. A check that creates its own IAM user, signs acm-pca:IssueCertificate with that user's key, is refused AccessDeniedException, and then looks the AccessDenied record up by EventName reads back a userName that is not the user it created.

Why: a client doing exactly what CloudTrail exists for — proving WHICH principal was denied an action, filtering event history by the Username lookup attribute, or telling two callers' activity apart — sees every call in the account collapsed onto one identity. Least-privilege review, denial triage and per-principal alerting cannot be exercised at all, and the denial is mis-attributed to a user that did not make the call.

Fix: the shared recorder's caller resolution — recorded_caller() and the userIdentity assembly in services/common/src/management_events.rs, which services/service-com-amazonaws-acmpca-acmprivateca serves its audited operations through (service_common::audited_operation) — must resolve the request's SigV4 access key id to the principal that owns it in IAM state instead of assuming the ambient principal.

Traces: acm-pca__cloudtrail.issue-certificate-denied-by-identity-policy-audited-under-the-caller

## Evidence
Check acm-pca__cloudtrail.issue-certificate-denied-by-identity-policy-audited-under-the-caller (mismatch):
  expected: json.loads(Events[*].CloudTrailEvent).userIdentity == {"type": "IAMUser", "arn": "arn:aws:iam::<account-id>:user/<the IAM user this check created>", "userName": "<the IAM user this check created>", "accessKeyId": "<the AKIA key that user's call was signed with>"} for the AccessDenied IssueCertificate record, and the same for the granted twin's ResourceNotFoundException record
  actual:   AssertionError: the AccessDenied event names a caller of type 'IAMUser', user name match False, key match True
            (check_acm_pca__cloudtrail_issue_certificate_denied_by_identity_policy_audited_under_the_caller.py line 193)
            i.e. type and accessKeyId are right; the recorded userName is not the IAM user that signed the call.
  source:   services/common/src/management_events.rs:147-161 — recorded_caller(): user_name = (principal_type == PRINCIPAL_TYPE_IAM_USER).then(|| AMBIENT_USER_NAME.to_string()), with AMBIENT_USER_NAME declared at :110-119 as the one IAM user a long-term key speaks for.

Everything up to the identity assertion matched: eventSource "acm-pca.amazonaws.com", eventName "IssueCertificate", readOnly false, errorCode "AccessDenied"/"ResourceNotFoundException", errorMessage and awsRegion were all as recorded against real AWS, so the defect is confined to the userIdentity principal.

## Steps to Reproduce
1. iam:CreateUser a fresh user, iam:CreateAccessKey for it (no inline policy), and build an acm-pca client with that key pair.
2. Call acm-pca:IssueCertificate with that client against a certificate-authority ARN of the account; it is refused AccessDeniedException. Note ResponseMetadata.RequestId.
3. Call cloudtrail:LookupEvents with LookupAttributes=[{AttributeKey: EventName, AttributeValue: IssueCertificate}] and StartTime a couple of minutes back, paging to exhaustion, and json.loads the CloudTrailEvent whose requestID is that id.
4. Read userIdentity. Observe userName (and the ARN derived from it) names the emulator's single ambient IAM user rather than the user created in step 1, while type == "IAMUser" and accessKeyId == the key from step 1.
5. Repeat with a second user that IS granted acm-pca:IssueCertificate on that CA (its call is refused ResourceNotFoundException "Could not find specified CA"): its record carries the same ambient user name, so the two principals are indistinguishable in event history.
