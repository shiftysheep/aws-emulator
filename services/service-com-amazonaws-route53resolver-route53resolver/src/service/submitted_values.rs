// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause states the
//! value the REQUEST carried.
//!
//! The framework's validating walk stores, in place of the offending value, a rendering of
//! its own: a value past its echo ceiling becomes a 256-byte prefix plus a marker naming the
//! whole value's byte count, and a collection becomes a count of its items. Neither is wire
//! text AWS emits — an AWS clause that states a value states the one the request carried,
//! whole, and states a list as its bracketed elements, each structure element as
//! `<Shape>(<member>=<value>, …)` — and neither can be recovered from the violations alone,
//! which is all [`smithy_server_runtime::Service::override_refusal`] is handed. So both are
//! restored where the request still is, around the operation, by the shared wrapper that
//! owns that restoring rule and every bound on what one clause may quote
//! ([`QuotedRefusals`]).
//!
//! The WORDING is not restated here: the wrapper renders through this service's own statement
//! of a grouped refusal ([`super::element_constraint_clauses`]) and the generated envelope,
//! exactly as the framework's walk would, so a refusal the wrapper answers and one the walk
//! answers differ in nothing but a clause's value half and where an ELEMENT's broken
//! constraint is stated.

use ::service_common::quoted_refusals::QuotedRefusals;
use smithy_server_runtime::{ErasedOperation, OperationRoutingTable};
use std::sync::Arc;

/// The largest `@length` maximum any member of this service's model declares: the three
/// resource-policy documents, each a 30,000-character string
/// (`smithy_query(query="shape", shape="ResolverRulePolicy")`,
/// `ResolverQueryLogConfigPolicy` and `FirewallRuleGroupPolicy` carry `@length` 0..30000;
/// every other member of the model is bounded far below that).
const LARGEST_DECLARED_LENGTH: usize = 30_000;

/// The largest single value one constraint clause of this service quotes.
///
/// An AWS constraint clause states the value that broke the constraint as the request carried
/// it, so a ceiling able to quote the refusal of this model's largest member has to sit ABOVE
/// that member's own maximum — a value that breaks a maximum is longer than it. Twice
/// [`LARGEST_DECLARED_LENGTH`]: a document some way past its bound is still quoted whole while
/// one clause can never carry request-sized content, which makes this a MODEL constant rather
/// than a request-sized one. Past it the framework's own bounded rendering stands, which is
/// the fail-safe direction.
const MAX_QUOTED_VALUE: usize = 2 * LARGEST_DECLARED_LENGTH;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name —
/// the routing key `ServerHttpProtocol::routing_key` resolves and the generated table is
/// keyed by, so this resolves the operation that table would and never re-routes a request.
///
/// [`QuotedRefusals::over_grouping_elements_quoting_up_to`] is the mode these refusals need:
/// the clause whose stored text is the framework's ELISION of a value is restored to that
/// value, the clause whose stored text is the framework's size SUMMARY of a collection is
/// restored to the collection the request carried, a constraint one ELEMENT of a list broke is
/// stated at the LIST quoting that collection ([`super::element_constraint_clauses`], which
/// words the whole refusal because only this wrapper holds the request the collection is read
/// from), and every other clause keeps the framework's own text. The ceiling is
/// [`MAX_QUOTED_VALUE`], because this model declares members longer than the shared default.
macro_rules! quoting_submitted_values {
    ($table:expr, $engine:expr, $($module:ident :: $operation:ident),+ $(,)?) => {
        $(
            $table.add_operation(
                stringify!($operation),
                ::std::boxed::Box::new(
                    QuotedRefusals::over_grouping_elements_quoting_up_to::<
                        MAX_QUOTED_VALUE,
                        crate::ops::$module::$operation<Eng>,
                    >(
                        ::std::boxed::Box::new(
                            crate::ops::$module::$operation::new(::std::sync::Arc::clone($engine)),
                        ),
                        super::element_constraint_clauses::as_stated,
                    ),
                ) as ::std::boxed::Box<dyn ErasedOperation>,
            );
        )+
    };
}

