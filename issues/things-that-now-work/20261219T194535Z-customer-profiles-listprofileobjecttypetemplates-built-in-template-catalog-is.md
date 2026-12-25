Issue-Source: trace-sweep-divergence
Issue-Trace: customer-profiles-catalog-list-profile-object-type-templates
Issue-Step: task#1
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: customer-profiles-catalog-list-profile-object-type-templates
Issue-Shape-Id: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Key: customer-profiles|ListProfileObjectTypeTemplates|2xx->2xx|$.Items[*]
Issue-Finder-Service: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Trace-Services: com.amazonaws.customerprofiles#CustomerProfiles_20200815
Issue-Commit: 2bfd4de01f7541eee62a619491ca536a8682511b

# customer-profiles ListProfileObjectTypeTemplates built-in template catalog is still missing AWS templates

> _Note: this issue was identified against the code base at commit `2bfd4de01f7541eee62a619491ca536a8682511b`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
ListProfileObjectTypeTemplates

## Description
One net-new cause: the service-managed profile-object-type template catalog the emulator serves from GET /templates does not match the catalog AWS serves. Several templates AWS lists are absent, and some template ids the emulator does list differ from AWS's spelling, so from index 24 onward the two listings no longer line up entry for entry. This issue bundles 1 cause; it must be closed before submitting.

