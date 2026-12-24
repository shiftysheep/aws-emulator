Issue-Source: trace-sweep-divergence
Issue-Trace: glue-catalog-describe-connection-type-01
Issue-Step: task#35
Issue-Severity: MEDIUM
Issue-Corpus: simparity-wire-aws-v1
Issue-Corpus-Kind: wire
Issue-Trace-Ids: glue-catalog-describe-connection-type-01
Issue-Shape-Id: com.amazonaws.glue#AWSGlue
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.AuthenticationConfiguration.OAuth2Properties.AuthorizationCode.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DOMAIN_URL.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DOMAIN_URL.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.DOMAIN_URL.Validations[*]
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.INSTANCE_URL.Phase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_URL.Description
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_URL.DisplayName
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_URL.Phase
Issue-Key: glue|DescribeConnectionType|2xx->2xx|$.ConnectionProperties.TENANT_URL.Validations[*]
Issue-Related: 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md
Issue-Related: 20261218T100139Z-glue-describeconnectiontype-placeholder-catalog-group-2-generic-property.md
Issue-Related: 20261220T130758Z-glue-describeconnectiontype-placeholder-catalog-group-2-ten-more.md
Issue-Related: 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-e-ten-connectors-answered-from.md
Issue-Related: 20261223T010251Z-glue-describeconnectiontype-set-f-eight-more-connectors-answered.md
Issue-Related: 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md
Issue-Related: 20261223T200530Z-glue-describeconnectiontype-serves-generic-placeholder-metadata-for-ten.md
Issue-Finder-Service: com.amazonaws.glue#AWSGlue
Issue-Trace-Services: com.amazonaws.glue#AWSGlue
Issue-Commit: 57e02f24ea59642a621c6fb99123373f250dc115

# glue DescribeConnectionType HubSpot through Microsoft Teams: eight connector catalogs answered from the generic template

> _Note: this issue was identified against the code base at commit `57e02f24ea59642a621c6fb99123373f250dc115`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Operation
DescribeConnectionType

## Description
Eight further connector types are answered by DescribeConnectionType from the same single generic property template instead of their own catalog entry. Each connector is a separate cause because each needs its own entry restored. These eight clusters are reported net-new by the replay — the open issues 20261217T130719Z-glue-describeconnectiontype-serves-placeholder-property-metadata-for-every.md, 20261221T143414Z-glue-describeconnectiontype-set-b-per-connector-oauth2-property.md, 20261223T010251Z-glue-describeconnectiontype-set-e-ten-connectors-answered-from.md, 20261223T010251Z-glue-describeconnectiontype-set-f-eight-more-connectors-answered.md and 20261223T051653Z-glue-describeconnectiontype-set-g-serves-connector-metadata-that.md cover OTHER connectors of the same catalog and do not carry any of these keys.

Common shape — AWS: Smithy fixes only the envelope (DescribeConnectionType output: ConnectionProperties/ConnectionOptions/PhysicalConnectionRequirements are PropertiesMap, AuthenticationConfiguration is AuthConfiguration); the per-connector VALUES are a service-side catalog, so this is recorded behavior only. The recordings give every Property a connector-specific DisplayName, Description, Required, DefaultValue, AllowedValues, ConditionallyRequired and a connector-specific REGEX Validation with its own Description. Emulator: all eight get the same template text ('OAuth Scopes', 'The scopes the access token is requested with, as the provider names them.', "The URL of the provider's authorization server the user is sent to, to issue an authorization code for the AUTHORIZATION_CODE grant.", 'Entry must be in valid url format' with regex '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$'), AuthorizationCodeUrl.Required true, and no connector-specific AllowedValues/DefaultValue/ConditionallyRequired. Why: a client that builds a Glue connection from this catalog offers the wrong fields and the wrong defaults, and its client-side validation accepts endpoints real Glue rejects. Fix: the glue DescribeConnectionType handler's per-connector catalog table.

