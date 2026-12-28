// SPDX-License-Identifier: CC0-1.0

//! What the SUB-RESOURCE a request selects says about the request's own address: the METHOD it
//! was used with, and whether it is addressed by a version id at all.
//!
//! A sub-resource is selected by the name that follows the `?` of an operation's `@http` URI
//! ([`super::unattributed_claim::SUBRESOURCE_QUERY_NAMES`] is the catalog of those names), and
//! each selects a different resource of the address — `?acl` the access control list,
//! `?versioning` the versioning state. Two statements about such an address are true of the
//! REQUEST alone, so S3 answers both before it resolves the bucket, the object or the version
//! the request names:
//!
//! * a METHOD the selected sub-resource serves no operation on is refused
//!   `MethodNotAllowed` (405) with the fixed sentence that code publishes
//!   ([`crate::state::METHOD_NOT_ALLOWED_MESSAGE`]) and the `<Method>` / `<ResourceType>` pair
//!   naming the method used and the resource it was used against — the sentence names neither,
//!   so the pair is the whole of what tells a client which of the two to change, and the
//!   resource is named by S3's own token for it ([`resource_type`]);
//! * a `versionId` stated against an address NO operation of this model reads one at is refused
//!   `InvalidArgument` (400) with the sentence that fault publishes
//!   ([`VERSION_ID_NOT_ACCEPTED_MESSAGE`]), naming the `versionId` parameter and echoing the
//!   token the request stated. The parameter is judged FIRST: it is read by the operation the
//!   request addresses, and a method binding no operation on the sub-resource reads nothing at
//!   all.
//!
//! Both are read off the two catalogs below, which are derived from this model's own route
//! templates ([`SUBRESOURCE_METHODS`] and [`VERSION_ADDRESSED_SUBRESOURCES`]), so the answer is
//! the model's rather than one operation's: a request the model binds no operation for would
//! otherwise be matched to whichever route shares its method and bare path — a `DELETE` of a
//! bucket's sub-resource to `DeleteBucket`, which answers about the BUCKET — and a version id
//! an operation never reads would be dropped in silence.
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
pub const REFUSE_SUBRESOURCE_ADDRESSING: &str = "@refuse-subresource-addressing";

/// The `<Message>` S3 refuses a `versionId` stated against an operation that takes none with.
///
/// Recorded behaviour, and FIXED text: it says that the operation accepts no version id and
/// nothing about which operation, which resource or which token — the parameter and the token
/// travel in the `<ArgumentName>` / `<ArgumentValue>` pair of the same document
/// (`crate::scaffolded::Scaffolded::invalid_argument`).
pub const VERSION_ID_NOT_ACCEPTED_MESSAGE: &str = "This operation does not accept a version-id.";

