Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: appconfigcloudextension.get-configuration-omits-version-label-of-unlabeled-version appconfigcloudextension.get-configuration-revision-tracks-redeployed-content
Issue-Shape-Id: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Key: cloudextensions|CreateProfileEntry|ValidationException
Issue-Finder-Service: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Trace-Services: com.amazonaws.appconfigcloudextension#AppConfig
Issue-Commit: 5d738b50aa72f332e4b91a14e148d839fa92f9fb

# REOPENS the CreateProfileEntry fix: binding aws:appconfig with settings {pollInterval: <n>} is still refused, now 400 ValidationException 'Invalid request', because the seeded catalog names the setting pollIntervalSeconds

> _Note: this issue was identified against the code base at commit `5d738b50aa72f332e4b91a14e148d839fa92f9fb`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateProfileEntry

## Description
REOPENS 20261216T210102Z-appconfigcloudextension-createprofileentry-cannot-bind-aws-appconfig-the-seeded-extension.md: its fix left the call refused.

That issue was resolved by seeding an aws:appconfig extension into the Cloud Extensions catalog, and the plain binding now succeeds — seven checks of this service get past CreateProfileEntry. But the two checks that bind the extension WITH a settings document are still refused, now with a different class: 400 ValidationException instead of the old 404 ResourceNotFoundException. The operation is still unusable for the documented configuration of this extension.

Cause 1 of 1: CreateProfileEntry rejects the aws:appconfig poll-interval setting because the seeded release declares it under a different id.

AWS: Smithy (services/service-com-amazonaws-cloudextensions-controlplane/smithy-model/com-amazonaws-cloudextensions-controlplane.json): CreateProfileEntry 'Creates a profile entry that binds an extension to a profile', POST /profiles/{profileIdentifier}/entries, success 201, errors ConflictException(409)/ResourceNotFoundException(404)/ServiceQuotaExceededException(402)/ValidationException(400); `settings` is free-form JSON that 'will be validated against the extension's settings' definitions', so which ids are legal is catalog DATA the emulator seeds, not something the model fixes. Recorded behavior pins the published id for the AppConfig extension: AWS answers 201 for create_profile_entry(profileIdentifier=<profile id>, extensionIdentifier='aws:appconfig', versionPolicy={updateStrategy: 'AUTOMATIC', versionSelector: '1.x.x'}, approve=['appconfigdata'], settings={'pollInterval': <seconds>}) and the entry then reports that setting in its effective settings, with the extension polling AppConfig on that interval. The setting id the released aws:appconfig extension publishes is `pollInterval`.

Emulator: 400 ValidationException with message 'Invalid request' — botocore surfaces it as 'An error occurred (ValidationException) when calling the CreateProfileEntry operation: Invalid request'. The whole message is the emulator's FIXED generic validation sentence and carries no variable part: the setting id it refused, the path it refused it at, and the ids the release does declare never reach the client, so the caller cannot tell which member of the settings document was wrong or what it should have been named. Root cause: the seeded release for aws:appconfig declares its poll setting as `pollIntervalSeconds` (an integer, default 45, min 1, max 86400), so `crate::state::unknown_setting(release, input.settings)` finds no definition for `pollInterval` and takes the unknown-setting branch before any value validation. The same binding WITHOUT `settings` is accepted, which is why only the two checks that tune the poll interval fail here.

Why: a client that follows the published AppConfig cloud-extension setup — bind aws:appconfig and set its poll interval so a freshly deployed configuration is picked up promptly — cannot create the entry at all, and the refusal it gets ('Invalid request') names nothing it could correct. Every workflow that depends on a tuned poll interval is unreachable: a deployment that replaces the served content, and a hosted version's label appearing on the served configuration, are both observed by polling until the new content arrives, so those flows die in setup. Because the message is a bare generic sentence, the operator cannot even discover from the response that the id is spelled differently in the catalog.

Fix: the seeded extension catalog of the cloudextensions control plane — the aws:appconfig release's settings schema must declare the setting under the id the released extension publishes (`pollInterval`) rather than `pollIntervalSeconds`, so a settings document naming it validates; and the unknown-setting refusal must name the member it refused instead of answering the generic 'Invalid request' sentence, since ValidationException is the class AWS uses to tell a caller WHICH member of the settings document has no definition.

