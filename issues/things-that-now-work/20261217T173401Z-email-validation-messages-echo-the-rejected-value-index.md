Issue-Source: trace-sweep-divergence
Issue-Trace: identity-policy-names-outside-one-to-sixty-four-characters-rejected
Issue-Step: task#5
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: identity-policy-names-outside-one-to-sixty-four-characters-rejected receipt-rule-s3-action-role-arn-must-name-a-role-rejected ses-describe-configuration-set-attribute-name-enum ses-event-destination-dimension-value-source-enum ses-identity-policy-text-length-bounds
Issue-Shape-Id: com.amazonaws.ses#SimpleEmailService
Issue-Key: email|GetIdentityPolicies|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: email|CreateReceiptRule|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: email|DescribeConfigurationSet|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: email|UpdateConfigurationSetEventDestination|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Key: email|PutIdentityPolicy|4xx->4xx|$.ErrorResponse.Error.Message
Issue-Finder-Service: com.amazonaws.ses#SimpleEmailService
Issue-Trace-Services: com.amazonaws.ses#SimpleEmailService
Issue-Commit: b49681a84b4b51157b23f41383eee6d54c2e4745

# email: validation messages echo the rejected value, index list-member paths and reorder enum sets

> _Note: this issue was identified against the code base at commit `b49681a84b4b51157b23f41383eee6d54c2e4745`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetIdentityPolicies

## Description
Five independent root causes in how the SES Query API (endpoint prefix `email`) renders framework constraint-validation refusals. All five share one fault: the emulator writes its own `N validation error detected: ...` sentence instead of the one AWS writes for that constraint class, so every status and error code matches while the Message in $.ErrorResponse.Error.Message diverges. Each cause below must be closed before this issue is submitted.

Cause 1 of 5: GetIdentityPolicies renders a list-member length refusal in the per-index form and echoes the rejected value.
AWS: Smithy: GetIdentityPolicies.PolicyNames targets PolicyNameList, whose member targets PolicyName with @length {min:1, max:64}; the operation declares no modelled error, so the refusal is the Query protocol's common validation refusal (HTTP 400, Error.Type Sender). Recorded behavior: when the constrained value is a list's OWN member, AWS addresses the LIST and wraps the member's constraints in one bracketed collection clause that names every bound on the member, maximum first: `1 validation error detected: Value at 'policyNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1]`. Everything there is fixed text except the member path (`policyNames` — the request member in lowerCamel form) and the two bounds, which come from the model. The rejected value is NOT reproduced.
Emulator: `1 validation error detected: Value '<the rejected name>' at 'policyNames.1.member' failed to satisfy constraint: Member must have length less than or equal to 64` — it echoes the rejected value, addresses the offending element by index (`policyNames.1.member`) and names only the single bound that was crossed instead of the bracketed pair.
Why: a client or test that matches SES's refusal text (or logs it for triage) sees a sentence SES never writes; a client that parses the member path out of the message is handed an indexed path that AWS does not use for this constraint class, and one that echoes caller data SES deliberately withholds.
Fix: the Query-protocol constraint-validation message renderer shared by the SES operation input validators — for a constraint that sits on a list's member, emit the collection form against the list's path with the bracketed member-constraint list, and never interpolate the rejected value.
Traces: identity-policy-names-outside-one-to-sixty-four-characters-rejected#task#5 (and #task#6).

Cause 2 of 5: the CreateReceiptRule S3-action role-ARN pattern refusal echoes the value and prints the anchored regex.
AWS: Smithy: S3Action.IamRoleArn targets IAMRoleARN with @length {min:20,max:2048} and @pattern `^arn:[\w-]+:iam::[0-9]+:role(\u002F)([\u0021-\u007E]+\u002F)?([\w+=,.@-]+)$`. Recorded behavior: for a member nested inside a structure that is itself a list element, AWS DOES use the indexed path, and it prints the pattern with the `^` and `$` anchors stripped and no value: `1 validation error detected: Value at 'rule.actions.1.member.s3Action.iamRoleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\w-]+:iam::[0-9]+:role(\u002F)([\u0021-\u007E]+\u002F)?([\w+=,.@-]+)`. Fixed text: the whole sentence apart from the member path and the pattern body, both taken from the model.
Emulator: `1 validation error detected: Value '<the rejected ARN>' at 'rule.actions.1.member.s3Action.iamRoleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:[\w-]+:iam::[0-9]+:role(\u002F)([\u0021-\u007E]+\u002F)?([\w+=,.@-]+)$` — the path is right, but it echoes the rejected ARN and reproduces the pattern with its anchors.
Why: a client matching the refusal sees an extra value clause and a regex that differs from the one AWS publishes, so any assertion on the message — including one that re-uses the quoted pattern to validate client-side — fails or is built on the wrong expression.
Fix: the same constraint-validation message renderer — strip leading `^` / trailing `$` when quoting a @pattern, and drop the value clause.
Traces: receipt-rule-s3-action-role-arn-must-name-a-role-rejected#task#5.