/// Every sub-resource of this model, with the HTTP METHODS its own route templates bind an
/// operation on it for.
///
/// A catalog, because the generated routing table carries each operation's routing key and not
/// its URI template, so the templates cannot be walked when a request is routed;
/// `tests/all/subresource_addressing_catalog.rs` re-derives both this table and
/// [`VERSION_ADDRESSED_SUBRESOURCES`] from the model itself, so a model that adds a
/// sub-resource, a method or a version-addressed call cannot quietly leave them behind.
///
/// The two names of [`super::unattributed_claim::SUBRESOURCE_QUERY_NAMES`] that select no
/// resource of the address have no row: they are read off
/// [`super::conflicting_subresources::NAMES_NO_RESOURCE_OF_THE_ADDRESS`] and skipped before this
/// table is consulted.
pub const SUBRESOURCE_METHODS: &[(&str, &[&str])] = &[
    ("abac", &["GET", "PUT"]),
    ("accelerate", &["GET", "PUT"]),
    ("acl", &["GET", "PUT"]),
    ("analytics", &["DELETE", "GET", "PUT"]),
    ("annotation", &["DELETE", "GET", "PUT"]),
    ("attributes", &["GET"]),
    ("cors", &["DELETE", "GET", "PUT"]),
    ("default-storage-class", &["GET", "PUT"]),
    ("delete", &["POST"]),
    ("encryption", &["DELETE", "GET", "PUT"]),
    ("intelligent-tiering", &["DELETE", "GET", "PUT"]),
    ("inventory", &["DELETE", "GET", "PUT"]),
    ("legal-hold", &["GET", "PUT"]),
    ("lifecycle", &["DELETE", "GET", "PUT"]),
    ("list-type", &["GET"]),
    ("location", &["GET"]),
    ("logging", &["GET", "PUT"]),
    ("metadataAnnotationTable", &["PUT"]),
    ("metadataConfiguration", &["DELETE", "GET", "POST"]),
    ("metadataInventoryTable", &["PUT"]),
    ("metadataJournalTable", &["PUT"]),
    ("metadataTable", &["DELETE", "GET", "POST"]),
    ("metrics", &["DELETE", "GET", "PUT"]),
    ("notification", &["GET", "PUT"]),
    ("object-lock", &["GET", "PUT"]),
    ("ownershipControls", &["DELETE", "GET", "PUT"]),
    ("part", &["GET"]),
    ("policy", &["DELETE", "GET", "PUT"]),
    ("policyStatus", &["GET"]),
    ("publicAccessBlock", &["DELETE", "GET", "PUT"]),
    ("renameObject", &["PUT"]),
    ("replication", &["DELETE", "GET", "PUT"]),
    ("requestPayment", &["GET", "PUT"]),
    ("restore", &["POST"]),
    ("retention", &["GET", "PUT"]),
    ("select", &["POST"]),
    ("session", &["GET"]),
    ("tagging", &["DELETE", "GET", "PUT"]),
    ("torrent", &["GET"]),
    ("uploads", &["GET", "POST"]),
    ("versioning", &["GET", "PUT"]),
    ("versions", &["GET"]),
    ("website", &["DELETE", "GET", "PUT"]),
];

/// The sub-resources at least one operation of this model addresses BY A VERSION: the ones
/// whose operations bind the `versionId` query member
/// (`VersionId: {httpQuery: "versionId"}`). Every other sub-resource names a resource no
/// version qualifies, so a request stating one against it has named a parameter that operation
/// does not take.
///
/// Derived from the model beside [`SUBRESOURCE_METHODS`], and read as the SELECTOR: `?tagging`
/// is addressed by a version on an object and not on a bucket, and the one name covers both, so
/// the selector is version-addressed when any operation it selects is. That is the narrow way
/// round — it refuses only a selector NO call of which reads a version id. It is read together
/// with that table: a row here says a version id reaches an operation of this selector, and the
/// methods row says whether the request's method addresses one at all.
pub const VERSION_ADDRESSED_SUBRESOURCES: &[&str] = &[
    "acl",
    "annotation",
    "attributes",
    "encryption",
    "legal-hold",
    "restore",
    "retention",
    "tagging",
];

/// What a request's own address is refused for, before anything it names is resolved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddressingFault {
    /// The method was used against a sub-resource that serves no operation on it.
    MethodNotAllowed {
        /// The HTTP method the request used, as it spelled it.
        method: String,
        /// The kind of resource it was used against ([`resource_type`]).
        resource_type: String,
    },
    /// The request stated a `versionId` at an address no operation of this model reads one at:
    /// a sub-resource none of whose calls is addressed by a version, or one whose calls are but
    /// under methods other than this request's.
    VersionIdNotAccepted {
        /// The token the request stated, which travels in the `<ArgumentValue>`.
        version_id: String,
    },
}

/// The character S3's `MethodNotAllowed` document separates the WORDS of a resource type with.
const RESOURCE_TYPE_WORD_SEPARATOR: char = '_';

/// The sub-resources S3 names a resource by a name the SELECTOR does not state in full, with
/// the token the `<ResourceType>` spells that resource out as.
///
/// Recorded behaviour, read off the refusals this corpus holds: `?logging` addresses the
/// bucket's LOGGING STATUS (the document the model carries on it is `BucketLoggingStatus`) and
/// is named `LOGGING_STATUS`; `?object-lock` addresses the bucket's OBJECT LOCK CONFIGURATION
/// (`ObjectLockConfiguration`) and is named for that whole document; and `?retention` and
/// `?legal-hold` address an object's Object Lock retention and its Object Lock legal hold
/// (`ObjectLockRetention` and `ObjectLockLegalHold`,
/// `smithy_query(query="operation",operation="GetObjectRetention,GetObjectLegalHold")`), which
/// the tokens name in full — the legal hold's as one word, the way the recording spells it.
/// Every other selector of this model names its own resource, whose words [`resource_type`]
/// spells out; a name that selects no resource of the address reaches neither.
pub const SUBRESOURCE_RESOURCE_TYPES: &[(&str, &str)] = &[
    ("legal-hold", "OBJECT_LOCK_LEGALHOLD"),
    ("logging", "LOGGING_STATUS"),
    ("object-lock", "OBJECT_LOCK_CONFIGURATION"),
    ("retention", "OBJECT_LOCK_RETENTION"),
];

