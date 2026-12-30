Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: cloudformation.generated-template-keeps-the-resources-and-delete-policies-it-was-created-with cloudformation.generated-template-snapshot-deletion-policy-rejected cloudformation.hook-configuration-over-size-limit-rejected cloudformation.set-type-configuration-hook-invocation-status-outside-enum-rejected cloudformation.list-stacks-summary-matches-describe-stacks-across-update-drift-and-delete cloudformation.list-types-without-list-types-permission-denied
Issue-Shape-Id: com.amazonaws.cloudformation#CloudFormation
Issue-Key: cloudformation.generated-template-keeps-the-resources-and-delete-policies-it-was-created-with|run#12|AssertionError|assert re.fullmatch(shape, template_id), "GeneratedTemplateId is not a generatedTemplate ARN"
Issue-Key: cloudformation.generated-template-snapshot-deletion-policy-rejected|run#6|AssertionError|assert refused == expected, f"SNAPSHOT DeletionPolicy answered {refused!r}"
Issue-Key: cloudformation.hook-configuration-over-size-limit-rejected|run#27|AssertionError|assert (code, message) == ("ValidationError", expected), (
Issue-Key: cloudformation.set-type-configuration-hook-invocation-status-outside-enum-rejected|_refusal#22|AssertionError|raise AssertionError(f"expected the call to be refused, but it succeeded: {result!r}")
Issue-Key: cloudformation.list-stacks-summary-matches-describe-stacks-across-update-drift-and-delete|_summary#8|AssertionError|raise AssertionError("ran out of time paging ListStacks")
Issue-Key: cloudformation.list-types-without-list-types-permission-denied|run#15|AssertionError|assert shape == (True, True), (
Issue-Finder-Service: com.amazonaws.cloudformation#CloudFormation
Issue-Trace-Services: com.amazonaws.cloudformation#CloudFormation
Issue-Commit: e80e83a00c274f8919f6def5569d2212e133cb36

# cloudformation: 6 net-new causes — GeneratedTemplateId is not an ARN, two refusal wordings, an unvalidated enum, ListStacks pagination never ends, AssumeRole key form

> _Note: this issue was identified against the code base at commit `e80e83a00c274f8919f6def5569d2212e133cb36`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateGeneratedTemplate

## Description
Six further distinct net-new root causes in the CloudFormation emulator, grounded in 6 failing behavioral checks under the `cloudformation` heading. A fixer must close all six before submitting.

Cause 1 of 6: CreateGeneratedTemplate returns a GeneratedTemplateId that is not a generatedTemplate ARN.
AWS: Smithy CreateGeneratedTemplate output GeneratedTemplateId @length 1..256; the value is the generated template's ARN, arn:<partition>:cloudformation:<region>:<account>:generatedTemplate/<uuid>, and DescribeGeneratedTemplate/UpdateGeneratedTemplate accept it.
Emulator: the returned id is not a generatedTemplate ARN at all, so the identifier the caller is handed does not have the documented form.
Why: a client that stores or parses the returned id (or passes it where an ARN is required) breaks; the resources and DeletionPolicy the template was created with cannot be read back under the id AWS would return.
Fix: the CreateGeneratedTemplate handler's id minting / serializer.
Traces: cloudformation.generated-template-keeps-the-resources-and-delete-policies-it-was-created-with

Cause 2 of 6: the refusal for an unsupported TemplateConfiguration.DeletionPolicy on CreateGeneratedTemplate diverges from AWS's.
AWS: an out-of-enum DeletionPolicy is refused 400 ValidationError; the check holds AWS's exact (code, message) pair for this input. The required shape of the message is AWS's standard constraint sentence "1 validation error detected: Value '<value>' at '<memberPath>' failed to satisfy constraint: Member must satisfy enum value set: [<members>]", with <value> from the request and <memberPath>/<members> from the model — AWS's exact member path and enum rendering for this member are recorded behavior only.
Emulator: ValidationError "1 validation error detected: Value 'SNAPSHOT' at 'templateConfiguration.deletionPolicy' failed to satisfy constraint: Member must satisfy enum value set: [DELETE, RETAIN]", which is not the pair AWS serves.
Why: a client matching the refusal (or surfacing it to a user) sees a different member path/enum set than AWS's.
Fix: the CreateGeneratedTemplate input validation and its constraint-message rendering.
Traces: cloudformation.generated-template-snapshot-deletion-policy-rejected