Cause 3 of 5: DescribeConfigurationSet renders the attribute-name enum refusal per index and re-sorts the enum value set alphabetically.
AWS: Smithy: DescribeConfigurationSet.ConfigurationSetAttributeNames targets ConfigurationSetAttributeList, whose member targets the ConfigurationSetAttribute enum (model declaration order: eventDestinations, trackingOptions, deliveryOptions, reputationOptions). Recorded behavior: the refusal uses the list-collection form of cause 1 and lists the permitted values in AWS's own fixed order for that enum, which is neither alphabetical nor the emulator's sort: `1 validation error detected: Value at 'configurationSetAttributeNames' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [reputationOptions, trackingOptions, deliveryOptions, eventDestinations]]`. Fixed text apart from the member path and the value set. Hypothesis: AWS emits the enum members in reverse declaration order (that is exactly the recorded order for the other two SES enums in this bundle and in the sibling `ses` bundle); whatever the generating rule, the recorded order above is the requirement.
Emulator: `1 validation error detected: Value at 'configurationSetAttributeNames.1.member' failed to satisfy constraint: Member must satisfy enum value set: [deliveryOptions, eventDestinations, reputationOptions, trackingOptions]` — indexed path instead of the collection form, and the value set sorted alphabetically.
Why: a client that reads the permitted-value list out of the refusal to populate a retry or a UI gets it in an order AWS never returns, and a test pinned to SES's sentence fails.
Fix: the enum-constraint branch of the constraint-validation renderer — preserve the model's own member order (reversed, per the recording) rather than sorting, and use the collection form for a list member.
Traces: ses-describe-configuration-set-attribute-name-enum#task#2 (and #task#3, #task#4).

Cause 4 of 5: UpdateConfigurationSetEventDestination sorts the DimensionValueSource enum value set alphabetically.
AWS: Smithy: CloudWatchDimensionConfiguration.DimensionValueSource is required and targets the DimensionValueSource enum, declared messageTag, emailHeader, linkTag. Recorded behavior: `1 validation error detected: Value at 'eventDestination.cloudWatchDestination.dimensionConfigurations.1.member.dimensionValueSource' failed to satisfy constraint: Member must satisfy enum value set: [linkTag, emailHeader, messageTag]` — the indexed path (correct here, the member is nested in a structure inside a list) and the value set in reverse declaration order.
Emulator: the same sentence but with the set as `[emailHeader, linkTag, messageTag]` — alphabetically sorted.
Why: same as cause 3 — the permitted-value list a client reads back is in an order AWS never emits.
Fix: the enum-constraint branch of the constraint-validation renderer (shared with cause 3).
Traces: ses-event-destination-dimension-value-source-enum#task#3 (and #task#4).

Cause 5 of 5: PutIdentityPolicy echoes the rejected policy document in the length refusal.
AWS: Smithy: PutIdentityPolicy.Policy is required and targets Policy with @length {min:1}. Recorded behavior: an empty policy is refused with `1 validation error detected: Value at 'policy' failed to satisfy constraint: Member must have length greater than or equal to 1` — fixed text apart from the member path `policy` and the bound 1 from the model; no value clause, not even for the empty string.
Emulator: `1 validation error detected: Value '' at 'policy' failed to satisfy constraint: Member must have length greater than or equal to 1` — adds the `Value '' ` clause.
Why: the message differs from AWS's for every length refusal on a scalar member, and for a non-empty over-length policy the emulator would additionally spill the caller's whole policy document into an error message AWS keeps out of it.
Fix: the constraint-validation renderer's length branch — drop the value clause (shared root with causes 1, 2).
Traces: ses-identity-policy-text-length-bounds#task#2.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator (service `email`, all five steps answered the expected HTTP 400 with the expected Error.Code; only $.ErrorResponse.Error.Message diverged):

