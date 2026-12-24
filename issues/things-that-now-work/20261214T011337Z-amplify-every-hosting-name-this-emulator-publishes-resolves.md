Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: amplify.branch-default-domain-a-query-answers-the-hosting-addresses amplify.subdomain-cname-resolves-to-the-distribution-and-an-unconfigured-prefix-is-rejected-with-nxdomain
Issue-Shape-Id: com.amazonaws.amplify#Amplify
Issue-Key: amplify.branch-default-domain-a-query-answers-the-hosting-addresses|run#21|AssertionError|assert not bad, f"the branch domain resolved to non-public addresses {bad!r} among {addrs!r}"
Issue-Key: amplify.subdomain-cname-resolves-to-the-distribution-and-an-unconfigured-prefix-is-rejected-with-nxdomain|run#29|AssertionError|assert not bad, f"{target!r} resolved to non-public addresses {bad!r} among {addrs!r}"
Issue-Finder-Service: com.amazonaws.amplify#Amplify
Issue-Trace-Services: com.amazonaws.amplify#Amplify
Issue-Commit: 06f91fe2044452ba6efd78881a3dfbd7fa393634

# amplify: every hosting name this emulator publishes resolves to a non-routable loopback address, so both DNS checks of the hosting plane fail on the address class of the A records

> _Note: this issue was identified against the code base at commit `06f91fe2044452ba6efd78881a3dfbd7fa393634`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
CreateApp

