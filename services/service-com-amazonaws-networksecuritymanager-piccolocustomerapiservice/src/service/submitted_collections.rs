// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause can state
//! the value — and the collection — the REQUEST carried.
//!
//! The framework's validating walk stores, in place of the offending value, a rendering of
//! its own: a value past its echo ceiling becomes a bounded prefix plus a marker naming the
//! whole value's byte count, and a collection becomes a count of its items. Neither is wire
//! text AWS emits — an AWS clause that states a value states the one the request carried,
//! whole, and states a list as its bracketed elements — and neither can be recovered from
//! the violations alone, which is all
//! [`::smithy_server_runtime::Service::override_refusal`] is handed. The same walk reports a
//! constraint one ELEMENT of a collection broke at that element, where this service states
//! one clause at the COLLECTION MEMBER quoting the collection that member held
//! ([`super::stated_refusal`]) — again a value only the request holds.
//!
//! So all of it is read where the request still is, around the operation, by the shared
//! wrapper that owns that reading and every bound on what one clause may quote
//! ([`QuotedRefusals::over_grouping_elements_keeping_withheld_rendering_up_to`]); the WORDING
//! stays this service's ([`super::stated_refusal::stated_quoting`], which that wrapper asks
//! with the collections it read), so a refusal this layer answers and one the framework's
//! walk answers cannot differ in anything but a clause's value half and where an element's
//! broken constraint is stated. A request that breaks no modelled constraint is handed
//! straight to the operation behind the wrapper, which is every request this emulator serves
//! successfully.
//!
//! The value the validating walk WITHHELD stays withheld: a clause about a member the model
//! marks `@sensitive` — the natural-language `prompt` a rule configuration is generated from
//! is the one this model marks (`smithy_query(query="shape", shape="SensitiveString")`) —
//! names the member and the requirement alone, exactly as it did before this layer, while a
//! clause stated at a COLLECTION still quotes the collection the request carried.
//!
//! EVERY operation is served through it, because the rule is the service's rather than one
//! operation's: the framework elides any value past 256 bytes, and this model bounds members
//! far above that on every part of its surface — an entity ARN or identifier (1,010), a page
//! token (4,096), a rule configuration (32,768) — so there is no operation whose refusals
//! could not quote an elided value.

use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{ErasedOperation, OperationRoutingTable};
use ::std::sync::Arc;

/// The largest `@length` maximum any member of this model declares: the current rule
/// configuration a `GenerateRuleConfiguration` request may carry, a 32,768-character string
/// (`smithy_query(query="operation", operation="GenerateRuleConfiguration")`; every other
/// member of this model is bounded at or below the 4,096-character page token).
const LARGEST_DECLARED_LENGTH: usize = 32_768;

/// The most elements any collection of this model admits: a scope's account and
/// organizational-unit lists, `@length` maximum 1,000
/// (`smithy_query(query="shape", shape="AccountList,OrganizationalUnitList")`).
const LARGEST_DECLARED_COLLECTION: usize = 1_000;

/// The most member positions one refusal of this service renders.
///
/// A collection renders only from the elements the collecting walk REACHED, and its own
/// rendering is recorded after theirs, so quoting a collection that broke its `@length`
/// takes a count above that maximum — a request breaking it carries MORE elements than the
/// maximum admits. Twice [`LARGEST_DECLARED_COLLECTION`]: a collection some way past its
/// bound is still rendered whole while the walk can never be sized by the request, which
/// makes this a MODEL constant. Past it the framework's own size summary stands, which is
/// the fail-safe direction.
const MAX_RENDERED_POSITIONS: usize = 2 * LARGEST_DECLARED_COLLECTION;