Cause 3 of 6: the over-size-Configuration refusal for SetTypeConfiguration diverges from AWS's.
AWS: Smithy SetTypeConfiguration.Configuration @length 1..204800 (required); a 204801-byte configuration is refused 400 ValidationError with AWS's standard constraint sentence for a length violation on that member — fixed text with the member name and the limit 204800 from the model and the offending length from the request.
Emulator: ValidationError "1 validation error detected: Value '<configuration JSON> ... [204801 bytes]' at 'configuration' failed to satisfy constraint: Member must have length less than or equal to 204800" — the pair does not match AWS's.
Why: a client that keys on the refusal text to distinguish an over-size configuration from other validation errors mismatches.
Fix: the SetTypeConfiguration input validation / constraint-message rendering.
Traces: cloudformation.hook-configuration-over-size-limit-rejected

Cause 4 of 6: SetTypeConfiguration accepts a hook invocation status outside the enum.
AWS: a hook configuration whose invocation status is not a modelled enum member is refused; nothing is stored.
Emulator: the call succeeds 200 and returns a ConfigurationArn (arn:aws:cloudformation:<region>:<account>:type-configuration/hook/<TypeName>/default).
Why: an invalid hook configuration is stored and later drives hook evaluation with a status no AWS hook can report.
Fix: the SetTypeConfiguration handler's configuration-document validation.
Traces: cloudformation.set-type-configuration-hook-invocation-status-outside-enum-rejected

Cause 5 of 6: ListStacks pagination never terminates.
AWS: Smithy ListStacks is paginated (inputToken NextToken, outputToken NextToken, items StackSummaries, NextToken @length 1..1024); the final page omits NextToken, so a paginator terminates.
Emulator: the paginator never ends — the check exhausts its budget paging ListStacks ('ran out of time paging ListStacks').
Why: every SDK paginator and every `aws cloudformation list-stacks` loops forever; summaries can never be reconciled with DescribeStacks.
Fix: the ListStacks handler's pagination token emission (it must stop emitting NextToken on the last page).
Traces: cloudformation.list-stacks-summary-matches-describe-stacks-across-update-drift-and-delete

Cause 6 of 6: STS AssumeRole hands back credentials that are not in the temporary form.
AWS: AssumeRole returns Credentials whose AccessKeyId has the temporary form (ASIA-prefixed) alongside a non-empty SessionToken; only the *form* is a requirement, never a particular key value.
Emulator: the key-id form check is False (the session token is present) — the key id served is not in AWS's temporary form. The failing assertion sits in the check's role-assumption step, and the value asserted on is the emulator's own AssumeRole response, so the divergence is the emulator's. The suite lists the check under the `cloudformation` heading.
Why: a client or tool that distinguishes long-term from temporary credentials by the key-id prefix misclassifies every assumed-role session the emulator issues.
Fix: the STS AssumeRole handler's credential minting.
Traces: cloudformation.list-types-without-list-types-permission-denied

## Evidence
Cause 1 — AssertionError: GeneratedTemplateId is not a generatedTemplate ARN.
Cause 2 — AssertionError: SNAPSHOT DeletionPolicy answered ('ValidationError', "1 validation error detected: Value 'SNAPSHOT' at 'templateConfiguration.deletionPolicy' failed to satisfy constraint: Member must satisfy enum value set: [DELETE, RETAIN]") — the check asserts equality against AWS's (code, message).
Cause 3 — AssertionError: the over-size configuration was refused with 'ValidationError': '1 validation error detected: Value \'{"CloudFormationConfiguration":{"HookConfiguration":{...}}} ... [204801 bytes]\' at \'configuration\' failed to satisfy constraint: Member must have length less than or equal to 204800'.
Cause 4 — AssertionError: expected the call to be refused, but it succeeded: {'ConfigurationArn': 'arn:aws:cloudformation:<region>:<account>:type-configuration/hook/<TypeName>/default', ... 'HTTPStatusCode': 200}.
Cause 5 — AssertionError: ran out of time paging ListStacks.
Cause 6 — AssertionError: AssumeRole credentials (temporary key id form, non-empty session token) were (False, True).

## Steps to Reproduce
Replay the behavioral suite and re-run the 6 check ids in trace_ids. Individually: CreateGeneratedTemplate and inspect the returned GeneratedTemplateId; CreateGeneratedTemplate with TemplateConfiguration.DeletionPolicy='SNAPSHOT' and compare the (code, message); SetTypeConfiguration with a 204801-byte Configuration and compare the (code, message); SetTypeConfiguration with a hook invocation status outside the enum and expect a refusal; page ListStacks with an SDK paginator; call sts:AssumeRole and inspect the AccessKeyId form.