/// How S3's `MethodNotAllowed` document names the kind of resource a sub-resource selector
/// addresses: S3's own token for that RESOURCE — its name in upper case, with its words
/// separated by [`RESOURCE_TYPE_WORD_SEPARATOR`] rather than run together.
///
/// Recorded behaviour, in every refusal of this class this corpus holds: `ACL` for `?acl`,
/// `VERSIONING` for `?versioning`, `ENCRYPTION` for `?encryption`, `LOCATION` for `?location`,
/// `ACCELERATE` for `?accelerate`, [`crate::state::TORRENT_RESOURCE_TYPE`] for `?torrent`,
/// `REQUEST_PAYMENT` for `?requestPayment` and `POLICY_STATUS` for `?policyStatus` — a resource
/// of one word is that word, and a resource of several carries the separator between them
/// however the SELECTOR spells the boundary (a hump, a hyphen). A selector S3 names its
/// resource otherwise carries S3's token for it ([`SUBRESOURCE_RESOURCE_TYPES`]), so the member
/// names the resource rather than transforming the query key.
#[must_use]
pub fn resource_type(subresource: &str) -> String {
    if let Some((_, named)) = SUBRESOURCE_RESOURCE_TYPES
        .iter()
        .find(|(selector, _)| *selector == subresource)
    {
        return (*named).to_string();
    }
    let mut token = String::with_capacity(subresource.len() + 2);
    for (index, character) in subresource.char_indices() {
        match character {
            '-' | '.' | '_' => token.push(RESOURCE_TYPE_WORD_SEPARATOR),
            _ => {
                if index > 0
                    && character.is_ascii_uppercase()
                    && !token.ends_with(RESOURCE_TYPE_WORD_SEPARATOR)
                {
                    token.push(RESOURCE_TYPE_WORD_SEPARATOR);
                }
                token.push(character.to_ascii_uppercase());
            }
        }
    }
    token
}

/// What a request of `method` whose raw query string is `query` (without its `?`) is refused
/// for, or `None` for one whose address says nothing against it.
///
/// The PARAMETER is judged before the METHOD: a `versionId` is read by the operation the
/// request addresses, so a method that binds no operation on the selected sub-resource reads no
/// version id either, and a request stating one against it has named a parameter no operation
/// of that address takes (recorded behaviour: a `DELETE` of an object sub-resource stating a
/// `versionId` is refused `InvalidArgument` for the parameter rather than for the method). A
/// request stating no version id, or one the addressed operation does read, is then judged on
/// the method alone.
///
/// `OPTIONS` is judged by none of it: a preflight asks what the resource ALLOWS rather than
/// acting on it, and what S3 answers one is read off the addressed bucket's own cors
/// configuration (see [`super::cors_preflight`]). `HEAD` is served wherever `GET` is — it "is
/// identical to GET except that the server MUST NOT send content" (RFC 9110 §9.3.2) — so a
/// sub-resource whose row carries the one serves the other.
#[must_use]
pub fn addressing_fault(method: &str, query: &str) -> Option<AddressingFault> {
    if method == super::cors_preflight::PREFLIGHT_METHOD {
        return None;
    }
    let subresource = selected_subresource(query)?;
    let methods = SUBRESOURCE_METHODS
        .iter()
        .find(|(selector, _)| *selector == subresource)
        .map(|(_, methods)| *methods)?;
    let served = serves(methods, method);
    if let Some(stated) = stated_version_id(query) {
        let addressed_by_a_version =
            served && VERSION_ADDRESSED_SUBRESOURCES.contains(&subresource);
        if !addressed_by_a_version {
            return Some(AddressingFault::VersionIdNotAccepted {
                version_id: stated,
            });
        }
    }
    (!served).then(|| AddressingFault::MethodNotAllowed {
        method: method.to_string(),
        resource_type: resource_type(subresource),
    })
}