Cause 1 of 1 - ListProfileObjectTypeTemplates returns an incomplete and partly mis-spelled built-in template catalog (fixture customer-profiles-catalog-list-profile-object-type-templates, step task#1).
AWS: GET /templates returns the complete, service-managed catalog of profile object type templates; it is not scoped to a domain and takes no domain input, so the same catalog is returned on a fresh account. Smithy: ListProfileObjectTypeTemplates http GET /templates, code 200; output Items targets ProfileObjectTypeTemplateList of ListProfileObjectTypeTemplateItem {TemplateId, SourceName, SourceObject}, each a @length 1..64 @pattern ^[a-zA-Z0-9_-]+$ name. The membership of that catalog is recorded behavior only (the model does not enumerate the templates). The recording shows the catalog containing, among others, the entries {TemplateId 'Campaign-Task', SourceName 'Campaign', SourceObject 'Task'}, {TemplateId 'CTR-AutoAssociateOnly', SourceName 'CTR', SourceObject 'CTR'}, {TemplateId 'Marketo-leads', SourceName 'Marketo', SourceObject 'leads'}, {TemplateId 'Servicenow-sys_user', SourceName 'Servicenow', SourceObject 'sys_user'}, {TemplateId 'Servicenow-task', SourceName 'Servicenow', SourceObject 'task'}, {TemplateId 'Servicenow-incident', SourceName 'Servicenow', SourceObject 'incident'}, {TemplateId 'Cognito-attributes', SourceName 'Cognito', SourceObject 'attributes'}, {TemplateId 'Connect-case', SourceName 'Connect', SourceObject 'case'} and {TemplateId 'Recommendation', SourceName 'CustomerProfiles', SourceObject 'Recommendation'}. Note that AWS spells the ServiceNow family with the capitalization 'Servicenow' and lower-case source objects ('sys_user', 'task', 'incident'), and carries a CTR auto-associate-only variant alongside the plain 'CTR' template. The status is 200 in both the recording and the emulator; only the result set diverges.
Emulator: serves a shorter catalog that omits those entries and substitutes differently-spelled ones. The replay reports, at 200 vs 200: $.Items[24] expected the 'Campaign-Task' entry, got the 'Marketo-Lead' entry; $.Items[31] expected 'CTR-AutoAssociateOnly', got the plain 'CTR' entry; $.Items[33] expected 'Marketo-leads', got 'ServiceNow-Incident'; $.Items[34] expected 'Servicenow-sys_user' (SourceObject 'sys_user'), got 'ServiceNow-System_User' (SourceName 'ServiceNow', SourceObject 'System_User'); $.Items[35] expected 'Servicenow-task', got 'Shopify-Customer'; $.Items[36] expected 'Servicenow-incident', got 'Shopify-DraftOrder'; and $.Items[41], $.Items[42] and $.Items[43] - the 'Cognito-attributes', 'Connect-case' and 'Recommendation' entries - are absent entirely (got None), so the emulator's list is shorter than AWS's. The same indices are also reported as 'extra', which is the knock-on of the list shifting once an entry is missing; the underlying defect is catalog membership and template-id spelling, not ordering of otherwise-equal entries.
Why: this catalog is what a client enumerates to discover which integration source it may bind an object type to. A client that lists the templates and then calls GetProfileObjectTypeTemplate / PutProfileObjectType with 'Servicenow-incident', 'Connect-case', 'Cognito-attributes', 'Recommendation', 'Marketo-leads', 'Campaign-Task' or 'CTR-AutoAssociateOnly' finds no such template and cannot create the object type at all; code that indexes the listing positionally, or that round-trips a template id it read back from AWS, binds the wrong source object (for example 'ServiceNow-System_User' in place of 'Servicenow-sys_user'). Because the catalog is service-managed and not domain-scoped, no client request can repair it.
Fix: the seeded built-in template catalog behind the ListProfileObjectTypeTemplates handler's state read - the missing templates must be present and the ServiceNow-family and CTR template ids must use AWS's spelling, so that the handler returns the full catalog in AWS's order. A previously-filed issue on this same catalog, 20261215T201121Z-customer-profiles-listprofileobjecttypetemplates-serves-an-incomplete-built-in.md, is already marked FIXED and therefore does not cover this remaining gap; the catalog is still short and still mis-spells the ServiceNow entries.
Traces: customer-profiles-catalog-list-profile-object-type-templates#task#1.

## Evidence
Replay of trace set simparity-wire-aws-v1 against the emulator built from this checkout (emulator_up true, bootstrap_signal false).

ListProfileObjectTypeTemplates, expected status 200, actual status 200 - result set mismatch on $.Items[24], [31], [33], [34], [35], [36], [41], [42], [43]:
- $.Items[24]: missing (expected {'SourceName': 'Campaign', 'SourceObject': 'Task', 'TemplateId': 'Campaign-Task'}, got {'TemplateId': 'Marketo-Lead', 'SourceName': 'Marketo', 'SourceObject': 'Lead'})
- $.Items[31]: missing (expected {'SourceName': 'CTR', 'SourceObject': 'CTR', 'TemplateId': 'CTR-AutoAssociateOnly'}, got {'TemplateId': 'CTR', 'SourceName': 'CTR', 'SourceObject': 'CTR'})
- $.Items[33]: missing (expected {'SourceName': 'Marketo', 'SourceObject': 'leads', 'TemplateId': 'Marketo-leads'}, got {'TemplateId': 'ServiceNow-Incident', 'SourceName': 'ServiceNow', 'SourceObject': 'Incident'})
- $.Items[34]: missing (expected {'SourceName': 'Servicenow', 'SourceObject': 'sys_user', 'TemplateId': 'Servicenow-sys_user'}, got {'TemplateId': 'ServiceNow-System_User', 'SourceName': 'ServiceNow', 'SourceObject': 'System_User'})
- $.Items[35]: missing (expected {'SourceName': 'Servicenow', 'SourceObject': 'task', 'TemplateId': 'Servicenow-task'}, got {'TemplateId': 'Shopify-Customer', 'SourceName': 'Shopify', 'SourceObject': 'Customer'})
- $.Items[36]: missing (expected {'SourceName': 'Servicenow', 'SourceObject': 'incident', 'TemplateId': 'Servicenow-incident'}, got {'TemplateId': 'Shopify-DraftOrder', 'SourceName': 'Shopify', 'SourceObject': 'DraftOrder'})
- $.Items[41]: missing (expected {'SourceName': 'Cognito', 'SourceObject': 'attributes', 'TemplateId': 'Cognito-attributes'}, got None)
- $.Items[42]: missing (expected {'SourceName': 'Connect', 'SourceObject': 'case', 'TemplateId': 'Connect-case'}, got None)
- $.Items[43]: missing (expected {'SourceName': 'CustomerProfiles', 'SourceObject': 'Recommendation', 'TemplateId': 'Recommendation'}, got None)
The same indices are additionally reported as 'extra', which is the positional knock-on of the shorter list.

Divergence key: service=customer-profiles|ListProfileObjectTypeTemplates|status=200->200|keys=$.Items[24],$.Items[31],$.Items[33],$.Items[34],$.Items[35],$.Items[36],$.Items[41],$.Items[42],$.Items[43]
The cluster is reported with stub_path empty and owned_by empty, i.e. no open issue carries its replay key.

Model references used: Smithy ListProfileObjectTypeTemplates (GET /templates, code 200; errors AccessDeniedException 403, BadRequestException 400, InternalServerException 500, ResourceNotFoundException 404, ThrottlingException 429); output Items -> ProfileObjectTypeTemplateList -> ListProfileObjectTypeTemplateItem {TemplateId, SourceName, SourceObject}. The catalog's membership is recorded behavior only.

## Steps to Reproduce
1. git clone the repository and boot the emulator built from that checkout.
2. Replay the wire corpus (trace set simparity-wire-aws-v1).
3. Fixture customer-profiles-catalog-list-profile-object-type-templates, step task#1: issue GET /templates against the customer-profiles endpoint (no domain required, no body).
4. Compare the returned $.Items against the recording. The response is 200 in both cases; the emulator's list is shorter and contains no entry with TemplateId 'Campaign-Task', 'CTR-AutoAssociateOnly', 'Marketo-leads', 'Servicenow-sys_user', 'Servicenow-task', 'Servicenow-incident', 'Cognito-attributes', 'Connect-case' or 'Recommendation', while it does contain 'ServiceNow-Incident' and 'ServiceNow-System_User' in place of AWS's 'Servicenow-incident' and 'Servicenow-sys_user'.
5. Equivalently: filter the response for TemplateId values beginning 'Servicenow' - AWS returns three, the emulator returns none - and for TemplateId 'Connect-case', 'Cognito-attributes' and 'Recommendation', which the emulator omits entirely.
