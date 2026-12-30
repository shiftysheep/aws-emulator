Issue-Source: trace-sweep-divergence
Issue-Trace: license-manager-create-license-entitlement-unit-enum
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: license-manager-create-license-entitlement-unit-enum license-manager-create-license-renew-type-enum license-manager-create-license-members-read-back
Issue-Shape-Id: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Key: license-manager|CreateLicense|4xx->4xx|$.Message
Issue-Key: license-manager|GetLicense|4xx->4xx|$.Message
Issue-Finder-Service: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Trace-Services: com.amazonaws.licensemanager#AWSLicenseManager
Issue-Commit: d187cd762d4e36d5493388cdb91e1009fda10cd0

# license-manager pre-handler and GetLicense refusals state non-AWS messages for a refused value

> _Note: this issue was identified against the code base at commit `d187cd762d4e36d5493388cdb91e1009fda10cd0`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateLicense

## Description
Two causes, both in how license-manager WORDS a 400 InvalidParameterValueException. The status (400) and the error shape are already right in both; only the Message diverges. Both must be closed before this issue is submitted.

Cause 1 of 2: a value a NESTED member's modelled enum refuses is reported with the framework's generic constraint report instead of License Manager's per-parameter sentence (operation CreateLicense; fixture license-manager-create-license-entitlement-unit-enum step task#1, same cluster license-manager-create-license-renew-type-enum step task#1).
AWS: Smithy: Entitlement.Unit is @required and targets the enum EntitlementUnit (values Count, None, Seconds, Microseconds, Milliseconds, Bytes, ... Count/Second); ConsumptionConfiguration's renew-type member is likewise an enum. CreateLicense models InvalidParameterValueException ('One or more parameter values are not valid.', @httpError 400). The recorded response is 400 with Message 'Invalid parameter value Second for entitlements.1.member.unit'. That sentence's FIXED text is 'Invalid parameter value ' ... ' for '; its variable parts are the value exactly as the request submitted it and the member's full wire path as the walk spells it, nested path included (list index plus '.member.' plus the member name). AWS uses this one sentence for a refused value at ANY depth, not only for a top-level parameter.
Emulator: answers 400 but with the framework's report: "1 validation error detected: Value 'Second' at 'entitlements.1.member.unit' failed to satisfy constraint: Member must satisfy enum value set: [Count, None, Seconds, ...]".
Why: a client (or a human) that branches on, matches or logs License Manager's documented refusal sentence sees a completely different sentence for every bad enum value inside Entitlements or ConsumptionConfiguration, and the emulator additionally leaks the whole enum catalog that AWS does not return.
Fix: the service's pre-handler refusal wording — stated_violation in the modelled-refusal seam: the branch that diverts any path containing the '.' path step to the generic constraint report must instead state the per-parameter sentence over that full nested path.

Cause 2 of 2: GetLicense invents its own sentence for a Version the license does not have (operation GetLicense; fixture license-manager-create-license-members-read-back step task#4).
AWS: Smithy: GetLicense input is LicenseArn (@required) + Version (String, optional); errors include InvalidParameterValueException (@httpError 400). The recording shows AWS resolving (ARN, Version) as one identity: a GetLicense naming a Version that does not exist is refused 400 with Message 'Invalid license ARN <LicenseArn>.' — fixed text 'Invalid license ARN ' and a trailing '.', with the ARN exactly as the request supplied it as the only variable part. No version number and no state of the stored license appear in it.
Emulator: answers 400 with "the license '<arn>' has no such Version; its current version is '<n>'" — a sentence AWS never states, which also discloses the record's current version.
Why: a client that distinguishes 'this license/version does not exist' by AWS's ARN sentence does not recognise the refusal, and anything parsing the message gets a different shape.
Fix: the GetLicense handler's unknown-Version branch; it should state the same shared ARN sentence the handler already uses for an ARN that resolves to no license (crate::state::invalid_license_arn_message).

Traces: license-manager-create-license-entitlement-unit-enum#task#1 (+ license-manager-create-license-renew-type-enum#task#1 in the same cluster), license-manager-create-license-members-read-back#task#4.

## Evidence
Cause 1 — fixture license-manager-create-license-entitlement-unit-enum, step task#1, CreateLicense, expected 400 / actual 400:
  expected $.Message = 'Invalid parameter value Second for entitlements.1.member.unit'
  actual   $.Message = "1 validation error detected: Value 'Second' at 'entitlements.1.member.unit' failed to satisfy constraint: Member must satisfy enum value set: [Count, None, Seconds, Microseconds, Milliseconds, Bytes, Kilobytes, Megabytes, Gigabytes, Terabytes, Bits, Kilobits, Megabits, Gigabits, Terabits, Percent, Bytes/Second, Kilobytes/Second, Megabytes/Second, Gigabytes/Second, Terabytes/Second, Bits/Second, Kilobits/Second, Megabits/Second, Gigabits/Second, Terabits/Second, Count/Second]"
  Same cluster: license-manager-create-license-renew-type-enum#task#1 (the renew-type enum member).
  Model: smithy_query shape=EntitlementUnit (enum), Entitlement.Unit @required; CreateLicense errors include InvalidParameterValueException @httpError 400.
  Code: services/service-com-amazonaws-licensemanager-awslicensemanager/src/service/modelled_refusal.rs lines 271-277 ('if violation.path.contains(PATH_STEP) { return Some(constraint_report(violation)); }') vs the available sentence crate::state::invalid_parameter_value_message (src/state.rs line 1903: format!("Invalid parameter value {value} for {member}")).

Cause 2 — fixture license-manager-create-license-members-read-back, step task#4, GetLicense, expected 400 / actual 400:
  expected $.Message = 'Invalid license ARN arn:aws:license-manager::000000000000:license:l-53885b7afb5ee400ea5899a25ac84ad6.'  (the l-… id is that run's value; the template is 'Invalid license ARN <LicenseArn as supplied>.')
  actual   $.Message = "the license 'arn:aws:license-manager::000000000000:license:l-53885b7afb5ee400ea5899a25ac84ad6' has no such Version; its current version is '1'"
  Code: services/service-com-amazonaws-licensemanager-awslicensemanager/src/ops/get_license.rs lines 169-189 (the Version branch) vs crate::state::invalid_license_arn_message (src/state.rs line 2276) used ten lines above it.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus).
2. Cause 1: replay fixture license-manager-create-license-entitlement-unit-enum step task#1 — a CreateLicense whose Entitlements[1].Unit is 'Second' (not an EntitlementUnit value). Compare $.Message against 'Invalid parameter value Second for entitlements.1.member.unit'. Repeat with license-manager-create-license-renew-type-enum step task#1 for the renew-type enum.
3. Cause 2: replay fixture license-manager-create-license-members-read-back through step task#4 — CreateLicense, then GetLicense on the minted ARN naming a Version the license does not have. Compare $.Message against 'Invalid license ARN <the ARN supplied>.'
