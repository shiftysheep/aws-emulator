Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: emr__kms.create-studio-disabled-key-rejected-until-enabled emr__kms.create-studio-refuses-a-key-arn-naming-no-key emr__kms.update-studio-refuses-a-key-arn-naming-no-key emr__kms.update-studio-key-change-after-key-set-rejected emr__kms.update-studio-key-without-role-access-rejected
Issue-Key: emr__kms.create-studio-disabled-key-rejected-until-enabled|run#34|AssertionError|assert (code, value) == ("InvalidRequestException", f"{key_arn} is disabled." + _TAIL), (
Issue-Key: emr__kms.create-studio-refuses-a-key-arn-naming-no-key|run#30|AssertionError|assert accepted is None, f"CreateStudio accepted a key ARN naming no key: {accepted!r}"
Issue-Key: emr__kms.update-studio-refuses-a-key-arn-naming-no-key|run#35|AssertionError|assert updated is None, f"UpdateStudio accepted a key ARN naming no key: {updated!r}"
Issue-Key: emr__kms.update-studio-key-change-after-key-set-rejected|run#43|AssertionError|assert got == (
Issue-Key: emr__kms.update-studio-key-without-role-access-rejected|run#34|AssertionError|assert updated is None, f"UpdateStudio accepted a key its role cannot use: {updated!r}"
Issue-Finder-Service: com.amazonaws.kms#TrentService
Issue-Trace-Services: com.amazonaws.emr#ElasticMapReduce com.amazonaws.kms#TrentService
Issue-Commit: 2d0c943872ea4cce8d3b40123223c13aadc09a8a

# emr: CreateStudio and UpdateStudio never validate EncryptionKeyArn — disabled keys, unknown key ARNs, keys the service role cannot use and replacement of an immutable key are all accepted (4 causes)

> _Note: this issue was identified against the code base at commit `2d0c943872ea4cce8d3b40123223c13aadc09a8a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateStudio

## Description
EMR Studio's writers accept any EncryptionKeyArn string: none of the four refusals AWS gives is produced, and the studio is created or updated instead.

Cause 1 of 4: CreateStudio accepts a disabled key.
AWS: recorded behavior only — refused with HTTP 400 InvalidRequestException whose message is "<key arn> is disabled. (Service: AWSEditors; Status Code: 400; Error Code: InvalidRequestException; Request ID: <id>; Proxy: null)" — the key ARN comes from the request and the request id from the service, the rest is fixed — and the studio name does not appear in ListStudios.
Emulator: the call succeeds, answering StudioId 'es-0000000000002' with no error (harness reads code '' ).
Fix: the CreateStudio handler's EncryptionKeyArn validation.
Traces: emr__kms.create-studio-disabled-key-rejected-until-enabled

Cause 2 of 4: CreateStudio and UpdateStudio accept a well-formed key ARN naming no key.
AWS: recorded behavior only — both are refused with HTTP 400 InvalidRequestException and the message "Key '<key arn>' does not exist (Service: AWSEditors; Status Code: 400; Error Code: InvalidRequestException; Request ID: <id>; Proxy: null)"; CreateStudio leaves no studio in ListStudios and UpdateStudio leaves the studio's key unchanged.
Emulator: CreateStudio returns 200 with StudioId 'es-0000000000001' and a Url; UpdateStudio returns 200 with an empty body.
Fix: EncryptionKeyArn resolution in the CreateStudio and UpdateStudio handlers.
Traces: emr__kms.create-studio-refuses-a-key-arn-naming-no-key, emr__kms.update-studio-refuses-a-key-arn-naming-no-key

Cause 3 of 4: UpdateStudio replaces a key that is already set, although EncryptionKeyArn is immutable once set.
AWS: recorded behavior only — setting the first key on a keyless studio is accepted, but a second UpdateStudio naming a different key is refused with HTTP 400 InvalidRequestException and the message "'EncryptionKeyArn' is an immutable property. (Service: AWSEditors; Status Code: 400; Error Code: InvalidRequestException; Request ID: <id>; Proxy: null)", and DescribeStudio still reports the first key.
Emulator: the second update is accepted with an empty 200 (harness: ('', '')).
Fix: the UpdateStudio handler's immutability check on EncryptionKeyArn.
Traces: emr__kms.update-studio-key-change-after-key-set-rejected

Cause 4 of 4: UpdateStudio accepts a key the studio's service role cannot use.
AWS: recorded behavior only — refused with HTTP 400 InvalidRequestException and the message "'ServiceRole' does not have permission to access the 'S3 Location' or associated KMS key(s). Review the policies for the service role and the resource policies for the S3 location and KMS key(s) to ensure that permission is granted. (Service: AWSEditors; Status Code: 400; Error Code: InvalidRequestException; Request ID: <id>; Proxy: null)" — fixed text apart from the request id — and the studio keeps its previous key.
Emulator: HTTP 200 with an empty body; the studio is re-pointed at the unusable key.
Fix: the UpdateStudio handler's role/key authorization check.
Traces: emr__kms.update-studio-key-without-role-access-rejected

## Evidence
Cause 1 expected ('InvalidRequestException', '<key arn> is disabled. (Service: AWSEditors; Status Code: 400; Error Code: InvalidRequestException; Request ID: <id>; Proxy: null)'); actual ('', 'es-0000000000002') i.e. a created studio.
Cause 2 expected ('InvalidRequestException', "Key '<arn>' does not exist (Service: AWSEditors; ...)"); actual CreateStudio 200 {'StudioId': 'es-0000000000001', 'Url': 'https://es-0000000000001.emrstudio-prod.us-west-2.amazonaws.com'} and UpdateStudio 200 {}.
Cause 3 expected ('InvalidRequestException', "'EncryptionKeyArn' is an immutable property. (Service: AWSEditors; ...)"); actual ('', '').
Cause 4 expected ('InvalidRequestException', "'ServiceRole' does not have permission to access the 'S3 Location' or associated KMS key(s). ... (Service: AWSEditors; ...)"); actual 200 with an empty body.

## Steps to Reproduce
1. kms:CreateKey (and DisableKey for cause 1); create the EMR Studio service role, VPC/subnets and an S3 default location.
2. emr:CreateStudio with EncryptionKeyArn = the disabled key -> accepted (expected InvalidRequestException '<arn> is disabled.').
3. emr:CreateStudio / emr:UpdateStudio with EncryptionKeyArn = arn:aws:kms:<region>:<account>:key/<random uuid> -> accepted (expected "Key '<arn>' does not exist").
4. Create a keyless studio, UpdateStudio with a first key (accepted), then UpdateStudio with a second key -> accepted (expected the immutable-property refusal).
5. UpdateStudio with a key whose policy/role grants no access -> accepted (expected the 'ServiceRole' does-not-have-permission refusal).
