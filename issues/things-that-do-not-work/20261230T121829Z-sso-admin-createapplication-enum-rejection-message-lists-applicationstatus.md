Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: sso-admin.create-application-status-outside-enum-rejected
Issue-Shape-Id: com.amazonaws.ssoadmin#SWBExternalService
Issue-Key: sso-admin.create-application-status-outside-enum-rejected|run#6|AssertionError|assert got == (
Issue-Finder-Service: com.amazonaws.ssoadmin#SWBExternalService
Issue-Trace-Services: com.amazonaws.ssoadmin#SWBExternalService
Issue-Commit: 36a58581f4ad6fea873b1ca0147eb4a1a7f8e9fb

# sso-admin CreateApplication enum-rejection message lists ApplicationStatus values in alphabetical order instead of the model's declaration order

> _Note: this issue was identified against the code base at commit `36a58581f4ad6fea873b1ca0147eb4a1a7f8e9fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApplication

## Description
Cause 1 of 1: CreateApplication refuses a Status outside the ApplicationStatus enum with the right error code and the right fixed message text, but renders the permitted-value set in the wrong order, so the message does not match AWS's.

AWS: Smithy (services/service-com-amazonaws-ssoadmin-swbexternalservice/smithy-model/com-amazonaws-ssoadmin-swbexternalservice.json) declares CreateApplicationRequest.Status -> ApplicationStatus as an enum with values, in declaration order, ENABLED then DISABLED; CreateApplication models ValidationException. A value outside that set is refused with HTTP 400, code ValidationException, and the message "Value of input 'status' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]". The fixed text of that message is "Value of input '<member>' failed to satisfy constraint: Member must satisfy enum value set: [<values>]"; its variable parts are the wire member name taken from the request (here the lowercase 'status') and the enum's permitted values, which AWS emits in the order the model declares them, not sorted. No value in the message comes from the particular request's instance, account or name.

Emulator: the refusal is raised with the correct code ValidationException, but the message reads "Value of input 'status' failed to satisfy constraint: Member must satisfy enum value set: [DISABLED, ENABLED]" — the two permitted values are emitted sorted alphabetically rather than in the enum's declaration order. Everything else about the refusal matched, and the check failed solely on this message comparison.

Why: clients and test suites that assert on the refusal message (and humans reading it) see a permitted-value list that no AWS response ever produces. Any consumer matching the exact documented message string, or diffing emulator output against a recorded AWS response, reports a false difference; more broadly, an emulator that sorts enum values will diverge for every multi-value enum in the service, not just ApplicationStatus, so the same message defect is latent across the service's validation surface.

Fix: the sso-admin CreateApplication input validation / enum-constraint message builder — it must render the enum's permitted values in the order the Smithy model declares them (the generated enum's variant order), rather than sorting or iterating a set/BTreeMap. If the value list is held in a sorted collection, build the message from the model-ordered value slice instead.

Traces: sso-admin.create-application-status-outside-enum-rejected (CreateApplication with Status SUSPENDED on a freshly created ACTIVE account instance). Related but distinct open issues on this service's refusals: 20261229T130929Z-sso-admin-updateinstance-createpermissionset-createapplicationassignment-refusals-diverge-unresolved.md and 20261230T104544Z-sso-admin-updateinstance-refuses-an-unresolvable-instancearn-as.md — neither names CreateApplication's enum message.

## Evidence
Check sso-admin.create-application-status-outside-enum-rejected, assertion at check_sso_admin_create_application_status_outside_enum_rejected.py:113.
Expected (AWS): ("ValidationException", "Value of input 'status' failed to satisfy constraint: Member must satisfy enum value set: [ENABLED, DISABLED]")
Actual (emulator): ("ValidationException", "Value of input 'status' failed to satisfy constraint: Member must satisfy enum value set: [DISABLED, ENABLED]")
Smithy: com.amazonaws.ssoadmin#ApplicationStatus is an enum with values ["ENABLED", "DISABLED"] in that declaration order.

## Steps to Reproduce
1. CreateInstance (sso-admin) and wait for DescribeInstance to report Status ACTIVE.
2. Call CreateApplication with InstanceArn = that instance, ApplicationProviderArn = arn:aws:sso::aws:applicationProvider/custom, any Name, and Status="SUSPENDED" (a value outside the ApplicationStatus enum).
3. Observe the ValidationException message: the emulator lists the permitted values as [DISABLED, ENABLED]; AWS lists them as [ENABLED, DISABLED], the model's declaration order.