/// Whether a sub-resource whose row binds `methods` serves a request of `method`.
fn serves(methods: &[&str], method: &str) -> bool {
    methods.contains(&method) || (method == "HEAD" && methods.contains(&"GET"))
}

/// What a request of `method` whose address names a bucket the published naming rules RESERVE
/// to another S3 resource kind is refused for when its query selects a sub-resource of a
/// bucket, or `None` when it selects none.
///
/// Every sub-resource of this model is a sub-resource OF a bucket or OF an object, and this
/// model's route templates bind each of them under the `{Bucket}` label
/// ([`SUBRESOURCE_METHODS`] is read off those templates). A name the rules reserve to an access
/// point alias, an Object Lambda Access Point alias or a Multi-Region Access Point alias
/// addresses that KIND of resource, none of which carries a general purpose bucket's
/// sub-resources, so no method serves any operation on a sub-resource selected at such an
/// address — the same statement [`addressing_fault`] makes about a method a sub-resource binds
/// no operation under, carrying the same refusal: `MethodNotAllowed` (405) with the `<Method>`
/// the request used and the `<ResourceType>` S3's own token for the resource it was used
/// against. A request told the BUCKET does not exist would
/// be sent to create a bucket it never named.
///
/// `OPTIONS` is judged by none of it, for the reason [`addressing_fault`] gives.
#[must_use]
pub fn unserved_subresource_fault(method: &str, query: &str) -> Option<AddressingFault> {
    if method == super::cors_preflight::PREFLIGHT_METHOD {
        return None;
    }
    let subresource = selected_subresource(query)?;
    Some(AddressingFault::MethodNotAllowed {
        method: method.to_string(),
        resource_type: resource_type(subresource),
    })
}

/// The sub-resource `query` selects — the FIRST name of this model's own catalog it states that
/// is a resource of the address — or `None` for a query selecting none.
///
/// A query naming TWO of them is refused for that before this is asked
/// ([`super::conflicting_subresources`]), so the first is the one the request addressed.
fn selected_subresource(query: &str) -> Option<&str> {
    query
        .split('&')
        .filter(|parameter| !parameter.is_empty())
        .map(|parameter| parameter.split('=').next().unwrap_or(parameter))
        .filter_map(|name| {
            super::unattributed_claim::SUBRESOURCE_QUERY_NAMES
                .iter()
                .find(|published| **published == name)
                .copied()
        })
        .find(|subresource| {
            !super::conflicting_subresources::NAMES_NO_RESOURCE_OF_THE_ADDRESS
                .contains(subresource)
        })
}

/// The `versionId` `query` states, decoded as the request spelled it, or `None` for a query
/// stating none.
///
/// A parameter stated with no `=` at all states the EMPTY value, which is a token too: it names
/// no version either, and the `<ArgumentValue>` carries it as sent.
fn stated_version_id(query: &str) -> Option<String> {
    query
        .split('&')
        .filter(|parameter| !parameter.is_empty())
        .find_map(|parameter| {
            let (name, value) = match parameter.split_once('=') {
                Some((name, value)) => (name, value),
                None => (parameter, ""),
            };
            (super::sigv4::percent_decoded(name) == crate::state::VERSION_ID_ARGUMENT)
                .then(|| super::sigv4::percent_decoded(value))
        })
}

/// The operation that answers the refusal, holding the codec it renders the envelope with.
pub struct RefuseSubresourceAddressing {
    /// This service's own protocol, built ONCE (the service's constructor builds this
    /// operation): the envelope a refusal of this service goes out in — the bare `<Error>`
    /// root, and the `x-amz-request-id` / `x-amz-id-2` pair S3 names every answer by.
    protocol: UnwrappedXmlRestXml,
}

impl RefuseSubresourceAddressing {
    /// Build the refusal operation. INFALLIBLE, and it holds no state: what it answers is read
    /// from the request it is handed.
    #[must_use]
    pub fn new() -> Self {
        Self {
            protocol: UnwrappedXmlRestXml::new(),
        }
    }

