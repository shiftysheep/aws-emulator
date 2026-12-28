Issue-Source: trace-sweep-divergence
Issue-Trace: wafv2-api-key-lifecycle
Issue-Step: task#2
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: wafv2-api-key-lifecycle wafv2-delete-apikey-nonexistent-rejected wafv2-list-api-keys-limit-and-marker-length-edges wafv2-list-api-keys-unissued-next-marker-rejected wafv2-challenge-javascript-sdk-injection-accepted-and-read-back
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2|ListAPIKeys|2xx->2xx|$.ApplicationIntegrationURL
Issue-Key: wafv2|GetWebACL|2xx->2xx|$.ApplicationIntegrationURL
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: af0577655c95c30e3c8e4976a6eec3fe8c408b6d

# wafv2 publishes ApplicationIntegrationURL on the public captcha-sdk.awswaf.com host the emulator does not serve

> _Note: this issue was identified against the code base at commit `af0577655c95c30e3c8e4976a6eec3fe8c408b6d`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAPIKeys

## Description
2 net-new causes, one root fault: every wafv2 response member that carries the WAF client-application integration URL is rendered as a public AWS CAPTCHA/Challenge SDK hostname (`https://<hex>.<region>.captcha-sdk.awswaf.com/<hex>/`) rather than as an address on the authority the emulator itself answers on. The replay checker classes both as `host_not_own`: the emulator announced an endpoint other than the one it is reached on, so the announced URL resolves to nothing (or, worse, off to the real internet) for any client that follows it.

Cause 1 of 2 — ListAPIKeys.ApplicationIntegrationURL (fixture `wafv2-api-key-lifecycle`, step `task#2`; same cluster also covers `wafv2-delete-apikey-nonexistent-rejected#task#1`, `#task#3`, `wafv2-list-api-keys-limit-and-marker-length-edges#task#3`, `wafv2-list-api-keys-unissued-next-marker-rejected#task#2`).
AWS: Smithy: ListAPIKeysResponse.ApplicationIntegrationURL — "The CAPTCHA application integration URL, for use in your JavaScript implementation." The model constrains neither host nor shape, so this is recorded behavior only: against real AWS the member is an `https://` URL on an AWS-operated CAPTCHA SDK host that actually serves the integration JavaScript, and the recording shows the client fetching it. Status 200 in both the recording and the emulator — the divergence is the value only.
Emulator: returns 200 with `ApplicationIntegrationURL` = `https://<hex>.<region>.captcha-sdk.awswaf.com/<hex>/` — a hostname in the real `awswaf.com` zone that this emulator does not serve and cannot be reached at. The per-run hex prefix and the recorded prefix differing is NOT the finding (that value is generated per environment); the finding is that the announced authority is not the emulator's own.
Why: a client that does what the field is for — load the integration JavaScript from that URL — leaves the emulator entirely. In a sealed test environment the fetch fails name resolution; where egress exists it reaches production AWS. Either way the CAPTCHA/Challenge integration path can never be exercised against the emulator, even though ListAPIKeys reports success.
Fix: the wafv2 ListAPIKeys handler's response construction, specifically the shared application-integration-URL builder it uses — it must compose the URL from the emulator's own serving authority (the data listener the request arrived on) instead of a hard-coded `captcha-sdk.awswaf.com` template, keeping the path shape (`/<integration-id>/`) AWS uses.

Cause 2 of 2 — GetWebACL.ApplicationIntegrationURL (fixture `wafv2-challenge-javascript-sdk-injection-accepted-and-read-back`, step `task#2`).
AWS: Smithy: GetWebACLResponse.ApplicationIntegrationURL — "The URL to use in SDK integrations with Amazon Web Services managed rule groups... This is only populated if you are using a rule group in your web ACL that integrates with your applications in this way." Recorded behavior only as to the value; the recording asserts the member's shape rather than a literal (expected `<shaped-not-asserted>`), i.e. it must be a reachable integration URL. Status 200.
Emulator: returns 200 with `https://<hex>.<region>.captcha-sdk.awswaf.com/<hex>/`, again an authority the emulator does not serve, after a web ACL was created with Challenge/CAPTCHA JavaScript-SDK injection enabled and read back.
Why: the whole point of this step is that the web ACL opts into SDK integration and the caller then loads the SDK from the published URL. A client relying on AWS's behavior gets a URL it cannot fetch from, so the injected-SDK flow dead-ends while GetWebACL still reports the ACL as integration-enabled.
Fix: same component as cause 1 — the integration-URL builder consumed by the wafv2 GetWebACL handler's response construction; both members must be derived from the request's own host, so one correction covers both call sites.

