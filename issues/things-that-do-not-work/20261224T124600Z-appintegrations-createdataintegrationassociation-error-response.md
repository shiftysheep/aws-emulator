Issue-Severity: MEDIUM
Issue-Gap-Class: error-response
Issue-Finder-Service: com.amazonaws.appintegrations#AmazonAppIntegrationService
Issue-Commit: 9b4a66ba893b1c22f66f7c9646376d8cb0637790

# The ClientToken-scope refusal reports a service-minted UUID under the "DataIntegrationName" label instead of the identifier the request sent

_Filed: 2026-12-24T12:46:00Z_
_Operation: CreateDataIntegrationAssociation | Class: error-response_

> _Note: this issue was identified against the code base at commit `9b4a66ba893b1c22f66f7c9646376d8cb0637790`. If you are an issue fixer working on this, the code base you are currently working in can have drifted, so you might need to trace the issue back to the current code base._

## Description

When a `ClientToken` replay is aimed at a DataIntegrationAssociation that belongs to ANOTHER DataIntegration, the handler refuses the call through the crate's one shared template `crate::state::client_token_minted_other_resource`. Every other create of this crate hands that template the members the REQUEST identified its resource by, which is what the template's own documentation says it renders. This handler instead hands it:

- the label `ADDRESSED_BY_DATA_INTEGRATION_NAME` (the literal string `"DataIntegrationName"`), and
- the value `integration_id`, which is the UUID this service minted for the parent integration (`let integration_id = integration.id.clone();`), not the `DataIntegrationIdentifier` the caller sent (which may be the ARN form).

The resulting body therefore reads `... than the one with DataIntegrationName: 7f3a1c2e-....` — a label that claims a NAME paired with an opaque id, and a value the caller never sent, so a caller cannot match the sentence against its own request. The sibling creates all pass request-supplied values under model member names.

## Evidence

The shared template and its contract, `src/state.rs:223-232`:

    /// The sentence a create gives a `ClientToken` that is NOT a retry of the request
    /// carrying it: the resource TYPE the token already minted something else of, then every
    /// member this request identifies its resource by, each with the value the request sent.

The label's own documentation, `src/state.rs:142-145`:

    /// What the PARENT identifier of a data integration association is called in the
    /// two-part not-found message of that association (see
    /// [`data_integration_association_not_found`]).
    pub const ADDRESSED_BY_DATA_INTEGRATION_NAME: &str = "DataIntegrationName";

The call site, `src/ops/create_data_integration_association.rs:255-261` — the value is the minted id resolved at `:195` (`let integration_id = integration.id.clone();`):

                                message: Some(crate::state::client_token_minted_other_resource(
                                    crate::state::DATA_INTEGRATION_ASSOCIATION_RESOURCE,
                                    &[(
                                        crate::state::ADDRESSED_BY_DATA_INTEGRATION_NAME,
                                        &integration_id,
                                    )],
                                )),

All three sibling creates pass the REQUEST's own members instead — `src/ops/create_application.rs:271-277`:

                            message: Some(crate::state::client_token_minted_other_resource(
                                crate::state::APPLICATION_RESOURCE,
                                &[
                                    (crate::state::NAMESPACE_MEMBER, &input.namespace),
                                    (crate::state::NAME_MEMBER, &input.name),
                                ],
                            )),

`src/ops/create_event_integration.rs:187-190`:

                            message: Some(crate::state::client_token_minted_other_resource(
                                crate::state::EVENT_INTEGRATION_RESOURCE,
                                &[(crate::state::NAME_MEMBER, &input.name)],
                            )),

`src/ops/create_data_integration.rs:496-499`:

                message: Some(crate::state::client_token_minted_other_resource(
                    crate::state::DATA_INTEGRATION_RESOURCE,
                    &[(crate::state::NAME_MEMBER, &input.name)],
                )),

Test coverage: `tests/all/client_token_scope.rs:69-80` (`assert_token_minted_other_resource`) asserts only HTTP 400 and `error_type == "InvalidRequestException"`, and `tests/all/data_integration_associations.rs:919` likewise checks only the error type — no existing test pins the message text, so nothing justifies the divergence.

## Steps to Reproduce

1. CreateDataIntegration Name="integration-a" and CreateDataIntegration Name="integration-b"; note the two minted Ids.
2. POST /dataIntegrations/integration-a-id/associations with ClientToken="t1" and a valid body — the association is created.
3. POST /dataIntegrations/integration-b-id/associations with the SAME ClientToken="t1".
4. Observe HTTP 400 InvalidRequestException whose message reads `The ClientToken of this request already created another DataIntegrationAssociation than the one with DataIntegrationName: <uuid-of-integration-b>.` — the label says `DataIntegrationName` but the value is the service-minted UUID, and it is not the `DataIntegrationIdentifier` value the request carried (visible when the request addresses the parent by its ARN form instead of its id).
