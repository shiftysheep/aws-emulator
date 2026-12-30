Issue-Severity: HIGH
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplify.branch-display-name-is-the-served-host-prefix amplify.custom-rule-with-an-unsupported-status-is-rejected-and-serving-is-unchanged amplify.rewrite-rule-serves-target-content-and-not-found-rule-redirects-a-missing-file-to-its-page amplify.update-branch-rejects-a-multi-line-display-name-and-keeps-serving-the-old-prefix
Issue-Shape-Id: com.amazonaws.amplify#Amplify
Issue-Key: amplify.branch-display-name-is-the-served-host-prefix|run#21|PublishedUrlRejected|display_url = ctx.endpoint_url(f"https://{display_name}.{domain}/")
Issue-Key: amplify.custom-rule-with-an-unsupported-status-is-rejected-and-serving-is-unchanged|_site_url#6|PublishedUrlRejected|return ctx.endpoint_url(f"{label}.{domain}") + "/"
Issue-Key: amplify.rewrite-rule-serves-target-content-and-not-found-rule-redirects-a-missing-file-to-its-page|_site_url#6|PublishedUrlRejected|return ctx.endpoint_url(f"{label}.{domain}") + "/"
Issue-Key: amplify.update-branch-rejects-a-multi-line-display-name-and-keeps-serving-the-old-prefix|run#21|PublishedUrlRejected|first_url = ctx.endpoint_url(f"https://{first_name}.{domain}/")
Issue-Finder-Service: com.amazonaws.amplify#Amplify
Issue-Trace-Services: com.amazonaws.amplify#Amplify
Issue-Commit: 03b7091be2a34bd78576f8e915c6be57681ec87d

# amplify: App.defaultDomain is announced as a bare IP literal, so every branch hosting host composes to <displayName>.<ip> — a name under an address literal no resolver answers

