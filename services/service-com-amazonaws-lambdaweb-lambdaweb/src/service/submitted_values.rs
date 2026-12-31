// SPDX-License-Identifier: CC0-1.0

//! Every modelled operation of this service, served so that a constraint clause states the
//! value the REQUEST carried.
//!
//! The framework's validating walk stores, in place of the offending value, a rendering of its
//! own: a value past its echo ceiling becomes a bounded prefix plus a marker naming the whole
//! value's byte count, and a collection becomes a count of its items. Neither is wire text AWS
//! emits — an AWS clause that states a value states the one the request carried, whole, and
//! states a list as its bracketed elements — and neither can be recovered from the violations
//! alone, which is all [`::smithy_server_runtime::Service::override_refusal`] is handed. So both
//! are restored where the request still is, around the operation, by the shared wrapper that
//! owns that restoring rule and every bound on what one clause may quote
//! ([`QuotedRefusals`]).
//!
//! The WORDING is not restated here: the wrapper renders through this service's own statement of
//! a grouped refusal ([`super::stated_refusals`]) and the generated envelope, exactly as the
//! framework's walk would, so a refusal the wrapper answers and one the walk answers differ in
//! nothing but a clause's value half and where an ELEMENT's broken constraint is stated.

use ::service_common::quoted_refusals::QuotedRefusals;
use ::smithy_server_runtime::{ErasedOperation, OperationRoutingTable};
use ::std::sync::Arc;

/// The largest `@length` maximum any member of this model declares: the resource-based policy
/// document, a 20,480-character string (`smithy_query(query="shape", shape="ResourcePolicy")`,
/// targeted by `PutResourcePolicy$policy`; every other member of the model is bounded below
/// that).
const LARGEST_DECLARED_LENGTH: usize = 20_480;

/// The largest single value one constraint clause of this service quotes.
///
/// An AWS constraint clause states the value that broke the constraint as the request carried
/// it, so a ceiling able to quote the refusal of this model's largest member has to sit ABOVE
/// that member's own maximum — a value that breaks a maximum is longer than it. Twice
/// [`LARGEST_DECLARED_LENGTH`]: a document some way past its bound is still quoted whole while
/// one clause can never carry request-sized content, which makes this a MODEL constant rather
/// than a request-sized one. Past it the framework's own bounded rendering stands, which is the
/// fail-safe direction.
const MAX_QUOTED_VALUE: usize = 2 * LARGEST_DECLARED_LENGTH;

/// Wire one `crate::ops::<module>::<Operation>` per line into `table`, each built from the
/// SHARED engine and served behind [`QuotedRefusals`], keyed by its operation shape name — the
/// routing key `ServerHttpProtocol::routing_key` resolves and the generated table is keyed by,
/// so this resolves the operation that table would and never re-routes a request.
///
/// [`QuotedRefusals::over_grouping_elements_quoting_up_to`] is the mode these refusals need:
/// the clause whose stored text is the framework's ELISION of a value is restored to that
/// value, the clause whose stored text is the framework's size SUMMARY of a collection is
/// restored to the collection the request carried, a constraint one ELEMENT of a list broke is
/// stated at the LIST quoting that collection ([`super::stated_refusals`], which words the whole
/// refusal because only this wrapper holds the request the collection is read from), and every
/// other clause keeps the framework's own text.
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
                        super::stated_refusals::as_stated,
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
        create_web_function::CreateWebFunction,
        create_web_function_endpoint::CreateWebFunctionEndpoint,
        create_web_function_revision::CreateWebFunctionRevision,
        delete_resource_policy::DeleteResourcePolicy,
        delete_web_function::DeleteWebFunction,
        delete_web_function_endpoint::DeleteWebFunctionEndpoint,
        delete_web_function_revision::DeleteWebFunctionRevision,
        get_resource_policy::GetResourcePolicy,
        get_web_account_settings::GetWebAccountSettings,
        get_web_function::GetWebFunction,
        get_web_function_endpoint::GetWebFunctionEndpoint,
        get_web_function_revision::GetWebFunctionRevision,
        list_tags::ListTags,
        list_web_function_endpoints::ListWebFunctionEndpoints,
        list_web_function_revisions::ListWebFunctionRevisions,
        list_web_functions::ListWebFunctions,
        put_resource_policy::PutResourcePolicy,
        tag_resource::TagResource,
        untag_resource::UntagResource,
        update_web_function_endpoint::UpdateWebFunctionEndpoint,
    );
    table
}
