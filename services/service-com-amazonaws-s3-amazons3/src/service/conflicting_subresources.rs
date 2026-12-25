// SPDX-License-Identifier: CC0-1.0

//! The refusal a request earns for naming MORE THAN ONE sub-resource of the resource it
//! addressed.
//!
//! A sub-resource is selected by the name that follows the `?` of an operation's `@http` URI
//! ([`super::unattributed_claim::SUBRESOURCE_QUERY_NAMES`] is the catalog, re-derived from the
//! model itself), and each such name selects a DIFFERENT resource of the address: `?acl` is the
//! access control list of the object, `?tagging` its tag set. A request naming two of them asks
//! for two resources at once and names no single operation, so S3 refuses it rather than
//! serving one of them and silently dropping the other — `InvalidArgument` (400) with the
//! sentence that lists the resources the request asked for
//! ([`conflicting_query_parameters_message`]) and the `<ArgumentName>` / `<ArgumentValue>` pair
//! naming the RESOURCE TYPE and the first of them. Recorded behavior.
//!
//! Two names of the catalog are no conflict:
//!
//! * the ones an operation's OWN template pairs with another, which a request addressing that
//!   operation carries together (`?select&select-type=2`);
//! * the SDK's call marker `x-id`, which names the operation the caller sent rather than a
//!   resource of the address, and which every AWS SDK appends to the calls it signs.
//!
//! Both are read off [`NAMES_NO_RESOURCE_OF_THE_ADDRESS`], so the conflict is judged over the
//! names that really do select a resource.
//!
//! And one resource of the address is selected by a parameter that is no sub-resource name at
//! all — one PART of the object, by `partNumber` ([`PARAMETERS_SELECTING_A_RESOURCE`]) — so a
//! query naming it beside a sub-resource of the same object asks for two resources exactly as
//! two selectors do, except where the operation that sub-resource names reads the parameter
//! itself.
//!
//! Answered as an OPERATION, for the reason [`super::invalid_bucket_name`] gives for its own:
//! the answer then carries this service's envelope and the request-correlation ids every other
//! answer of it is named by. It stands in front of every operation of this service that binds a
//! sub-resource, which no routing key can name.

use ::aws_smithy_runtime_api::http::{Request as RtRequest, Response as RtResponse};
use ::smithy_server_runtime::{BoxFuture, ErasedOperation, OperationContext, ServerProtocol, Service};

use super::wire::UnwrappedXmlRestXml;

/// The routing key this refusal is held in the service's own table under — a key the model's
/// protocol never resolves, so no modelled request can reach it by name.
pub const REFUSE_CONFLICTING_SUBRESOURCES: &str = "@refuse-conflicting-subresources";

/// The request field S3's document reports as the argument it rejected for such a request: the
/// kind of resource the query asked for, which is what two sub-resource names disagree about.
pub const RESOURCE_TYPE_ARGUMENT: &str = "ResourceType";

/// The sub-resource names that select NO resource of the address, so they conflict with
/// nothing: the ones among this model's route templates
/// ([`super::unattributed_claim::SUBRESOURCE_QUERY_NAMES`]) that are not a resource of their
/// own.
///
/// `select-type` is one half of a single operation's own selector — the Select data plane is
/// addressed at `?select&select-type=2`, so a request addressing it carries both names — and
/// `x-id` names the OPERATION an SDK sent rather than any resource, which is why a listing sent
/// as `?list-type=2&x-id=ListObjectsV2` conflicts with nothing. They are the only two names any
/// template of this model pairs with another
/// (`smithy_query(query="digest")` lists `?analytics&x-id=…`, `?intelligent-tiering&x-id=…`,
/// `?inventory&x-id=…`, `?metrics&x-id=…`, `?annotation&x-id=…` and
/// `?select&select-type=2` as the templates naming two).
pub const NAMES_NO_RESOURCE_OF_THE_ADDRESS: &[&str] = &["select-type", "x-id"];