Traces: appconfigcloudextension.get-configuration-omits-version-label-of-unlabeled-version and appconfigcloudextension.get-configuration-revision-tracks-redeployed-content, which are the only two checks of this service that pass `settings` to create_profile_entry and the only two that still error on it. Code: services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs lines 622-638 (appconfig_configuration declares Setting { id: "pollIntervalSeconds", ... }); services/service-com-amazonaws-cloudextensions-controlplane/src/ops/create_profile_entry.rs lines 365-371 (the unknown-setting branch that is taken).

## Evidence
Behavioral suite simparity-behavioral-aws-v1: appconfigcloudextension 8/17 passed (47%), 9 failed. Two of the nine error identically, in setup, before any GetConfiguration is ever issued:

  appconfigcloudextension.get-configuration-omits-version-label-of-unlabeled-version
  appconfigcloudextension.get-configuration-revision-tracks-redeployed-content
    File "client.py", line 1100, in _make_api_call
      raise error_class(parsed_response, operation_name)
    botocore.errorfactory.ValidationException: An error occurred (ValidationException) when calling the CreateProfileEntry operation: Invalid request

The failing call in both, immediately after cloudextensions CreateProfile returned an id:
  cx.create_profile_entry(profileIdentifier=<profile id>, extensionIdentifier="aws:appconfig",
                          approve=["appconfigdata"],
                          versionPolicy={"updateStrategy": "AUTOMATIC", "versionSelector": "1.x.x"},
                          settings={"pollInterval": <poll seconds>}, tags={...})
Expected: 201 with the entry. Actual: 400 ValidationException 'Invalid request', no entry created.

The seven other checks of this service issue the SAME call minus the `settings` member and are accepted (they go on to create the function and exercise the extension), which isolates the refusal to the settings document and specifically to the `pollInterval` member.

Prior-fix linkage: 20261216T210102Z-appconfigcloudextension-createprofileentry-cannot-bind-aws-appconfig-the-seeded-extension.md is marked fixed and claimed CreateProfileEntry now binds aws:appconfig; its own trace_ids include checks that do pass now. This filing is not a re-report of that 404 — the catalog does publish aws:appconfig (services/service-com-amazonaws-cloudextensions-controlplane/src/state/catalog.rs lines 460-507, releases 1.0.0, 1.3.0 and 2.0.0) — but the call is still refused for a request AWS answers 201 to, which is why it is filed as a reopen rather than a new defect.

Checkout evidence: catalog.rs lines 622-638 declare the AppConfig release's poll setting as id "pollIntervalSeconds" (IntegerSetting default 45, min 1, max 86400); the other two settings it declares are "prefetchList" and "backupDirectory". create_profile_entry.rs lines 365-376 run `unknown_setting(release, input.settings)` and then `setting_value_refusal(...)`, both answering CreateProfileEntryErrorModeled::ValidationException, before the capability, interface and uniqueness checks.

## Steps to Reproduce
1. Boot the emulator from this checkout.
2. cloudextensions CreateProfile: POST /profiles with a name and extensionDefaults {interfaceDefaults: {http: {authentication: {none: true}}}} — succeeds, returns an id.
3. cloudextensions CreateProfileEntry: POST /profiles/{that id}/entries with extensionIdentifier 'aws:appconfig', versionPolicy {updateStrategy: 'AUTOMATIC', versionSelector: '1.x.x'}, approve ['appconfigdata'] and settings {'pollInterval': 2}.
4. Observe 400 ValidationException with message 'Invalid request' instead of 201 with the entry. The message names neither 'pollInterval' nor the ids the release does declare.
5. Repeat step 3 with the settings member omitted entirely — the request is accepted with 201, confirming the refusal comes from the settings document.
6. Repeat step 3 with settings {'pollIntervalSeconds': 2} — accepted, confirming the seeded catalog publishes the setting under that id while AWS publishes it as 'pollInterval'.