## Description
Cause 1 of 1: the names the amplify crate publishes for an app's hosting — the branch default domain `<displayName>.<appId>.amplifyapp.<zone>` and the CNAME target a domain association hands out for a configured subdomain prefix — are answered by this emulator's resolvers with A records carrying the loopback address 127.0.0.1, which is not a globally routable address. Both failing checks resolve a published hosting name through a Lambda-hosted DNS forwarder, follow the CNAME chain the answer carries, and then assert that the addresses at the end of the chain are public; both get `['127.0.0.1']`.

  AWS: Smithy (services/service-com-amazonaws-amplify-amplify/smithy-model/com-amazonaws-amplify-amplify.json) models `App$defaultDomain` -> `DefaultDomain` (string, @length 1..1000), documented "The default domain for the Amplify app.", and `Branch$displayName` documented "The display name for the branch. This is used as the default domain prefix."; for a custom domain, `SubDomain$dnsRecord` (@required, `DNSRecord`, @length 0..1000) is documented "The DNS record for the subdomain." and is returned by GetDomainAssociation as `<prefix> CNAME <target>`. The model fixes no addressing rule, so the resolution behaviour is recorded behaviour only: on AWS the branch default domain and the subdomain CNAME target are names in a zone AWS serves publicly, and resolving either ends at A records that are GLOBALLY ROUTABLE unicast addresses of the hosting edge (the distribution the association's target names). The requirement is the CLASS of the answered addresses — public, routable, and distinct — not any particular address: the concrete octets are per-environment values and are never the requirement.
  Emulator: the resolver answers the published hosting names with a single A record whose address is the loopback address. `services/service-com-amazonaws-amplify-amplify/src/state/hosting_address.rs` `announced_hosting_addresses` reads the authority the emulator answered the create at, parses its host as an `IpAddr` and falls back to `Ipv4Addr::LOCALHOST`, returning exactly that one address as "the addresses this emulator serves an app's sites at"; those are the addresses published into the register the emulator's resolvers answer from (`super::published_names`), under the zone `announced_default_domain` composes (`<appId>.amplifyapp.<zone>`, where the zone is the RFC 6761 loopback name `localhost`). Replay observes `AssertionError: the branch domain resolved to non-public addresses ['127.0.0.1'] among ['127.0.0.1']` for the branch default domain, and `AssertionError: 'dns<...>.d<appId>.amplifyapp.localhost.' resolved to non-public addresses ['127.0.0.1'] among ['127.0.0.1']` for the CNAME target a domain association published (the labels and the app id are per-run values; the loopback address is not).
  Why: a client that is handed `App$defaultDomain` or a `SubDomain$dnsRecord` does more than dial it — it resolves the name and copies the answer into infrastructure of its own: an A/ALIAS record in its own zone, a health check, an allow-list, a certificate validation workflow, or a check that the hosting edge is not pointing at something local. Every one of those treats a loopback answer as a misconfigured or hijacked delegation: a CNAME in a customer zone that chains to a name answering 127.0.0.1 sends that customer's visitors to their own machine, and any client that validates the answer (as both of these checks do) concludes the app is not published at all. It also makes the published hosting plane indistinguishable from an unconfigured one, since 127.0.0.1 is what a resolver that knows nothing about Amplify would be made to answer.
  Fix: the published hosting addresses in this crate's hosting-address state — `announced_hosting_addresses` in src/state/hosting_address.rs, together with the register it publishes into (src/state/published_names) and the zone `announced_default_domain` writes the names in — must answer a hosting name with addresses of the class AWS answers with (routable unicast, not loopback and not otherwise non-global), while still resolving to the endpoint this emulator serves those sites at. Do not special-case the assertion in the handler: it is the published address set and the zone it is published under that diverge.
  Traces: amplify.branch-default-domain-a-query-answers-the-hosting-addresses (A query for `<branch>.<defaultDomain>`), amplify.subdomain-cname-resolves-to-the-distribution-and-an-unconfigured-prefix-is-rejected-with-nxdomain (A query for `www.<custom domain>` following the published CNAME). Both reached the address assertion, so everything before it — the recursive reply, the echoed question, the CNAME chain starting with the published target, and the owners staying inside the chain — already matches.

Related but not covering this: the open issues 20261111T130904Z-amplify-2-net-new-causes-app-defaultdomain-is--r2.md and 20261121T032742Z-amplify-the-branch-hosting-host-composed-from-app.md describe the branch hosting HOST not being announced as one of the emulator's own hosts (an HTTP reachability refusal before any request is sent), and 20261109T143214Z-amplify-s3-every-s3-sourced-deployment-check-stops.md carries the same family under the `amplify__s3` heading. None of them carries these two check ids and none describes the ADDRESS CLASS the resolver answers a published hosting name with, which is what fails here — these two checks get a successful, correctly shaped DNS answer and fail only on its contents.

## Evidence
Both failures are the emulator's own DNS answers, obtained by sending one recursion-desired A query through the forwarder function to the resolver named in /etc/resolv.conf, then following the CNAME chain in the reply.

[mismatch] amplify.branch-default-domain-a-query-answers-the-hosting-addresses
  check line 325: `assert not bad, f"the branch domain resolved to non-public addresses {bad!r} among {addrs!r}"`
  -> `AssertionError: the branch domain resolved to non-public addresses ['127.0.0.1'] among ['127.0.0.1']`
  Queried: `<branch>.<app['defaultDomain']>.` after a SUCCEED manual deployment. Reply: rcode 0, QR+RA set, question echoed, one A record. Expected: the addresses the chain ends at are all `ipaddress.ip_address(a).is_global`, distinct, with non-zero TTLs. Observed: a single loopback address.

[mismatch] amplify.subdomain-cname-resolves-to-the-distribution-and-an-unconfigured-prefix-is-rejected-with-nxdomain
  check line 372: `assert not bad, f"{target!r} resolved to non-public addresses {bad!r} among {addrs!r}"`
  -> `AssertionError: 'dns7cfcb0f83a42.d3adsjnhox5ufr.amplifyapp.localhost.' resolved to non-public addresses ['127.0.0.1'] among ['127.0.0.1']`
  CreateDomainAssociation with subDomainSettings=[{prefix: 'www', branchName: <branch>}]; GetDomainAssociation returned `www CNAME <target>`; the chain from `www.<domain>.` does start with that target (that assertion passed), and the target's A record is loopback. The host labels `dns7cfcb0f83a42` / `d3adsjnhox5ufr` are per-run values; the loopback address and the `.localhost` zone are not.

Source: services/service-com-amazonaws-amplify-amplify/src/state/hosting_address.rs:115-134 — `announced_hosting_addresses` parses the served authority's host and returns `vec![address]`, with `.unwrap_or(IpAddr::V4(Ipv4Addr::LOCALHOST))`; hosting_address.rs:92-100 — `announced_default_domain` composes `<appId>.amplifyapp.<zone>` where the zone is the loopback name the shared `announced_zone_of_authority` yields for an emulator reached at an address (module docs, lines 18-27, state this explicitly).

## Steps to Reproduce
Branch default domain:
1. app = amplify.create_app(name=<unique>, platform='WEB')['app']; app_id = app['appId'].
2. amplify.create_branch(appId=app_id, branchName=<branch>, stage='PRODUCTION').
3. dep = amplify.create_deployment(appId=app_id, branchName=<branch>); PUT a zip containing index.html to dep['zipUploadUrl']; amplify.start_deployment(appId=app_id, branchName=<branch>, jobId=dep['jobId']); poll get_job until summary.status == 'SUCCEED'.
4. Send an A query for `<branch>.<app['defaultDomain']>.` to the resolver this emulator serves (the nameserver in a Lambda function's /etc/resolv.conf), over TCP, recursion desired.
   Observed: rcode 0 with a single A record holding 127.0.0.1 (not globally routable).
   Expected: the chain from the queried name ends at one or more globally routable unicast A records (no loopback, no other non-global address), each distinct and with a non-zero TTL.

Custom-domain subdomain:
1. app_id = amplify.create_app(name=<unique>)['app']['appId']; amplify.create_branch(appId=app_id, branchName=<branch>).
2. amplify.create_domain_association(appId=app_id, domainName=<label>.<delegated apex>, subDomainSettings=[{'prefix':'www','branchName':<branch>}]).
3. Poll amplify.get_domain_association until subDomains[0]['dnsRecord'] is returned; split it into `www CNAME <target>`.
4. Send an A query for `www.<domainName>.` to the emulator's resolver and follow the CNAME chain.
   Observed: the chain reaches <target> and <target> answers A 127.0.0.1.
   Expected: <target> answers one or more globally routable unicast A records.

Replay: run_behavioral_suite and re-run the two checks named in trace_ids.