    /// The envelope `fault` goes out in: its own code and status, the fixed sentence that class
    /// publishes, and the members its document names the method or the argument by.
    fn refusal(&self, fault: &AddressingFault) -> Option<RtResponse> {
        let (code, status, message, detail) = match fault {
            AddressingFault::MethodNotAllowed {
                method,
                resource_type,
            } => (
                crate::state::METHOD_NOT_ALLOWED_CODE,
                crate::state::METHOD_NOT_ALLOWED_STATUS,
                crate::state::METHOD_NOT_ALLOWED_MESSAGE.to_string(),
                crate::scaffolded::ErrorDetail::Method {
                    method: method.clone(),
                    resource_type: Some(resource_type.clone()),
                },
            ),
            AddressingFault::VersionIdNotAccepted { version_id } => (
                crate::state::INVALID_ARGUMENT_CODE,
                crate::state::INVALID_ARGUMENT_STATUS,
                VERSION_ID_NOT_ACCEPTED_MESSAGE.to_string(),
                crate::scaffolded::ErrorDetail::Argument {
                    name: crate::state::VERSION_ID_ARGUMENT.to_string(),
                    value: Some(version_id.clone()),
                },
            ),
        };
        self.protocol
            .serialize_error(
                &crate::scaffolded::UnmodeledWithDetail { message, detail },
                &crate::scaffolded::UNMODELED_SCHEMA,
                code,
                status,
            )
            .ok()
    }
}

impl Default for RefuseSubresourceAddressing {
    fn default() -> Self {
        Self::new()
    }
}