Cause 1 of 8 — HubSpot (fixture glue-catalog-describe-connection-type-01, step task#35). Scope.DefaultValue is 'crm.objects.contacts.read' where the recording carries the full HubSpot scope list ('oauth crm.objects.companies.write ... content'); AuthenticationType.AllowedValues[0].Description loses its trailing period ('OAUTH2 Authentication' vs 'OAUTH2 Authentication.'), AuthorizationCodeUrl.Description/Required and the ROLE_ARN Order/Required/Validations are the template's.

Cause 2 of 8 — InstagramAds (fixture glue-catalog-describe-connection-type-01, step task#37). AuthorizationCodeUrl.AllowedValues has one entry instead of the recorded v17.0..v21.0 set (AllowedValues[1]..[4] missing), PropertyType is READ_ONLY instead of USER_INPUT, and AuthorizationCode.Description/TokenUrl.DefaultValue are generic.

Cause 3 of 8 — Intercom (fixture glue-catalog-describe-connection-type-01, step task#38). The US/EUROPE/AUSTRALIA AuthorizationCodeUrl AllowedValues collapse to one, and the Intercom URL validation is replaced by the catch-all: expected Patterns[0] '^https:\\/\\/app(\\.eu|\\.au)?\\.intercom\\.com\\/oauth$' with Description 'Entry must be in valid Intercom Auth URL format', got the generic pattern and 'Entry must be in valid url format'.

Cause 4 of 8 — Jira Cloud (fixture glue-catalog-describe-connection-type-01, step task#39). Scope.DefaultValue is 'read:jira-work offline_access' instead of the recorded full Jira scope list ('manage:jira-configuration read:application-role:jira ... write:jira-work offline_access'); DOMAIN_URL text/DisplayName/Validations are generic.

Cause 5 of 8 — LinkedIn (fixture glue-catalog-describe-connection-type-01, step task#41). Scope.DefaultValue is 'r_ads_reporting r_organization_social' instead of 'rw_organization_admin w_member_social rw_ads r_ads r_ads_reporting', and ConnectionProperties.INSTANCE_URL is present where the recording has none.

Cause 6 of 8 — Mailchimp (fixture glue-catalog-describe-connection-type-01, step task#42). The CUSTOM authentication type is missing from AuthenticationType.AllowedValues and Capabilities.SupportedAuthenticationTypes, and the whole CustomAuthenticationProperties map (api_Key: DisplayName 'API Key', PropertyType SECRET, Required true, Description 'Enter a valid Mailchimp API key') is absent.

Cause 7 of 8 — Microsoft Dynamics 365 CRM (fixture glue-catalog-describe-connection-type-01, step task#44). Scope.DefaultValue 'refresh_token' is missing, TENANT_URL/INSTANCE_URL Phase, Description and Validations are the template's, and $.DisplayName is generic.

Cause 8 of 8 — Microsoft Teams (fixture glue-catalog-describe-connection-type-01, step task#45). The Microsoft-Teams authorize-URL validation is replaced by the catch-all (expected Patterns[0] '^https:\\/\\/login\\.microsoftonline\\.com\\/([-0-9a-zA-Z]+)\\/oauth2\\/v2.0\\/authorize' with Description 'Entry must be in valid Microsoft Teams Authorization Code URL format.'), the long Graph Scope.DefaultValue is missing, and ConnectionProperties.TENANT_ID is absent.

## Evidence
All eight steps: expected HTTP 200, actual HTTP 200; the divergence is body content.
Representative (glue-catalog-describe-connection-type-01#task#35, HubSpot):
  $.AuthenticationConfiguration.OAuth2Properties.Scope.DefaultValue: expected 'oauth crm.objects.companies.write crm.objects.companies.read crm.objects.deals.write crm.objects.deals.read crm.objects.owners.read crm.objects.contacts.read crm.objects.contacts.write crm.lists.write crm.lists.read tickets automation e-commerce forms sales-email-read crm.objects.custom.read crm.objects.custom.write crm.schemas.custom.read content', got 'crm.objects.contacts.read'
  $.AuthenticationConfiguration.OAuth2Properties.Scope.DisplayName: expected 'Scope', got 'OAuth Scopes'
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Description: expected 'HubSpot Production auth code URL.', got "The URL of the provider's authorization server the user is sent to, to issue an authorization code for the AUTHORIZATION_CODE grant."
  $.AuthenticationConfiguration.OAuth2Properties.AuthorizationCodeUrl.Required: expected False, got True
Intercom (task#38): AuthorizationCodeUrl.Validations[0].Patterns[0] expected '^https:\\/\\/app(\\.eu|\\.au)?\\.intercom\\.com\\/oauth$', got '^(https?)://[-a-zA-Z0-9+&@#/%?=~_|!:,.;]*[-a-zA-Z0-9+&@#/%=~_|]$'; AllowedValues[1] and [2] missing.
InstagramAds (task#37): AuthorizationCodeUrl.AllowedValues[1]..[4] missing (v18.0..v21.0 dialog/oauth URLs); PropertyType expected 'USER_INPUT', got 'READ_ONLY'.
Mailchimp (task#42): $.AuthenticationConfiguration.CustomAuthenticationProperties missing, AuthenticationType.AllowedValues[1] ('CUSTOM', 'API Key Authentication') missing.
Microsoft Teams (task#45): Scope.DefaultValue (the 'User.Read Offline_access ... Channel.ReadBasic.All' list) missing; ConnectionProperties.TENANT_ID missing.

## Steps to Reproduce
1. Boot the emulator from this checkout and replay the wire corpus (trace set simparity-wire-aws-v1).
2. Replay fixture glue-catalog-describe-connection-type-01, step task#35: POST AWSGlue.DescribeConnectionType for the HubSpot connector type.
3. Diff the 200 body against the recording — OAuth2Properties.Scope.DefaultValue/DisplayName/Description and AuthorizationCodeUrl.Required/Validations are the generic template's.
4. Repeat for steps task#37, task#38, task#39, task#41, task#42, task#44 and task#45 of the same fixture; each is a different connector type with its own missing catalog entry.