/// The query parameters that select a resource of the address WITHOUT being one of this model's
/// sub-resource selectors, each paired with the selectors whose own operation reads that
/// parameter.
///
/// `partNumber` selects one PART of the object — "part number of the object being read …
/// effectively performs a 'ranged' GET request for the part specified"
/// (`smithy_query(query="operation",operation="GetObject")` reports
/// `PartNumber: {httpQuery: "partNumber"}`) — so a query naming it beside a sub-resource of the
/// same object asks for two resources at once exactly as two selectors do, and S3 lists it among
/// the conflicting parameters (recorded behaviour).
///
/// The PAIRED selectors are the ones whose operation reads that parameter itself, where the
/// query therefore names one resource and no conflict:
///
/// * the `?part` read BINDS it, as a required member under its own template
///   (`smithy_query(query="operation",operation="GetPart")` reports
///   `PartNumber: {httpQuery: "partNumber", required: true}` under `/{Bucket}/{Key+}?part`);
/// * the `?attributes` read REFUSES it, with the sentence that read publishes for a part
///   selector it does not accept (`crate::state::PART_NUMBER_NOT_ACCEPTED_MESSAGE`, recorded
///   behaviour) — so the parameter is an argument that operation answers about rather than a
///   second resource.
///
/// The same reading [`NAMES_NO_RESOURCE_OF_THE_ADDRESS`] gives the halves of a template that
/// names two.
pub const PARAMETERS_SELECTING_A_RESOURCE: &[(&str, &[&str])] =
    &[("partNumber", &["part", "attributes"])];

/// The `<Message>` S3 refuses such a request with: the fixed clause and the names of the
/// resources the request asked for, separated as the document separates them.
///
/// The names are the request's own — the only variable part — so a client reading it is told
/// which parameters of its request to choose between. They are listed in ASCENDING order rather
/// than in the order the request stated them (recorded behaviour: a query stating `?torrent`
/// before `partNumber` is refused naming `partNumber, torrent`), which is also the order a
/// canonical query string puts them in — see [`conflicting_subresources`], which is where that
/// order is settled.
#[must_use]
pub fn conflicting_query_parameters_message(named: &[&str]) -> String {
    format!("Conflicting query string parameters: {}", named.join(", "))
}

/// The resources of its address `query` asks for, each once and in ASCENDING order — `None` for
/// a query asking for fewer than two, which names one resource and is served.
///
/// The NAME is what counts, however its value is spelled: a sub-resource arrives as a bare flag
/// (`?acl`) or with a value its template fixes (`?list-type=2`), and both select the resource.
///
/// The ORDER is the one S3's own refusal lists them in, which is not the order the request
/// stated them: a query naming `?torrent` and then `partNumber` is refused naming
/// `partNumber, torrent` (recorded behaviour), the order a canonical query string puts the two
/// parameters in. So the names are sorted here, once, and the sentence and the `<ArgumentValue>`
/// that names the FIRST of them both follow from it.
#[must_use]
pub fn conflicting_subresources(query: &str) -> Option<Vec<&str>> {
    let mut named: Vec<&str> = Vec::new();
    for parameter in query.split('&').filter(|parameter| !parameter.is_empty()) {
        let name = parameter.split('=').next().unwrap_or(parameter);
        let Some(selected) = selects_a_resource(name) else {
            continue;
        };
        if !named.contains(&selected) {
            named.push(selected);
        }
    }
    // A parameter the query pairs with a SELECTOR whose own operation reads it names that one
    // resource rather than a second one, so neither half is a conflict.
    let paired: Vec<&str> = PARAMETERS_SELECTING_A_RESOURCE
        .iter()
        .filter(|(parameter, selectors)| {
            named.contains(parameter) && selectors.iter().any(|selector| named.contains(selector))
        })
        .map(|(parameter, _)| *parameter)
        .collect();
    named.retain(|selected| !paired.contains(selected));
    named.sort_unstable();
    (named.len() > 1).then_some(named)
}

/// The resource of the address the query parameter `name` selects, or `None` for one that
/// selects none: a sub-resource of this model's own route templates
/// ([`super::unattributed_claim::SUBRESOURCE_QUERY_NAMES`], less the names that are a resource
/// of nothing), else a parameter that selects one without naming a sub-resource
/// ([`PARAMETERS_SELECTING_A_RESOURCE`]).
fn selects_a_resource(name: &str) -> Option<&'static str> {
    if let Some(subresource) = super::unattributed_claim::SUBRESOURCE_QUERY_NAMES
        .iter()
        .find(|published| **published == name)
        .copied()
    {
        return (!NAMES_NO_RESOURCE_OF_THE_ADDRESS.contains(&subresource)).then_some(subresource);
    }
    PARAMETERS_SELECTING_A_RESOURCE
        .iter()
        .find(|(parameter, _)| *parameter == name)
        .map(|(parameter, _)| *parameter)
}

/// The operation that answers the refusal, holding the codec it renders the envelope with.
pub struct RefuseConflictingSubresources {
    /// This service's own protocol, built ONCE (the service's constructor builds this
    /// operation): the envelope a refusal of this service goes out in — the bare `<Error>`
    /// root, and the `x-amz-request-id` / `x-amz-id-2` pair S3 names every answer by.
    protocol: UnwrappedXmlRestXml,
}