impl ErasedOperation for RefuseSubresourceAddressing {
    fn run<'r>(
        &'r self,
        svc: &'r dyn Service,
        req: &'r RtRequest,
        _ctx: &'r OperationContext<'r>,
    ) -> BoxFuture<'r, RtResponse> {
        Box::pin(async move {
            // Read the same way the seam that routed the request here read it, so the answer is
            // about the address this request really carries. A request whose address says
            // nothing against it cannot be routed here; if one ever were, it keeps the
            // framework's own answer rather than being refused for nothing.
            //
            // The RESERVED-NAME reading stands behind the sub-resource one: a request whose
            // address names a bucket the published rules reserve to another S3 resource kind
            // selects a sub-resource no operation of that address serves
            // ([`unserved_subresource_fault`]), and WHICH names those are is resolved by the
            // routing seam, which reads the address in the PATH-STYLE form every route of this
            // service is bound in. Both readings refuse such a request the same way — the method
            // the request used and S3's token for the resource it used it against, both of which
            // are read here — so the fault rendered is the same whichever of them routed it.
            let query = super::wire::request_query(req.uri());
            match addressing_fault(req.method(), query)
                .or_else(|| unserved_subresource_fault(req.method(), query))
                .as_ref()
                .and_then(|fault| self.refusal(fault))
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

    /// RULE: a method a sub-resource serves no operation on is refused for the method, naming
    /// S3's token for the resource it was used against, and a `versionId` stated at an address
    /// no operation of this model reads one at is refused for the argument first.
    #[test]
    fn an_address_is_refused_for_the_method_it_used_and_the_version_it_named() {
        // The rows differ along what the rule generalises over: which sub-resource is selected
        // (an object's and a bucket's, one spelled in camel case and one hyphenated), which
        // method it is used with (each of the five this model binds, and `HEAD` standing in for
        // `GET`), whether the query states a version id, where in the query it sits, and how it
        // is spelled (a value, an empty value, a bare name, a percent-encoded one).
        let rows: [(&str, &str, &str, Option<AddressingFault>); 24] = [
            ("a bucket's versioning read", "GET", "versioning", None),
            ("a bucket's versioning write", "PUT", "versioning", None),
            (
                "a DELETE of the same sub-resource",
                "DELETE",
                "versioning",
                Some(AddressingFault::MethodNotAllowed {
                    method: "DELETE".to_string(),
                    resource_type: "VERSIONING".to_string(),
                }),
            ),
            (
                "a DELETE of an access control list",
                "DELETE",
                "acl",
                Some(AddressingFault::MethodNotAllowed {
                    method: "DELETE".to_string(),
                    resource_type: "ACL".to_string(),
                }),
            ),
            (
                "a DELETE of a torrent",
                "DELETE",
                "torrent",
                Some(AddressingFault::MethodNotAllowed {
                    method: "DELETE".to_string(),
                    resource_type: "TORRENT".to_string(),
                }),
            ),
            (
                "a PUT of a read-only sub-resource spelled in camel case",
                "PUT",
                "policyStatus",
                Some(AddressingFault::MethodNotAllowed {
                    method: "PUT".to_string(),
                    resource_type: "POLICY_STATUS".to_string(),
                }),
            ),
            (
                "a DELETE of a sub-resource spelled in two words",
                "DELETE",
                "object-lock",
                Some(AddressingFault::MethodNotAllowed {
                    method: "DELETE".to_string(),
                    resource_type: "OBJECT_LOCK_CONFIGURATION".to_string(),
                }),
            ),
            (
                "a DELETE of a bucket's request payment configuration",
                "DELETE",
                "requestPayment",
                Some(AddressingFault::MethodNotAllowed {
                    method: "DELETE".to_string(),
                    resource_type: "REQUEST_PAYMENT".to_string(),
                }),
            ),
            (
                "a DELETE of an object's Object Lock retention",
                "DELETE",
                "retention",
                Some(AddressingFault::MethodNotAllowed {
                    method: "DELETE".to_string(),
                    resource_type: "OBJECT_LOCK_RETENTION".to_string(),
                }),
            ),
            (
                "a DELETE of an object's Object Lock legal hold",
                "DELETE",
                "legal-hold",
                Some(AddressingFault::MethodNotAllowed {
                    method: "DELETE".to_string(),
                    resource_type: "OBJECT_LOCK_LEGALHOLD".to_string(),
                }),
            ),
            (
                "a GET of a sub-resource only POST serves",
                "GET",
                "restore",
                Some(AddressingFault::MethodNotAllowed {
                    method: "GET".to_string(),
                    resource_type: "RESTORE".to_string(),
                }),
            ),
            ("a POST of that same sub-resource", "POST", "restore", None),
            ("a HEAD of a sub-resource GET serves", "HEAD", "tagging", None),
            (
                "a HEAD of one GET does not",
                "HEAD",
                "restore",
                Some(AddressingFault::MethodNotAllowed {
                    method: "HEAD".to_string(),
                    resource_type: "RESTORE".to_string(),
                }),
            ),
            ("a preflight of any sub-resource", "OPTIONS", "acl", None),
            (
                "a version id on a method the sub-resource serves no call under",
                "DELETE",
                "legal-hold&versionId=3HL4kqtJlcpXroDTDmJrmSpXd3dIbrHY",
                Some(AddressingFault::VersionIdNotAccepted {
                    version_id: "3HL4kqtJlcpXroDTDmJrmSpXd3dIbrHY".to_string(),
                }),
            ),
            (
                "a version id on a method a version-addressed sub-resource does serve",
                "GET",
                "legal-hold&versionId=3HL4kqtJlcpXroDTDmJrmSpXd3dIbrHY",
                None,
            ),
            (
                "a version id on a sub-resource no call addresses by one",
                "GET",
                "torrent&versionId=3HL4kqtJlcpXroDTDmJrmSpXd3dIbrHY",
                Some(AddressingFault::VersionIdNotAccepted {
                    version_id: "3HL4kqtJlcpXroDTDmJrmSpXd3dIbrHY".to_string(),
                }),
            ),
            (
                "the same with the version id stated first",
                "GET",
                "versionId=abc&torrent",
                Some(AddressingFault::VersionIdNotAccepted {
                    version_id: "abc".to_string(),
                }),
            ),
            (
                "the same with the parameter stated bare",
                "GET",
                "torrent&versionId",
                Some(AddressingFault::VersionIdNotAccepted {
                    version_id: String::new(),
                }),
            ),
            (
                "a percent-encoded version id",
                "GET",
                "torrent&versionId=a%2Fb",
                Some(AddressingFault::VersionIdNotAccepted {
                    version_id: "a/b".to_string(),
                }),
            ),
            (
                "a version id on one that is addressed by one",
                "GET",
                "acl&versionId=abc",
                None,
            ),
            (
                "a version id beside the SDK's own call marker alone",
                "GET",
                "x-id=GetObject&versionId=abc",
                None,
            ),
            ("no query at all", "GET", "", None),
        ];
        for (case, method, query, expected) in rows {
            let actual = addressing_fault(method, query);
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: every sub-resource this model's route templates name carries a row, and only a
    /// name that selects a resource of the address does.
    #[test]
    fn the_catalog_names_every_subresource_that_selects_a_resource() {
        for (selector, methods) in SUBRESOURCE_METHODS {
            assert!(
                super::super::unattributed_claim::SUBRESOURCE_QUERY_NAMES.contains(selector),
                "case {selector:?}: a row must name one of this model's own sub-resource \
                 selectors"
            );
            assert!(
                !methods.is_empty(),
                "case {selector:?}: a sub-resource with no method serves no operation at all"
            );
        }
        for name in super::super::unattributed_claim::SUBRESOURCE_QUERY_NAMES {
            let named = SUBRESOURCE_METHODS
                .iter()
                .any(|(selector, _)| selector == name);
            let selects_a_resource = !super::super::conflicting_subresources::
                NAMES_NO_RESOURCE_OF_THE_ADDRESS
                .contains(name);
            assert_eq!(
                named, selects_a_resource,
                "case {name:?}: expected a row for it: {selects_a_resource}, got {named}"
            );
        }
        for subresource in VERSION_ADDRESSED_SUBRESOURCES {
            assert!(
                SUBRESOURCE_METHODS
                    .iter()
                    .any(|(selector, _)| selector == subresource),
                "case {subresource:?}: a version-addressed sub-resource must be one of this \
                 model's own"
            );
        }
    }

    /// RULE: the `<ResourceType>` of a `MethodNotAllowed` refusal is S3's own token for the
    /// addressed resource — its name in upper case, its words separated rather than run
    /// together.
    #[test]
    fn a_resource_type_names_the_resource_word_by_word() {
        // The rows differ along what the rule generalises over: how the SELECTOR spells the
        // boundary between the resource's words (one word, a hump, one hyphen, two hyphens,
        // several humps) and whether S3 names the resource by the selector's own name at all.
        let rows: [(&str, &str); 12] = [
            ("acl", "ACL"),
            ("torrent", "TORRENT"),
            ("location", "LOCATION"),
            ("accelerate", "ACCELERATE"),
            ("requestPayment", "REQUEST_PAYMENT"),
            ("policyStatus", "POLICY_STATUS"),
            ("ownershipControls", "OWNERSHIP_CONTROLS"),
            ("metadataAnnotationTable", "METADATA_ANNOTATION_TABLE"),
            ("default-storage-class", "DEFAULT_STORAGE_CLASS"),
            ("logging", "LOGGING_STATUS"),
            ("object-lock", "OBJECT_LOCK_CONFIGURATION"),
            ("retention", "OBJECT_LOCK_RETENTION"),
        ];
        for (subresource, expected) in rows {
            let actual = resource_type(subresource);
            assert_eq!(
                actual, expected,
                "case {subresource:?}: expected {expected:?}, got {actual:?}"
            );
        }
        // And the token the `?torrent` refusal of this crate's own handler names is the one this
        // mapping resolves, so one sub-resource is not named two ways.
        let torrent = resource_type("torrent");
        assert_eq!(
            torrent,
            crate::state::TORRENT_RESOURCE_TYPE,
            "case \"torrent\": expected {:?}, got {torrent:?}",
            crate::state::TORRENT_RESOURCE_TYPE
        );
    }

    /// RULE: every sub-resource of this model resolves to a token spelled the way S3 spells a
    /// resource type — upper case, words separated by `_` — and the table of resources named
    /// otherwise names only sub-resources this model binds.
    #[test]
    fn every_subresource_resolves_to_a_resource_type_token() {
        for (selector, _) in SUBRESOURCE_METHODS {
            let token = resource_type(selector);
            assert!(
                !token.is_empty()
                    && token.chars().all(|character| {
                        character.is_ascii_uppercase()
                            || character.is_ascii_digit()
                            || character == RESOURCE_TYPE_WORD_SEPARATOR
                    }),
                "case {selector:?}: expected an upper-case, {RESOURCE_TYPE_WORD_SEPARATOR:?}-\
                 separated token, got {token:?}"
            );
        }
        for (selector, named) in SUBRESOURCE_RESOURCE_TYPES {
            assert!(
                SUBRESOURCE_METHODS
                    .iter()
                    .any(|(bound, _)| bound == selector),
                "case {selector:?}: a named resource must be one this model binds"
            );
            assert_ne!(
                *named,
                selector.to_ascii_uppercase(),
                "case {selector:?}: a row is for a resource the selector does not name, got \
                 {named:?}"
            );
        }
    }
}