/// The bytes one refusal's renderings may hold, and with them the largest single value one
/// constraint clause of this service quotes.
///
/// An AWS constraint clause states the value that broke the constraint as the request
/// carried it, so the ceiling has to sit ABOVE the largest value a refusal of this model can
/// be about — a value that breaks a maximum is longer than it. Two values set it: the
/// longest single member ([`LARGEST_DECLARED_LENGTH`]) and the largest collection by bytes,
/// the explicit-ARN list a resource set may carry (100 ARNs of up to 1,010 characters,
/// `smithy_query(query="shape", shape="ResourceArnList,Arn")`, so about 101,000 characters),
/// which the renderings hold twice over — once at each element's own position and once as
/// the collection's own rendering — beside each position's member path. Eight times that
/// longest member covers both with room to spare, so this too is a MODEL constant rather
/// than a request-sized one.
const MAX_RENDERED_BYTES: usize = 8 * LARGEST_DECLARED_LENGTH;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name —
/// the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by, so a wrapped operation can never land under a key the protocol never resolves.
macro_rules! serve_operations {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(
                    QuotedRefusals::over_grouping_elements_keeping_withheld_rendering_up_to::<
                        MAX_RENDERED_POSITIONS,
                        MAX_RENDERED_BYTES,
                        crate::ops::$module::$operation<Eng>,
                    >(
                        ::std::boxed::Box::new(
                            crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                        ),
                        super::stated_refusal::stated_quoting,
                    ),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine — the same one the
/// generated entry is built from, so a wrapped operation reads and writes the one store — and
/// served behind [`QuotedRefusals`].
pub(super) fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    serve_operations!(
        table,
        engine,
        create_deployment::CreateDeployment,
        create_deployment_snapshot::CreateDeploymentSnapshot,
        create_policy::CreatePolicy,
        create_policy_snapshot::CreatePolicySnapshot,
        create_rule::CreateRule,
        create_rule_snapshot::CreateRuleSnapshot,
        create_scope::CreateScope,
        create_template::CreateTemplate,
        create_template_snapshot::CreateTemplateSnapshot,
        delete_admin_account::DeleteAdminAccount,
        delete_deployment::DeleteDeployment,
        delete_policy::DeletePolicy,
        delete_rule::DeleteRule,
        delete_scope::DeleteScope,
        delete_template::DeleteTemplate,
        generate_rule_configuration::GenerateRuleConfiguration,
        get_deployment::GetDeployment,
        get_policy::GetPolicy,
        get_rule::GetRule,
        get_scope::GetScope,
        get_template::GetTemplate,
        list_admin_accounts::ListAdminAccounts,
        list_aggregate_resource_synchronization_statuses::ListAggregateResourceSynchronizationStatuses,
        list_deployment_snapshots::ListDeploymentSnapshots,
        list_deployments::ListDeployments,
        list_entity_coverages::ListEntityCoverages,
        list_policies::ListPolicies,
        list_policy_snapshots::ListPolicySnapshots,
        list_protected_resource_coverages::ListProtectedResourceCoverages,
        list_resource_associations::ListResourceAssociations,
        list_resource_synchronization_statuses::ListResourceSynchronizationStatuses,
        list_rule_snapshots::ListRuleSnapshots,
        list_rules::ListRules,
        list_scope_snapshots::ListScopeSnapshots,
        list_scopes::ListScopes,
        list_tags_for_resource::ListTagsForResource,
        list_template_snapshots::ListTemplateSnapshots,
        list_templates::ListTemplates,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_deployment::UpdateDeployment,
        update_policy::UpdatePolicy,
        update_rule::UpdateRule,
        update_template::UpdateTemplate,
    );
    table
}

#[cfg(test)]
mod tests {
    use super::operations;
    use ::std::sync::Arc;

    /// Every operation this crate holds a handler for, read off the `//! @op <Name>` header
    /// of each file in `src/ops/` rather than written out here — the SAME place the build's
    /// scaffold reader takes this service's generated routing table from, so the enumeration
    /// above cannot drift from the handlers.
    fn served_operations() -> Vec<String> {
        let ops = ::std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/ops");
        let mut named: Vec<String> = ::std::fs::read_dir(&ops)
            .expect("this crate's operation handlers")
            .filter_map(|entry| entry.ok().map(|entry| entry.path()))
            .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "rs"))
            .filter_map(|path| ::std::fs::read_to_string(path).ok())
            .filter_map(|text| {
                text.lines()
                    .find_map(|line| line.trim().strip_prefix("//! @op ").map(str::trim))
                    .filter(|name| !name.is_empty())
                    .map(::std::string::ToString::to_string)
            })
            .collect();
        named.sort();
        named
    }

    /// RULE: every operation this service serves is filed under the key the protocol
    /// resolves — its modelled operation name — and nothing else is.
    #[test]
    fn every_served_operation_is_filed_behind_the_wrapper() {
        let table = operations(&Arc::new(()));
        let served = served_operations();
        assert!(
            served.len() > 40,
            "expected a handler per operation of this model's surface, got {} operation(s)",
            served.len()
        );
        for name in &served {
            assert!(
                table.get(name).is_some(),
                "case {name:?}: expected the operation to be served behind the wrapper that \
                 reads the value and the collections a clause quotes"
            );
        }
        // A name no model of this service declares earns no row.
        assert!(
            table.get("Nonesuch").is_none(),
            "case \"Nonesuch\": expected no row for a name this crate serves no handler for"
        );
    }
}