/// This service's modelled operations, each built from the SHARED engine and served behind
/// [`QuotedRefusals`].
pub fn operations<Eng: Send + Sync + 'static>(engine: &Arc<Eng>) -> OperationRoutingTable {
    let mut table = OperationRoutingTable::new();
    quoting_submitted_values!(
        table,
        engine,
        associate_firewall_rule_group::AssociateFirewallRuleGroup,
        associate_resolver_endpoint_ip_address::AssociateResolverEndpointIpAddress,
        associate_resolver_query_log_config::AssociateResolverQueryLogConfig,
        associate_resolver_rule::AssociateResolverRule,
        batch_create_firewall_rule::BatchCreateFirewallRule,
        batch_delete_firewall_rule::BatchDeleteFirewallRule,
        batch_update_firewall_rule::BatchUpdateFirewallRule,
        create_firewall_domain_list::CreateFirewallDomainList,
        create_firewall_rule::CreateFirewallRule,
        create_firewall_rule_group::CreateFirewallRuleGroup,
        create_outpost_resolver::CreateOutpostResolver,
        create_resolver_endpoint::CreateResolverEndpoint,
        create_resolver_query_log_config::CreateResolverQueryLogConfig,
        create_resolver_rule::CreateResolverRule,
        delete_firewall_domain_list::DeleteFirewallDomainList,
        delete_firewall_rule::DeleteFirewallRule,
        delete_firewall_rule_group::DeleteFirewallRuleGroup,
        delete_outpost_resolver::DeleteOutpostResolver,
        delete_resolver_endpoint::DeleteResolverEndpoint,
        delete_resolver_query_log_config::DeleteResolverQueryLogConfig,
        delete_resolver_rule::DeleteResolverRule,
        disassociate_firewall_rule_group::DisassociateFirewallRuleGroup,
        disassociate_resolver_endpoint_ip_address::DisassociateResolverEndpointIpAddress,
        disassociate_resolver_query_log_config::DisassociateResolverQueryLogConfig,
        disassociate_resolver_rule::DisassociateResolverRule,
        get_firewall_config::GetFirewallConfig,
        get_firewall_domain_list::GetFirewallDomainList,
        get_firewall_rule_group::GetFirewallRuleGroup,
        get_firewall_rule_group_association::GetFirewallRuleGroupAssociation,
        get_firewall_rule_group_policy::GetFirewallRuleGroupPolicy,
        get_outpost_resolver::GetOutpostResolver,
        get_resolver_config::GetResolverConfig,
        get_resolver_dnssec_config::GetResolverDnssecConfig,
        get_resolver_endpoint::GetResolverEndpoint,
        get_resolver_query_log_config::GetResolverQueryLogConfig,
        get_resolver_query_log_config_association::GetResolverQueryLogConfigAssociation,
        get_resolver_query_log_config_policy::GetResolverQueryLogConfigPolicy,
        get_resolver_rule::GetResolverRule,
        get_resolver_rule_association::GetResolverRuleAssociation,
        get_resolver_rule_policy::GetResolverRulePolicy,
        import_firewall_domains::ImportFirewallDomains,
        list_firewall_configs::ListFirewallConfigs,
        list_firewall_domain_lists::ListFirewallDomainLists,
        list_firewall_domains::ListFirewallDomains,
        list_firewall_rule_domains::ListFirewallRuleDomains,
        list_firewall_rule_group_associations::ListFirewallRuleGroupAssociations,
        list_firewall_rule_groups::ListFirewallRuleGroups,
        list_firewall_rule_types::ListFirewallRuleTypes,
        list_firewall_rules::ListFirewallRules,
        list_outpost_resolvers::ListOutpostResolvers,
        list_resolver_configs::ListResolverConfigs,
        list_resolver_dnssec_configs::ListResolverDnssecConfigs,
        list_resolver_endpoint_ip_addresses::ListResolverEndpointIpAddresses,
        list_resolver_endpoints::ListResolverEndpoints,
        list_resolver_query_log_config_associations::ListResolverQueryLogConfigAssociations,
        list_resolver_query_log_configs::ListResolverQueryLogConfigs,
        list_resolver_rule_associations::ListResolverRuleAssociations,
        list_resolver_rules::ListResolverRules,
        list_tags_for_resource::ListTagsForResource,
        put_firewall_rule_group_policy::PutFirewallRuleGroupPolicy,
        put_resolver_query_log_config_policy::PutResolverQueryLogConfigPolicy,
        put_resolver_rule_policy::PutResolverRulePolicy,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_firewall_config::UpdateFirewallConfig,
        update_firewall_domains::UpdateFirewallDomains,
        update_firewall_rule::UpdateFirewallRule,
        update_firewall_rule_group_association::UpdateFirewallRuleGroupAssociation,
        update_outpost_resolver::UpdateOutpostResolver,
        update_resolver_config::UpdateResolverConfig,
        update_resolver_dnssec_config::UpdateResolverDnssecConfig,
        update_resolver_endpoint::UpdateResolverEndpoint,
        update_resolver_rule::UpdateResolverRule,
    );
    table
}
