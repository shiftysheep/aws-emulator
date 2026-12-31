Issue-Severity: MEDIUM
Issue-Corpus: simparity-behavioral-aws-v1
Issue-Corpus-Kind: behavioral
Issue-Trace-Ids: wafv2.captcha-integration-url-from-list-api-keys-serves-the-captcha-script wafv2.integration-url-published-while-targeted-bot-control-is-in-the-acl-and-serves-the-challenge-script
Issue-Shape-Id: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Key: wafv2.captcha-integration-url-from-list-api-keys-serves-the-captcha-script|run#11|AssertionError|assert re.fullmatch(url_form, published), (
Issue-Key: wafv2.integration-url-published-while-targeted-bot-control-is-in-the-acl-and-serves-the-challenge-script|run#15|AssertionError|assert re.fullmatch(url_form, published), (
Issue-Finder-Service: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Trace-Services: com.amazonaws.wafv2#AWSWAF_20190729
Issue-Commit: 93f4c1742856112ba8f60ae2ba317130fb6f217a

# wafv2: 2 causes — ApplicationIntegrationURL is published as the emulator's bare host:port, dropping the AWS integration-URL grammar (captcha-sdk host for ListAPIKeys, sdk host + two-segment path for GetWebACL)

> _Note: this issue was identified against the code base at commit `93f4c1742856112ba8f60ae2ba317130fb6f217a`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListAPIKeys

## Description
Two net-new causes in one component: the wafv2 application-integration-URL builder. Both members that publish a WAF client-application integration URL are now rendered as nothing but the emulator's own serving authority plus the integration id (`https://<host>:<port>/<id>/`), i.e. the AWS URL grammar — the per-integration hex label, the region label, and the SDK host label (`captcha-sdk` / `sdk`) — has been dropped entirely. This is the opposite overshoot of the open wire issue 20261227T125036Z-wafv2-publishes-applicationintegrationurl-on-the-public-captcha-sdk.md, which required the authority be one the emulator serves; neither issue covers the other, and both can be satisfied at once, because the behavioral checks constrain only the LABEL STRUCTURE and leave the registrable domain free (`[a-z0-9.-]+`), so the emulator may keep serving on its own domain while composing `https://<hex>.<region>.captcha-sdk.<its-own-domain>/<hex>/`. Name that issue in the fix, do not close it with this one.

