Issue-Source: trace-sweep-divergence
Issue-Trace: amplify-environment-variables-replace-semantics
Issue-Step: task#1
Issue-Severity: HIGH
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: amplify-environment-variables-replace-semantics amplify-job-start-and-manage
Issue-Shape-Id: com.amazonaws.amplify#Amplify
Issue-Key: amplify|CreateApp|2xx->2xx|$.app.defaultDomain
Issue-Finder-Service: com.amazonaws.amplify#Amplify
Issue-Trace-Services: com.amazonaws.amplify#Amplify
Issue-Commit: 314c15b7ad3b9bdd9a386774f6e6108b64f12ff9

# amplify CreateApp announces an App.defaultDomain host the emulator does not serve

> _Note: this issue was identified against the code base at commit `314c15b7ad3b9bdd9a386774f6e6108b64f12ff9`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApp

## Description
Cause 1 of 1: CreateApp answers 200 with an `app.defaultDomain` that is a hostname the emulator does not announce as one of its own hosts, so the one address the Amplify API publishes for an app's hosting leaves the emulator entirely.

  AWS: Smithy (services/service-com-amazonaws-amplify-amplify/smithy-model/com-amazonaws-amplify-amplify.json) models CreateApp -> POST /apps answering 200 with `app` (@required -> App); errors BadRequestException (400), UnauthorizedException (401), LimitExceededException (429), InternalFailureException (500), DependentServiceFailureException (503). `App$defaultDomain` is documented only as "The default domain for the Amplify app." and the model fixes no pattern on it, so the addressing contract is recorded behavior only: on AWS the value is a resolvable multi-label DNS hostname led by the app's own id (`<appId>.amplifyapp.com` in the recordings), and the address a client composes from it together with `Branch$displayName` ("This is used as the default domain prefix") -- `https://<displayName>.<defaultDomain>/` -- is answered by the party that published the site. The requirement is that the host the API hands a client be a host the serving party actually answers on; the concrete zone, labels, appId and port are per-environment values and are never part of the requirement.

  Emulator: the replayed CreateApp answers 200 and reports `$.app.defaultDomain` as `<appId>.amplifyapp.localhost` (in this replay `d1vpi6nlk4immf.amplifyapp.localhost`; the appId label is a per-run value). The replay flags it `host_not_own`: the announced host is not one of the emulator's own hosts, so a client that dials it, or that prefixes a branch label to it, reaches nothing. In the checkout the value is composed by `announced_default_domain`/`hosting_domain_of` as `<appId>.amplifyapp.<announced_zone>`, and the only name the published-name register ever resolves to a real address is `<displayName>.<defaultDomain>` for a branch that already exists AND already has hosting addresses; the app's domain itself -- the exact string CreateApp returns -- is answered `Nonexistent` (NXDOMAIN) by design, and at create time no branch exists at all, so nothing the response names is served. The only address the hosting edge is genuinely reachable at is the private path form `/_aws/amplify/<appId>/<displayName>`, which no AWS response names.

  Why: a client that reads `defaultDomain` straight out of CreateApp -- to dial the app's hosting, to compose a branch site address, to point a CNAME at it, or to put it in certificate/custom-domain configuration -- gets a name that resolves nowhere near the emulator, where AWS gives it a host its hosting edge answers on. Every hosting-plane behavior reachable only through that address (published bytes, 404 for an unpublished path, redirect and rewrite rules, custom headers, branch basic auth) is unobservable from the value the control plane published, and the divergence is latched: the domain is composed once at create time and persisted, so every later GetApp/ListApps/UpdateApp repeats the unreachable host.

  Fix: the hosting-edge addressing and name publication of this crate -- `announced_default_domain`/`hosting_domain_of`/`announced_zone` together with the published-name register and the edge that claims hosting requests -- must announce in `defaultDomain` a host the emulator registers and serves as one of its own (a per-resource listener for the app's hosting domain and for every `<displayName>.<defaultDomain>` it serves), so the host CreateApp returns routes back to the emulator that published it. File and line citations are under Traces.

  Traces: amplify-environment-variables-replace-semantics#task#1 (representative) and amplify-job-start-and-manage#setup#1, both CreateApp 200 with `$.app.defaultDomain: host_not_own`. Source in the checkout: services/service-com-amazonaws-amplify-amplify/src/state/hosting_address.rs:99-113 (`announced_default_domain` -> `hosting_domain_of` -> `<appId>.amplifyapp.<zone>`), :132-137 (`announced_zone`), :232-234 (`hosted_site_path`, the only reachable form), and services/service-com-amazonaws-amplify-amplify/src/state/published_names.rs:71-106 (only a branch host with non-empty `hosting_addresses` resolves to an address; the app domain itself is answered `Nonexistent`).

Related already-open issues, named for the fixer, none of which carries this fixture/step replay key: 20261230T011319Z-amplify-app-defaultdomain-is-announced-as-a-bare.md (same family, but describes the now-drifted bare-IP-literal value and carries only behavioral check ids), 20261121T032742Z-amplify-the-branch-hosting-host-composed-from-app.md (describes the drifted `<appId>.localhost` value, behavioral check id only), 20261111T130904Z-amplify-2-net-new-causes-app-defaultdomain-is--r2.md (describes the drifted `localhost:<port>` authority) and 20261109T143214Z-amplify-s3-every-s3-sourced-deployment-check-stops.md (same family under the amplify__s3 heading). An open issue that looks similar does not cover this wire step, so it is filed here with its own replay key.

## Evidence
Replay of simparity-wire-aws-v1 against the emulator (emulator_up: true, 171/182 steps passed, score 94.0%). One divergence cluster, verdict `mismatch`, not marked ALREADY FILED (empty `stub_path`) and not OWNED (empty `owned_by`):

  divergence_key: service=amplify|CreateApp|status=200->200|keys=$.app.defaultDomain
  fixture: amplify-environment-variables-replace-semantics, step task#1 (operation CreateApp)
  expected_status 200, actual_status 200
  detail: $.app.defaultDomain: host_not_own (expected '<shaped-not-asserted>', got 'd1vpi6nlk4immf.amplifyapp.localhost')
  affected (2): amplify-environment-variables-replace-semantics#task#1, amplify-job-start-and-manage#setup#1

Expected (AWS): CreateApp 200 with `app.defaultDomain` a resolvable hostname that the party publishing it answers on, led by the app's own id (recorded form `<appId>.amplifyapp.com`), such that `https://<displayName>.<defaultDomain>/` reaches the hosting edge -- 200 with the deployed bytes for a published path, 404 for a path the deployment does not contain.

Actual (emulator): CreateApp 200 with `app.defaultDomain` = `<appId>.amplifyapp.localhost`, a host the emulator announces but does not serve or register as its own; the app domain is explicitly answered as nonexistent by the published-name register, so nothing resolves at the only address the response publishes. The status (200) and the response shape match; the defect is confined to the announced host. The appId label (`d1vpi6nlk4immf`) and the emulator's port are per-run values and are not part of the requirement.

## Steps to Reproduce
1. Boot the emulator and replay the wire fixture amplify-environment-variables-replace-semantics, step task#1 (equivalently amplify-job-start-and-manage, step setup#1).
2. POST /apps (CreateApp) with a unique `name` (the fixtures also send environmentVariables; neither is relevant to the defect).
3. Read `$.app.defaultDomain` from the 200 response.
   Observed: `<appId>.amplifyapp.localhost` -- a host the emulator does not announce as one of its own, and one its own published-name register answers as nonexistent.
   Expected: a resolvable hostname served by the publisher of the value, led by the app's id (AWS recorded form `<appId>.amplifyapp.com`).
4. Resolve/dial that host, or compose `https://<displayName>.<defaultDomain>/` after CreateBranch + CreateDeployment + PUT zip + StartDeployment -> GetJob SUCCEED.
   Observed: the host is not one the emulator serves, so the request never reaches it.
   Expected: HTTP 200 with the deployed bytes for a published path; 404 for a path the deployment does not contain.
5. GetApp on the same appId repeats the same unreachable domain, since it is composed once at create time and persisted.