Cause 1 — identity-policy-names-outside-one-to-sixty-four-characters-rejected#task#5 (GetIdentityPolicies), cluster also covers #task#6.
  expected: "1 validation error detected: Value at 'policyNames' failed to satisfy constraint: Member must satisfy constraint: [Member must have length less than or equal to 64, Member must have length greater than or equal to 1]"
  actual:   "1 validation error detected: Value 'p012345678901234567890123456789012345678901234567890123456789abcd' at 'policyNames.1.member' failed to satisfy constraint: Member must have length less than or equal to 64"

Cause 2 — receipt-rule-s3-action-role-arn-must-name-a-role-rejected#task#5 (CreateReceiptRule).
  expected: "...Value at 'rule.actions.1.member.s3Action.iamRoleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: arn:[\\w-]+:iam::[0-9]+:role(\\u002F)([\\u0021-\\u007E]+\\u002F)?([\\w+=,.@-]+)"
  actual:   "...Value 'arn:aws:iam::000000000000:user/<role-name>' at 'rule.actions.1.member.s3Action.iamRoleArn' failed to satisfy constraint: Member must satisfy regular expression pattern: ^arn:[\\w-]+:iam::[0-9]+:role(\\u002F)([\\u0021-\\u007E]+\\u002F)?([\\w+=,.@-]+)$"

Cause 3 — ses-describe-configuration-set-attribute-name-enum#task#2 (DescribeConfigurationSet), cluster also covers #task#3 and #task#4.
  expected: "...Value at 'configurationSetAttributeNames' failed to satisfy constraint: Member must satisfy constraint: [Member must satisfy enum value set: [reputationOptions, trackingOptions, deliveryOptions, eventDestinations]]"
  actual:   "...Value at 'configurationSetAttributeNames.1.member' failed to satisfy constraint: Member must satisfy enum value set: [deliveryOptions, eventDestinations, reputationOptions, trackingOptions]"

Cause 4 — ses-event-destination-dimension-value-source-enum#task#3 (UpdateConfigurationSetEventDestination), cluster also covers #task#4.
  expected enum set: [linkTag, emailHeader, messageTag]
  actual enum set:   [emailHeader, linkTag, messageTag]

Cause 5 — ses-identity-policy-text-length-bounds#task#2 (PutIdentityPolicy).
  expected: "1 validation error detected: Value at 'policy' failed to satisfy constraint: Member must have length greater than or equal to 1"
  actual:   "1 validation error detected: Value '' at 'policy' failed to satisfy constraint: Member must have length greater than or equal to 1"

The recorded order of each enum set above is reverse model-declaration order for DimensionValueSource (declared messageTag, emailHeader, linkTag) and all-but-the-middle-pair for ConfigurationSetAttribute (declared eventDestinations, trackingOptions, deliveryOptions, reputationOptions); in no case is it the alphabetical sort the emulator emits.

## Steps to Reproduce
Replay trace set simparity-wire-aws-v1 against the emulator and compare $.ErrorResponse.Error.Message:
1. identity-policy-names-outside-one-to-sixty-four-characters-rejected, steps task#5 and task#6 — GetIdentityPolicies with a PolicyNames element of 65 characters (and of 0 characters).
2. receipt-rule-s3-action-role-arn-must-name-a-role-rejected, step task#5 — CreateReceiptRule whose S3Action.IamRoleArn is an IAM user ARN.
3. ses-describe-configuration-set-attribute-name-enum, steps task#2..task#4 — DescribeConfigurationSet with a ConfigurationSetAttributeNames element outside the enum.
4. ses-event-destination-dimension-value-source-enum, steps task#3 and task#4 — UpdateConfigurationSetEventDestination with CloudWatchDestination.DimensionConfigurations[0].DimensionValueSource outside the enum.
5. ses-identity-policy-text-length-bounds, step task#2 — PutIdentityPolicy with Policy set to the empty string.