> _Note: this issue was identified against the code base at commit `03b7091be2a34bd78576f8e915c6be57681ec87d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
GetApp

## Description
Cause 1 of 1: the address Amplify's own response members tell a client to compose for a branch's site — `https://<Branch$displayName>.<App$defaultDomain>/` — comes out as a DNS label parented on an IP ADDRESS LITERAL, because the emulator announces `App$defaultDomain` as the bare host of the endpoint it answered the create at (an address literal such as `127.0.0.1`). A name whose parent is an address literal is not a resolvable name at all, so the entire branch hosting data plane is unreachable at the only address the API publishes for it, and four behavioral checks stop at their first GET of that URL before they can exercise the behavior they were written for (display-name-as-host-prefix, custom-rule status rejection, rewrite/404 rules, multi-line display-name rejection).

  AWS: Smithy (services/service-com-amazonaws-amplify-amplify/smithy-model/com-amazonaws-amplify-amplify.json) models GetApp -> GET /apps/{appId} answering 200 with `app` (@required -> App), and GetBranch -> GET /apps/{appId}/branches/{branchName} answering 200 with `branch` (@required -> Branch). `App$defaultDomain` is documented "The default domain for the Amplify app." and `Branch$displayName` (@required, DisplayName @length 0..255) "The display name for the branch. This is used as the default domain prefix." The model fixes no pattern on either member, so the addressing contract is recorded behavior only: on AWS `defaultDomain` is a multi-label DNS HOSTNAME led by the app's own id (`<appId>.amplifyapp.com` in the recordings), and `<displayName>.<defaultDomain>` is a resolvable host that Amplify's hosting edge answers — after a SUCCEED deployment a GET of `/` returns the published bytes with HTTP 200, a path the deployment does not contain answers 404, a branch with basic auth answers 401 with a `WWW-Authenticate: Basic` challenge, and a redirect rule answers its modeled status with the target `Location`. The requirement is that the address the API hands a client be a resolvable host the serving party answers on; the concrete labels, zone and port are per-environment values and are never the requirement.

  Emulator: `App$defaultDomain` is filled from `announced_default_domain`, which is the port-free HOST of the emulator's own front-door endpoint — in this replay the loopback address literal, so `defaultDomain` == `127.0.0.1`. GetBranch reports `displayName` as the branch's label, so a client composing the documented address builds `https://<displayName>.127.0.0.1/` and the call is refused before a request is even sent: `simparity.published.PublishedUrlRejected: endpoint_url was given https://<displayName>.127.0.0.1/ (published by the emulator or built by the check): its host is a name under an IP address, which no resolver answers; a customer of the emulator needs http(s)://127.0.0.1:<port>/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener`. (In that message the fixed text is the whole sentence; the display-name label, the address literal and the port are values taken from the request and from this run's environment, not part of the requirement.) The crate even defines `HOSTING_DOMAIN_LABEL = "amplifyapp"` for this purpose and never uses it in the announced value; the only address the hosting edge is actually reachable at is the private path form `/_aws/amplify/<appId>/<displayName>` (`hosted_site_path`), which no AWS response ever names.

  Why: a client that follows the two members AWS documents for composing a site address gets a name that cannot be resolved — a DNS/connection failure where AWS returns 200 with the published page. Every hosting behavior reachable only through that address is unobservable: published bytes, 404 for an unpublished path, redirect and rewrite rules, custom headers, and branch basic auth. A client that parses `defaultDomain` to recover the appId also gets nothing, since an address literal carries no appId label.

  Fix: the hosting-edge addressing of this crate — `announced_default_domain` / `hosted_branch_host` / `hosted_site_host` in src/state/hosting_address.rs together with the published-name register (`src/state/published_names.rs`) and the edge that claims hosting requests in src/service.rs — must announce `defaultDomain` as a resolvable multi-label hostname led by the app's id, never an address literal, and must register every `<displayName>.<defaultDomain>` host it serves as one of the emulator's own hosts (a per-resource listener) so that composed address routes back to the emulator that published it.

  Traces: amplify.branch-display-name-is-the-served-host-prefix (https://sim2real-site-<suffix>.127.0.0.1/), amplify.custom-rule-with-an-unsupported-status-is-rejected-and-serving-is-unchanged (https://site.127.0.0.1), amplify.rewrite-rule-serves-target-content-and-not-found-rule-redirects-a-missing-file-to-its-page (https://live.127.0.0.1), amplify.update-branch-rejects-a-multi-line-display-name-and-keeps-serving-the-old-prefix (https://sim2real-first-<suffix>.127.0.0.1/).

Related already-open issues, named for the fixer, none of which carries any of these four check ids: 20261121T032742Z-amplify-the-branch-hosting-host-composed-from-app.md (same family, but describes the now-drifted `<appId>.localhost` value and carries only amplify.manual-deployment-job-runs-two-hosting-steps-and-pads-the-job-arn), 20261111T130904Z-amplify-2-net-new-causes-app-defaultdomain-is--r2.md (describes the drifted `localhost:<port>` authority and owns six other amplify checks), 20261109T143214Z-amplify-s3-every-s3-sourced-deployment-check-stops.md (same family under the amplify__s3 heading only), and the wire-corpus 20261229T225532Z-amplify-createapp-publishes-a-bare-ip-literal-as.md (CreateApp's defaultDomain shape, no behavioral replay key). An open issue that looks similar does not cover these checks, so they are filed here with their own replay keys.

## Evidence
Behavioral suite: 43/61 passed; these four amplify checks are [mismatch] and are not marked ALREADY FILED or OWNED.

[mismatch] amplify.branch-display-name-is-the-served-host-prefix
  simparity.published.PublishedUrlRejected: endpoint_url was given https://sim2real-site-ee1276f21107.127.0.0.1/ (published by the emulator or built by the check): its host is a name under an IP address, which no resolver answers; a customer of the emulator needs http(s)://127.0.0.1:42857/<resource path>, or http(s)://<own host>:<port>/<path> on a per-resource listener

[mismatch] amplify.custom-rule-with-an-unsupported-status-is-rejected-and-serving-is-unchanged
  ... endpoint_url was given https://site.127.0.0.1 ... its host is a name under an IP address, which no resolver answers ... (port 35969)

[mismatch] amplify.rewrite-rule-serves-target-content-and-not-found-rule-redirects-a-missing-file-to-its-page
  ... endpoint_url was given https://live.127.0.0.1 ... (port 40797)

[mismatch] amplify.update-branch-rejects-a-multi-line-display-name-and-keeps-serving-the-old-prefix
  ... endpoint_url was given https://sim2real-first-95371f65cbf6.127.0.0.1/ ... (port 33681)

All four build the URL exactly as a client would, from the API's own output: `domain = get_app(appId)['app']['defaultDomain']; display = get_branch(appId, branch)['branch']['displayName']; url = f"https://{display}.{domain}/"`. The branch labels (sim2real-site-ee1276f21107, site, live, sim2real-first-95371f65cbf6) and the ports are per-run values; the defect is that `defaultDomain` is an address literal, so the composed host is a label parented on an IP and resolves nowhere.

Expected (AWS): `defaultDomain` is a resolvable, appId-led, multi-label hostname, and `https://<displayName>.<defaultDomain>/<path>` is answered by the party that published the site — HTTP 200 with the deployed bytes byte-for-byte for a published path, 404 for a path the deployment does not contain, 401 + `WWW-Authenticate: Basic` for a basic-auth branch, and a rule's modeled status with its `Location` for a redirect.

Actual (emulator): `defaultDomain` == the emulator's bare listen host (an IP address literal), so the composed address is rejected as unresolvable and no hosting request reaches the emulator at all.

Source: services/service-com-amazonaws-amplify-amplify/src/state/hosting_address.rs:99-101 (`announced_default_domain` -> `host_only(&served_emulator_authority(ctx))`), :114-120 (`served_emulator_authority`), :150-152 (`hosted_branch_host` composes `<displayName>.<defaultDomain>` only to COMPARE an inbound Host), :197-199 (`hosted_site_path`, the only reachable form), and :66 (`HOSTING_DOMAIN_LABEL = "amplifyapp"`, defined but not used by the announced value).

## Steps to Reproduce
1. app_id = amplify.create_app(name=<unique>)['app']['appId']
2. amplify.create_branch(appId=app_id, branchName='site')
3. dep = amplify.create_deployment(appId=app_id, branchName='site'); PUT a zip containing index.html to dep['zipUploadUrl']; amplify.start_deployment(appId=app_id, branchName='site', jobId=dep['jobId']); poll amplify.get_job until summary.status == 'SUCCEED'.
4. domain = amplify.get_app(appId=app_id)['app']['defaultDomain']
   Observed: a bare IP address literal (the emulator's listen host), e.g. '127.0.0.1'.
   Expected: a resolvable appId-led multi-label hostname.
5. display = amplify.get_branch(appId=app_id, branchName='site')['branch']['displayName'] -> 'site'
6. GET https://{display}.{domain}/
   Observed: the host is a DNS label parented on an IP address literal; no resolver answers it, so the GET never reaches the emulator.
   Expected: HTTP 200 with the deployed index.html bytes; a path the deployment does not contain answers 404; with enableBasicAuth the same address answers 401 with a Basic challenge; a redirect rule answers its status with the target Location.

Replay: run_behavioral_suite and re-run amplify.branch-display-name-is-the-served-host-prefix, amplify.custom-rule-with-an-unsupported-status-is-rejected-and-serving-is-unchanged, amplify.rewrite-rule-serves-target-content-and-not-found-rule-redirects-a-missing-file-to-its-page, amplify.update-branch-rejects-a-multi-line-display-name-and-keeps-serving-the-old-prefix.