impl RefuseConflictingSubresources {
    /// Build the refusal operation. INFALLIBLE, and it holds no state: what it answers is read
    /// from the request it is handed.
    #[must_use]
    pub fn new() -> Self {
        Self {
            protocol: UnwrappedXmlRestXml::new(),
        }
    }

    /// The envelope naming the sub-resources `named`: `InvalidArgument` at that code's status,
    /// the sentence listing them, and the pair naming the resource type and the FIRST of them —
    /// the one a client has to drop to address a single resource.
    fn refusal(&self, named: &[&str]) -> Option<RtResponse> {
        let document = crate::scaffolded::UnmodeledWithDetail {
            message: conflicting_query_parameters_message(named),
            detail: crate::scaffolded::ErrorDetail::Argument {
                name: RESOURCE_TYPE_ARGUMENT.to_string(),
                value: named.first().map(|first| (*first).to_string()),
            },
        };
        self.protocol
            .serialize_error(
                &document,
                &crate::scaffolded::UNMODELED_SCHEMA,
                crate::state::INVALID_ARGUMENT_CODE,
                crate::state::INVALID_ARGUMENT_STATUS,
            )
            .ok()
    }
}

impl Default for RefuseConflictingSubresources {
    fn default() -> Self {
        Self::new()
    }
}

impl ErasedOperation for RefuseConflictingSubresources {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // The names refused, read the same way the seam that routed the request here read
            // them, so the sentence lists the parameters the request carried. A request naming
            // one sub-resource cannot be routed here; if one ever were, it keeps the
            // framework's own answer rather than claiming a conflict between nothing.
            match conflicting_subresources(super::wire::request_query(req.uri()))
                .and_then(|named| self.refusal(&named))
            {
                Some(response) => response,
                None => svc.definition().routing_error_response(req),
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: a query conflicts exactly when it asks for two or more of the resources of one
    /// address, and it is refused naming those resources in ascending order.
    #[test]
    fn only_a_query_naming_two_resources_of_one_address_conflicts() {
        // The rows differ along how many sub-resources the query names, how each is spelled (a
        // bare flag, a fixed value, a repeated name), which non-resource names sit beside them
        // (the SDK call marker, the second half of the Select selector, and parameters that are
        // modelled members rather than selectors), and the order the names arrive in — which
        // the answer does not depend on.
        let rows: [(&str, Option<Vec<&str>>); 19] = [
            ("", None),
            ("acl", None),
            ("tagging&versionId=3Hsd1", None),
            ("list-type=2&x-id=ListObjectsV2", None),
            ("select&select-type=2", None),
            ("uploads&x-id=CreateMultipartUpload", None),
            ("acl&acl", None),
            // One PART of the object, which the number alone selects on a read of the object —
            // and which the `?part` read binds and the `?attributes` read refuses itself.
            ("partNumber=2", None),
            ("x-id=GetObject&partNumber=2", None),
            ("part&uploadId=Ab1&partNumber=2", None),
            ("partNumber=2&part&uploadId=Ab1", None),
            ("attributes&partNumber=2", None),
            ("partNumber=2&torrent", Some(vec!["partNumber", "torrent"])),
            ("torrent&partNumber=2", Some(vec!["partNumber", "torrent"])),
            ("acl&tagging", Some(vec!["acl", "tagging"])),
            ("tagging&acl", Some(vec!["acl", "tagging"])),
            ("acl&tagging&torrent", Some(vec!["acl", "tagging", "torrent"])),
            ("versions&list-type=2", Some(vec!["list-type", "versions"])),
            (
                "website&policy&x-id=GetBucketWebsite",
                Some(vec!["policy", "website"]),
            ),
        ];
        for (query, expected) in rows {
            let actual = conflicting_subresources(query);
            assert_eq!(
                actual, expected,
                "case {query:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the sentence lists the names the request carried, in the order it stated them.
    #[test]
    fn the_sentence_lists_the_names_the_request_carried() {
        // (case, names, expected sentence)
        let rows: [(&str, &[&str], &str); 3] = [
            (
                "the two of the recorded refusal",
                &["acl", "tagging"],
                "Conflicting query string parameters: acl, tagging",
            ),
            (
                "the same two the other way round",
                &["tagging", "acl"],
                "Conflicting query string parameters: tagging, acl",
            ),
            (
                "three at once",
                &["acl", "tagging", "torrent"],
                "Conflicting query string parameters: acl, tagging, torrent",
            ),
        ];
        for (case, named, expected) in rows {
            let actual = conflicting_query_parameters_message(named);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
