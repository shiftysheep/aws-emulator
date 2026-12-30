Issue-Source: trace-sweep-divergence
Issue-Trace: amplifyuibuilder-create-component-type-length-unenforced
Issue-Step: setup#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplifyuibuilder-create-component-type-length-unenforced amplifyuibuilder-get-codegen-job-under-other-environment-rejected amplifyuibuilder-list-codegen-jobs-max-results-unenforced amplifyuibuilder-start-codegen-job-react-target-values amplifyuibuilder-tag-resource-value-length-bounds amplifyuibuilder-update-theme-name-length-bounds
Issue-Shape-Id: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Key: amplify|CreateApp|2xx->2xx|$.app.defaultDomain
Issue-Finder-Service: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Trace-Services: com.amazonaws.amplifyuibuilder#AmplifyUIBuilder
Issue-Commit: c0f12349bbe60972e6f11edc1335933b8a460486

# amplify CreateApp publishes a bare IP literal as App.defaultDomain instead of an appId-led Amplify hostname

> _Note: this issue was identified against the code base at commit `c0f12349bbe60972e6f11edc1335933b8a460486`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApp

## Description
Cause 1 of 1: the App that amplify CreateApp returns carries a defaultDomain that is a bare IP address literal, not a hostname of the form the recording carries.

AWS: CreateApp answers 200 with the created App, whose defaultDomain is the Amplify-hosted domain for that app — a DNS hostname led by the app's own id (the <appId>.<amplify-hosting-suffix> form), which is the value every branch URL and every hosting reference is composed from. The recorded value is redacted in the fixture ('<shaped-not-asserted>'), so this is recorded behavior only: what the corpus asserts is that defaultDomain has that hostname SHAPE — a multi-label domain name derived from the appId, not an address literal.

Emulator: defaultDomain is the loopback address literal the emulator listens on ('127.0.0.1' in this replay — the concrete address is a per-environment value and is not itself the finding). It carries no appId label and is not a domain name at all, so the shape assertion fails on every CreateApp in the corpus (one cluster, affected_count 6).

Why: clients and the Amplify tooling compose the app's and each branch's public URL from defaultDomain, and parse it to recover the appId. Given an address literal, every composed URL loses the app identity, any caller validating that the domain belongs to the app fails, and any caller that prefixes a branch label onto it produces a name that resolves nowhere.

Fix: the CreateApp handler's App projection (the place that fills defaultDomain) in the amplify service — derive the value from the app's id in the hostname form the recording carries, rather than reporting the emulator's listen address. Whatever host the emulator is reached on, the published defaultDomain must be an appId-led hostname and must agree with the hosts the emulator answers for.

Traces: amplifyuibuilder-create-component-type-length-unenforced#setup#1 (representative) and the cluster's other five members, all CreateApp setup steps of amplifyuibuilder fixtures.

Related but NOT covering: open issues 20261111T130904Z-amplify-2-net-new-causes-app-defaultdomain-is--r2.md (defaultDomain published as the authority 'localhost:<port>'), 20261109T143214Z-amplify-s3-every-s3-sourced-deployment-check-stops.md and 20261121T032742Z-amplify-the-branch-hosting-host-composed-from-app.md all report the same family of defaultDomain defects from other corpora. None of them carries this replay key — this cluster reports owned_by [] and stub_path "" — so this wire step is not exercised by any of them, and the value observed here is an address literal rather than the 'localhost:<port>' authority those issues describe.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator booted from this checkout (emulator_up true, bootstrap_signal false). One cluster, verdict "mismatch", owned_by [], stub_path "":

  divergence_key: service=amplify|CreateApp|status=200->200|keys=$.app.defaultDomain
  fixture_id:     amplifyuibuilder-create-component-type-length-unenforced
  step_key:       setup#1
  expected_status 200, actual_status 200 — only the one key diverges
  detail:         $.app.defaultDomain: value_mismatch (expected '<shaped-not-asserted>', got '127.0.0.1')
  affected (6):   amplifyuibuilder-create-component-type-length-unenforced#setup#1, amplifyuibuilder-get-codegen-job-under-other-environment-rejected#setup#1, amplifyuibuilder-list-codegen-jobs-max-results-unenforced#setup#1, amplifyuibuilder-start-codegen-job-react-target-values#setup#1, amplifyuibuilder-tag-resource-value-length-bounds#setup#1, amplifyuibuilder-update-theme-name-length-bounds#setup#1

Every other member of the same 200 App payload agrees (the appId the later steps bind and use as a path label is accepted, as are the shaped creation timestamps), so the divergence is confined to defaultDomain's shape: a hostname is expected and an address literal is served.

Expected (AWS, per the recording): App.defaultDomain is a DNS hostname led by the app's own id — the <appId>.<amplify-hosting-suffix> form — from which branch URLs are composed and the appId recovered. The suffix and the concrete appId are values of the environment and of the request, not part of the requirement; the requirement is the appId-led hostname form.

Actual (emulator): the bare address literal the emulator serves on.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (replay_wire_corpus, trace set simparity-wire-aws-v1).
2. Look at fixture amplifyuibuilder-create-component-type-length-unenforced, step setup#1 (and the five other CreateApp setup steps in the cluster).
3. Equivalently by hand: POST the amplify CreateApp operation with a well-formed app name, then read $.app.defaultDomain of the 200 response.
4. Observe a bare IP address literal (the emulator's listen address) instead of an appId-led hostname: it has no appId label and no domain suffix.
5. Compose a branch URL from it the way Amplify tooling does (<branch>.<defaultDomain>) and observe the result is not a resolvable name and no longer identifies the app.
6. Re-replay amplifyuibuilder-create-component-type-length-unenforced#setup#1 to confirm the fix; the other five members of the cluster exercise the same CreateApp projection.