Cause 1 of 2 — ListAPIKeys.ApplicationIntegrationURL has no CAPTCHA-SDK host form. Failing check: wafv2.captcha-integration-url-from-list-api-keys-serves-the-captcha-script.
AWS: Smithy: ListAPIKeysResponse.ApplicationIntegrationURL — "The CAPTCHA application integration URL, for use in your JavaScript implementation." The model constrains no host or path, so the grammar is recorded behavior only: the published URL is an https URL whose authority is `<integration-hex>.<region>.captcha-sdk.<domain>` and whose path is a single `/<integration-hex>/` segment, from which the client loads `jsapi.js` (the CAPTCHA JavaScript API, per https://docs.aws.amazon.com/waf/latest/developerguide/waf-js-captcha-api.html). Fixed parts of the form: the literal label `captcha-sdk`, the region label, and the trailing slash; variable parts: the minted integration id (appearing as both the leading host label and the path segment) and the domain suffix, which is the serving environment's own. Status 200.
Emulator: ListAPIKeys answers 200 with `ApplicationIntegrationURL` of form `https://<host>:<port>/<id>/` — the bare data-listener authority, with no hex host label, no region label and no `captcha-sdk` label. The specific host and port in a run are environmental and are NOT the finding; the missing label structure is.
Why: a client that does what the member exists for cannot tell which CAPTCHA SDK endpoint it was handed, and any consumer that parses the published URL (to derive the integration id, the region, or to pin the SDK host) gets a value that matches no AWS form, while ListAPIKeys still reports success.
Fix: the ListAPIKeys handler's response construction, specifically the shared application-integration-URL builder it calls — compose host labels `<integration-hex>.<region>.captcha-sdk.` in front of the emulator's own serving domain, and keep the single `/<integration-hex>/` path segment.

Cause 2 of 2 — GetWebACL.ApplicationIntegrationURL has neither the `sdk` host form nor the two-segment path. Failing check: wafv2.integration-url-published-while-targeted-bot-control-is-in-the-acl-and-serves-the-challenge-script.
AWS: Smithy: GetWebACLResponse.ApplicationIntegrationURL — "The URL to use in SDK integrations with Amazon Web Services managed rule groups... This is only populated if you are using a rule group in your web ACL that integrates with your applications in this way." Recorded behavior only as to the grammar: when a TARGETED-level Bot Control managed rule group is in the web ACL, GetWebACL publishes an https URL of the form `https://<hex>.<region>.sdk.<domain>/<hex>/<hex>/` — note the host label is `sdk`, not `captcha-sdk`, and the path carries TWO id segments — from which the client loads `challenge.js` (the intelligent-threat SDK defining AwsWafIntegration, per https://docs.aws.amazon.com/waf/latest/developerguide/waf-js-challenge-api.html). Fixed parts: the literal label `sdk`, the region label, the two path segments and the trailing slash; variable parts: the minted ids and the domain. Status 200.
Emulator: GetWebACL does correctly withhold the member for a rule-less ACL and for Bot Control at COMMON, and does publish it once TARGETED Bot Control is added (those legs pass), but the published value has the form `https://<host>:<port>/<id>/<id>/` — the bare authority with no hex label, no region label and no `sdk` label.
Why: the step's whole purpose is that the ACL opts into the intelligent-threat SDK and the caller then loads the SDK from the advertised URL; a client relying on AWS's form cannot recognise the URL as a WAF SDK endpoint or extract the ACL/integration ids from it.
Fix: the same shared integration-URL builder, consumed by the GetWebACL handler's response construction — it must emit the challenge/`sdk` grammar (host labels `<hex>.<region>.sdk.` plus the emulator's own domain, two-segment path) distinctly from the CAPTCHA/`captcha-sdk` grammar of cause 1.

Not asserted either way by this run: both checks stop at the URL-form assertion before fetching `jsapi.js` / `challenge.js`, so whether those scripts are served as `application/javascript` and define `AwsWafCaptcha` / `AwsWafIntegration` is untested here — the harness rewrites the published URL's authority to the emulator endpoint before fetching, so serving the script is still required once the form is right.

Traces: wafv2.captcha-integration-url-from-list-api-keys-serves-the-captcha-script, wafv2.integration-url-published-while-targeted-bot-control-is-in-the-acl-and-serves-the-challenge-script.

## Evidence
Behavioral suite simparity-behavioral-aws-v1: 349/383 passed; these are the only two surviving failures after already-filed and owned clusters were skipped.

Cause 1 — [mismatch] wafv2.captcha-integration-url-from-list-api-keys-serves-the-captcha-script:
  AssertionError: ListAPIKeys published an integration URL of form 'https://127.0.0.1:37721/<id>/', not https://<id>.us-west-2.captcha-sdk.<domain>/<id>/
  (check asserts re.fullmatch(r"https://[0-9a-f]+\.<region>\.captcha-sdk\.[a-z0-9.-]+/[0-9a-f]+/", published); the host:port shown is this run's listener and is not the requirement — the absent `<hex>.<region>.captcha-sdk.` labels are.)
  Preceding legs passed: CreateAPIKey returned a 1..2048-character whitespace-free key and GetDecryptedAPIKey returned the single token domain it was minted for.

Cause 2 — [mismatch] wafv2.integration-url-published-while-targeted-bot-control-is-in-the-acl-and-serves-the-challenge-script:
  AssertionError: the web ACL published an integration URL of form 'https://127.0.0.1:36983/<id>/<id>/', not https://<id>.us-west-2.sdk.<domain>/<id>/<id>/
  (check asserts re.fullmatch(r"https://[0-9a-f]+\.<region>\.sdk\.[a-z0-9.-]+/[0-9a-f]+/[0-9a-f]+/", published).)
  Preceding legs passed: CreateWebACL returned a UUID Id; GetWebACL omitted ApplicationIntegrationURL for a rule-less ACL and for Bot Control at InspectionLevel COMMON, and populated it after the rule was updated to InspectionLevel TARGETED.

Both values carry only the emulator's data-listener authority, so the divergence is structural and reproduces in any environment, independent of host, port and minted ids.

## Steps to Reproduce
1. Clone the repo and boot the emulator built from it.
2. Cause 1: `CreateAPIKey(Scope=REGIONAL, TokenDomains=["<some>.example.com"])`, then `ListAPIKeys(Scope=REGIONAL)` and read `ApplicationIntegrationURL`. Observed: `https://<host>:<port>/<hex>/`. Expected: an https URL matching `https://<hex>.<region>.captcha-sdk.<domain>/<hex>/`, the domain being the emulator's own serving domain.
3. Cause 2: `CreateWebACL(Scope=REGIONAL, DefaultAction=Allow, Rules=[])`; confirm `GetWebACL` omits `ApplicationIntegrationURL`; `UpdateWebACL` with one rule whose Statement is `ManagedRuleGroupStatement{VendorName:AWS, Name:AWSManagedRulesBotControlRuleSet, ManagedRuleGroupConfigs:[{AWSManagedRulesBotControlRuleSet:{InspectionLevel:TARGETED}}]}`; call `GetWebACL` again and read `ApplicationIntegrationURL`. Observed: `https://<host>:<port>/<hex>/<hex>/`. Expected: an https URL matching `https://<hex>.<region>.sdk.<domain>/<hex>/<hex>/`.
4. Re-replay both checks named in trace_ids to confirm; both must also go on to serve `jsapi.js` (Content-Type javascript, defining `AwsWafCaptcha`) and `challenge.js` (defining `AwsWafIntegration`) at the published path once the form is corrected.
