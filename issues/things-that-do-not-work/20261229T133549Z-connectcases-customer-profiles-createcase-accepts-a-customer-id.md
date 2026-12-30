Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: connectcases__customer-profiles.case-naming-deleted-customer-profile-rejected
Issue-Key: connectcases__customer-profiles.case-naming-deleted-customer-profile-rejected|run#36|AssertionError|assert refusal is not None, "CreateCase kept accepting a customer_id whose profile was deleted"
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.connectcases#AmazonConnectCases com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 8401ce031e60b4b812f646b5143698282e148bf0

# connectcases__customer-profiles: CreateCase accepts a customer_id whose Customer Profiles profile has been deleted instead of refusing it with ValidationException

> _Note: this issue was identified against the code base at commit `8401ce031e60b4b812f646b5143698282e148bf0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateCase

## Description
Cause 1 of 1: CreateCase never resolves its customer_id field against Customer Profiles, so a case can be created naming a profile that no longer exists.
AWS: Smithy: connectcases CreateCase (POST /domains/{domainId}/cases) takes a `customerId`/`customer_id` field targeting CustomerProfileArn and models ValidationException, errorKind client, httpError 400. Cases resolves that ARN in Customer Profiles when the case is written: once the referenced profile is deleted there, CreateCase naming it is refused with HTTP 400, error code `ValidationException` and the message "No customer profile found for customer_id value." — that message is entirely fixed text (it embeds neither the ARN nor the field value), and the refused case is written nowhere, so SearchCases never returns its title. A case created while the profile still existed keeps the ARN it was created with, and a case naming a still-live profile is still accepted.
Emulator: every CreateCase naming the deleted profile's ARN is accepted (the check retries 8 times over a 60 s window and never sees a refusal), so the field is stored unvalidated and cases accumulate for profiles that do not exist.
Why: a client relying on Cases to reject a dangling customer link gets a 200 and a case whose customer_id resolves to nothing; the dangling reference is only discovered later by readers, and negative-path handling for a deleted profile can never be exercised.
Fix: the CreateCase handler's validation — parse the customer_id field value as a Customer Profiles profile ARN, resolve the domain/profile in Customer Profiles state, and refuse with ValidationException (400, "No customer profile found for customer_id value.") without writing the case when it does not resolve.
Traces: connectcases__customer-profiles.case-naming-deleted-customer-profile-rejected.

## Evidence
Expected: after customer-profiles.delete_profile(DomainName=<pdomain>, ProfileId=<gone_id>), cases.create_case(domainId=<d>, templateId=<t>, fields=[{'id':'title',...},{'id':'customer_id','value':{'stringValue':'arn:<partition>:profile:<region>:<account>:domains/<pdomain>/profiles/<gone_id>'}}]) is refused with Error.Code == 'ValidationException' and Error.Message == 'No customer profile found for customer_id value.', and SearchCases never lists that title. Actual: `AssertionError: CreateCase kept accepting a customer_id whose profile was deleted` — no ClientError was raised across 8 attempts. (The ARN and profile ids shown are per-run values; the requirement is the resolution, the 400 status, the ValidationException code and the fixed message text.)

## Steps to Reproduce
1. customer-profiles.create_domain(DomainName=<pdomain>, DefaultExpirationDays=1); create_profile(...) twice, keeping gone_id and live_id.
2. connectcases.create_domain(name=<unique>), wait for get_domain domainStatus == 'Active', then create_template(domainId=<d>, name=<unique>, status='Active').
3. create_case naming customer_id = 'arn:<partition>:profile:<region>:<account>:domains/<pdomain>/profiles/<gone_id>' — accepted (correct, the profile is live).
4. customer-profiles.delete_profile(DomainName=<pdomain>, ProfileId=<gone_id>).
5. create_case again with the same customer_id ARN: the emulator accepts it with HTTP 200; AWS refuses with 400 ValidationException 'No customer profile found for customer_id value.' and writes no case.