Neither cause is covered by an existing open issue. Related but distinct, and named here only so a fixer can recognise the family: `20261212T013800Z-elbv2-wafv2-reopens-the-alb-s-published-dnsname` and `20261223T183118Z-cloudfront-wafv2-createdistribution-publishes-distribution-domainname-as-the` report the same class of fault (a published address the emulator does not serve) for elbv2 DNSName and cloudfront DomainName; `20261125T052443Z-cloudfront-s3-wafv2-the-web-acl-at-the` is blocked by it at the edge. None of them touches wafv2's ApplicationIntegrationURL.

## Evidence
Replay of simparity-wire-aws-v1 (142 fixtures, 796 steps, 769 passed, score 96.6%).

Cause 1 — wafv2 ListAPIKeys, fixture `wafv2-api-key-lifecycle` step `task#2`, expected status 200, actual 200:
  $.ApplicationIntegrationURL: host_not_own (expected 'https://d1bdd7b0ad06.us-west-2.captcha-sdk.awswaf.com/d1bdd7b0ad06/', got 'https://aa730e0b0523.us-west-2.captcha-sdk.awswaf.com/aa730e0b0523/')
  affected_count 5: wafv2-api-key-lifecycle#task#2, wafv2-delete-apikey-nonexistent-rejected#task#1, wafv2-delete-apikey-nonexistent-rejected#task#3, wafv2-list-api-keys-limit-and-marker-length-edges#task#3, wafv2-list-api-keys-unissued-next-marker-rejected#task#2
  owned_by: (none), stub_path: (none)
  The differing hex prefix is a per-run generated id and is not the requirement; the flagged defect is the `captcha-sdk.awswaf.com` authority, which is not the emulator's.

Cause 2 — wafv2 GetWebACL, fixture `wafv2-challenge-javascript-sdk-injection-accepted-and-read-back` step `task#2`, expected status 200, actual 200:
  $.ApplicationIntegrationURL: host_not_own (expected '<shaped-not-asserted>', got 'https://aa730e0b0523.us-east-1.captcha-sdk.awswaf.com/aa730e0b0523/')
  affected_count 1; owned_by: (none), stub_path: (none)
  Expected is shape-asserted, so no literal value is required — only that the announced host be one the emulator answers on.

Emulator health at replay time: /__admin/health answered 200 and the :35379 data listener accepts, so the emulator was serving and the announced authority was reachable-by-construction for every other field.

## Steps to Reproduce
1. git clone the repo and boot the emulator built from it.
2. Replay fixture `wafv2-api-key-lifecycle` and inspect step `task#2` (wafv2 ListAPIKeys): read `ApplicationIntegrationURL` from the 200 response. It comes back as `https://<hex>.<region>.captcha-sdk.awswaf.com/<hex>/` — a host in the real awswaf.com zone, not the emulator's own listener authority. Attempting to fetch that URL does not reach the emulator.
3. Replay fixture `wafv2-challenge-javascript-sdk-injection-accepted-and-read-back` and inspect step `task#2` (wafv2 GetWebACL) on a web ACL created with Challenge JavaScript-SDK injection enabled: `ApplicationIntegrationURL` in the 200 response is likewise a `captcha-sdk.awswaf.com` host the emulator does not serve.
4. Expected after the fix: both members are URLs whose authority is the emulator's own data listener (the host:port the request was made to), keeping AWS's `/<integration-id>/` path shape, so a client can actually load the integration SDK from the advertised URL.
