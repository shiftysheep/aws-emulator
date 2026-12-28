// SPDX-License-Identifier: CC0-1.0

//! A bucket's WEBSITE configuration: the record `PutBucketWebsite` stores and
//! `GetBucketWebsite` reports, the published limits and HTTP status classes its members are
//! judged against, and the schema a `WebsiteConfiguration` document has to validate against
//! before any of it is read.

use super::*;

/// How many routing rules one bucket's website configuration may carry.
///
/// The published limitation, from `PutBucketWebsite`'s own documentation: "Amazon S3 has a
/// limitation of 50 routing rules per website configuration. If you require more than 50
/// routing rules, you can use object redirect." The model bounds `RoutingRules` at neither
/// end (`smithy_query(query="shape",shape="RoutingRules")`), so this check is what enforces
/// the limitation, and it also bounds what one bucket's record parks in this process's
/// memory — a put past it is refused rather than recorded.
pub const MAX_WEBSITE_ROUTING_RULES: usize = 50;

/// The lowest and highest HTTP status a `Redirect$HttpRedirectCode` may name.
///
/// "The HTTP redirect code to use on the response" (that member's own documentation): a
/// response code that redirects is one the HTTP specifications define for redirection — 301
/// through 308 — other than the 300 that asks the client to choose among representations
/// rather than naming one to follow, which S3's own refusal of a code outside the class states
/// ([`WebsiteConfigurationRejection::InvalidHttpRedirectCode`]). The model types the member as
/// a plain string (`smithy_query(query="shape",shape="HttpRedirectCode")`), so nothing refuses
/// a non-redirect code before the store does.
///
/// One value INSIDE those bounds is not a redirect either: [`UNUSED_REDIRECT_CODE`].
pub const HTTP_REDIRECT_CODES: std::ops::RangeInclusive<u16> = 301..=308;

/// The one status inside [`HTTP_REDIRECT_CODES`] that names no redirect: 306, which the HTTP
/// specifications record as "(Unused)" (RFC 9110 §15.4.7, *306 (Unused)* — "the 306 status code
/// was defined in a previous version of this specification, is no longer used, and the code is
/// reserved"). A response can never carry it, so a redirect stated with it could never be made.
pub const UNUSED_REDIRECT_CODE: u16 = 306;

/// Every HTTP status code of the 3xx, 4xx and 5xx classes the HTTP specification DEFINES a
/// response for.
///
/// Source: RFC 9110 §15, *Status Codes* — the redirection, client-error and server-error codes
/// it gives a response to, which is 300 through 308 less the reserved
/// [`UNUSED_REDIRECT_CODE`], 400 through 417 beside 421, 422 and 426, and 500 through 505. The
/// two codes it reserves as "(Unused)" are absent, and so is every status defined outside it
/// (the WebDAV and content-negotiation extensions above 505, the conditional and rate-limit
/// codes above 426) — a status this specification gives no response to is one S3's website
/// endpoint can never answer with, so a rule conditioned on one would never be applied and a
/// redirect stated with one could never be made: such a configuration is refused rather than
/// recorded.
///
/// Ascending, so [`status_code_is_defined`] can read it by binary search, and it is the ONE
/// catalog both status members of this document are judged against — the redirect code and the
/// error code the rule is conditioned on — so the two cannot drift apart on which codes exist.
pub const DEFINED_HTTP_STATUS_CODES: &[u16] = &[
    // 3xx — redirection, less the reserved 306.
    300, 301, 302, 303, 304, 305, 307, 308, //
    // 4xx — client error, less the reserved 418.
    400, 401, 402, 403, 404, 405, 406, 407, 408, 409, 410, 411, 412, 413, 414, 415, 416, 417,
    421, 422, 426, //
    // 5xx — server error.
    500, 501, 502, 503, 504, 505,
];

/// Whether `code` is a status the HTTP specification defines a response for
/// ([`DEFINED_HTTP_STATUS_CODES`]).
#[must_use]
pub fn status_code_is_defined(code: u16) -> bool {
    DEFINED_HTTP_STATUS_CODES.binary_search(&code).is_ok()
}

/// The lowest and highest HTTP status a `Condition$HttpErrorCodeReturnedEquals` may name.
///
/// "The HTTP error code when the redirect is applied. In the event of an error, if the error
/// code equals this value, then the specified redirect is applied" (that member's own
/// documentation): only a response that IS an error can equal it, which S3's own refusal of a
/// code outside them states as the 4xx and 5xx classes
/// ([`WebsiteConfigurationRejection::InvalidHttpErrorCode`]) and which it bounds at the last
/// server-error status the HTTP specification defines (505, *HTTP Version Not Supported*). The
/// model types the member as a plain string
/// (`smithy_query(query="shape",shape="HttpErrorCodeReturnedEquals")`), so nothing refuses such
/// a value before the store does.
///
/// A value inside those bounds that the specification defines no response for is not an error
/// code either ([`DEFINED_HTTP_STATUS_CODES`]).
pub const HTTP_ERROR_CODES: std::ops::RangeInclusive<u16> = 400..=505;

/// Whether `code` is one a `Redirect$HttpRedirectCode` may name: a status of the published
/// class ([`HTTP_REDIRECT_CODES`]) the specification defines a response for.
#[must_use]
pub fn is_a_website_redirect_code(code: u16) -> bool {
    HTTP_REDIRECT_CODES.contains(&code) && status_code_is_defined(code)
}

/// Whether `code` is one a `Condition$HttpErrorCodeReturnedEquals` may name: a status of the
/// published class ([`HTTP_ERROR_CODES`]) the specification defines a response for.
#[must_use]
pub fn is_a_website_error_code(code: u16) -> bool {
    HTTP_ERROR_CODES.contains(&code) && status_code_is_defined(code)
}

/// Where every request to a bucket's website endpoint is redirected, as the
/// `RedirectAllRequestsTo` container of the configuration named it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WebsiteRedirectAllRequestsTo {
    /// `RedirectAllRequestsTo$HostName`, a REQUIRED member: "Name of the host where
    /// requests are redirected."
    pub host_name: String,
    /// `RedirectAllRequestsTo$Protocol`: one of [`PROTOCOL_VALUES`], or `None` when the
    /// container named none. Nothing is stored for an absent protocol because the default
    /// is a property of the REQUEST, not of the configuration — "The default is the
    /// protocol that is used in the original request" (that member's documentation) — so a
    /// reader reports no protocol rather than inventing one.
    pub protocol: Option<String>,
}

/// The condition a stored routing rule applies under: one `Condition` container.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebsiteRoutingCondition {
    /// `Condition$HttpErrorCodeReturnedEquals`: "The HTTP error code when the redirect is
    /// applied."
    pub http_error_code_returned_equals: Option<String>,
    /// `Condition$KeyPrefixEquals`: "The object key name prefix when the redirect is
    /// applied."
    pub key_prefix_equals: Option<String>,
}

impl WebsiteRoutingCondition {
    /// Whether the condition names NEITHER of its two members, in which case there is no
    /// condition to apply the rule under.
    ///
    /// Each member is required when the other is absent — "Required when parent element
    /// `Condition` is specified and sibling `KeyPrefixEquals` is not specified" and the
    /// mirror sentence on the other member — so a container naming neither is one S3
    /// refuses rather than records.
    pub fn is_empty(&self) -> bool {
        self.http_error_code_returned_equals.is_none() && self.key_prefix_equals.is_none()
    }
}

/// Where a stored routing rule redirects to: one `Redirect` container.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebsiteRedirect {
    /// `Redirect$HostName`: "The host name to use in the redirect request."
    pub host_name: Option<String>,
    /// `Redirect$HttpRedirectCode`, within [`HTTP_REDIRECT_CODES`].
    pub http_redirect_code: Option<String>,
    /// `Redirect$Protocol`: one of [`PROTOCOL_VALUES`].
    pub protocol: Option<String>,
    /// `Redirect$ReplaceKeyPrefixWith`: "The object key prefix to use in the redirect
    /// request." Mutually exclusive with [`Self::replace_key_with`].
    pub replace_key_prefix_with: Option<String>,
    /// `Redirect$ReplaceKeyWith`: "The specific object key to use in the redirect request."
    pub replace_key_with: Option<String>,
}

/// The header the website redirect location travels in — `WebsiteRedirectLocation`'s own
/// binding (`smithy_query(query="operation",operation="PutObject")`), and the name the value is
/// held under in the object's metadata: "Amazon S3 stores the value of this header in the object
/// metadata" (`PutObjectRequest$WebsiteRedirectLocation`).
///
/// Which is why it is read beside the `x-amz-meta-` pairs where the metadata a write carries is
/// measured against its published ceiling ([`super::submitted_metadata_bytes`]).
pub const WEBSITE_REDIRECT_LOCATION_HEADER: &str = "x-amz-website-redirect-location";

/// The prefixes a value of the object member `WebsiteRedirectLocation` has to begin with.
///
/// "If the bucket is configured as a website, redirects requests for this object to another
/// object in the same bucket or to an external URL"
/// (`PutObjectRequest$WebsiteRedirectLocation`, bound to the `x-amz-website-redirect-location`
/// header): the value is the `Location` the website endpoint would later answer with, so it
/// has to be addressable — an absolute URL under either scheme, or a path on the website host
/// itself. The three are the ones S3's own refusal of a value outside them names
/// ([`INVALID_REDIRECT_LOCATION_MESSAGE`]); the model types the member as a plain string
/// (`smithy_query(query="shape",shape="WebsiteRedirectLocation")`), so nothing refuses a
/// value that is none of them before this does.
pub const WEBSITE_REDIRECT_LOCATION_PREFIXES: [&str; 3] = ["http://", "https://", "/"];

/// The error code S3 answers a `WebsiteRedirectLocation` outside
/// [`WEBSITE_REDIRECT_LOCATION_PREFIXES`] with, and the HTTP status it is rendered at: a
/// value in a named header that is not valid for the request, which is a 400.
pub const INVALID_REDIRECT_LOCATION_CODE: &str = "InvalidRedirectLocation";
/// See [`INVALID_REDIRECT_LOCATION_CODE`].
pub const INVALID_REDIRECT_LOCATION_STATUS: u16 = 400;
/// See [`INVALID_REDIRECT_LOCATION_CODE`] — the sentence that code carries, which is ENTIRELY
/// fixed text: it states the requirement rather than anything about the value submitted.
pub const INVALID_REDIRECT_LOCATION_MESSAGE: &str =
    "The website redirect location must have a prefix of 'http://' or 'https://' or '/'.";

/// Whether `value` is a website redirect location S3 stores on an object: one beginning with
/// one of [`WEBSITE_REDIRECT_LOCATION_PREFIXES`].
///
/// The ONE reading for every write that carries the member — the single-request writes, the
/// copy and the initiation of a multipart upload — so a value one of them refuses cannot be
/// stored by another.
#[must_use]
pub fn website_redirect_location_is_addressable(value: &str) -> bool {
    WEBSITE_REDIRECT_LOCATION_PREFIXES
        .iter()
        .any(|prefix| value.starts_with(prefix))
}

/// One `RoutingRule` of a bucket's website configuration: when a redirect is applied, and
/// where to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WebsiteRoutingRule {
    /// `RoutingRule$Condition`, or `None` when the rule names none — in which case the
    /// redirect applies to every request.
    pub condition: Option<WebsiteRoutingCondition>,
    /// `RoutingRule$Redirect`, a REQUIRED member.
    pub redirect: WebsiteRedirect,
}

/// One bucket's website configuration, as `PutBucketWebsite` last set it.
///
/// Two shapes of configuration, which the container's own documentation keeps apart: one
/// that redirects EVERY request ([`Self::redirect_all_requests_to`] alone — "If you specify
/// this property, you can't specify any other property"), and one that serves the bucket as
/// a website, which "must provide an index document for the bucket" and may add an error
/// document and routing rules. [`validate_website_configuration`] is what keeps a stored
/// configuration to one of those two shapes.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BucketWebsite {
    /// `IndexDocument$Suffix`: "A suffix that is appended to a request that is for a
    /// directory on the website endpoint", or `None` for a redirect-everything
    /// configuration.
    pub index_document_suffix: Option<String>,
    /// `ErrorDocument$Key`: "The object key name to use when a 4XX class error occurs", or
    /// `None` when the configuration names no error document.
    pub error_document_key: Option<String>,
    /// `WebsiteConfiguration$RedirectAllRequestsTo`, or `None` for a configuration that
    /// serves the bucket as a website rather than redirecting every request.
    pub redirect_all_requests_to: Option<WebsiteRedirectAllRequestsTo>,
    /// `WebsiteConfiguration$RoutingRules`, in the order the request carried them, and
    /// EMPTY when the configuration carried no `RoutingRules` container.
    ///
    /// A plain `Vec` rather than an `Option`, because "no routing rules" is ONE state here:
    /// the XML boundary parses a `RoutingRules` container that names no `RoutingRule` to the
    /// same absent list as no container at all, so there is nothing for a `None` to mean
    /// that an empty list does not — and a reader reports the container exactly when there
    /// is a rule in it.
    pub routing_rules: Vec<WebsiteRoutingRule>,
}

/// The `<ArgumentValue>` S3's refusal of an ABSENT member carries: the member held no value,
/// which its error document spells as the JSON null literal rather than leaving the element
/// empty.
pub const ABSENT_ARGUMENT_VALUE: &str = "null";

/// The `<ArgumentValue>` S3's refusal of a member that may not be STATED AT ALL beside
/// another carries: the member held a value, which is the whole of what is wrong with it, so
/// the element names the STATE the member was in rather than the value it carried.
///
/// The negation of [`ABSENT_ARGUMENT_VALUE`], and fixed text for the same reason: a client
/// that reads the pair to understand the constraint is told that the member it may not
/// combine was provided, not that the host, suffix or key it provided is an invalid value.
pub const PRESENT_ARGUMENT_VALUE: &str = "not null";

/// Why a website configuration is not one S3 would apply to a bucket, and how S3 refuses it.
///
/// Each variant names the member that is wrong and carries what that member held, and
/// answers the three things S3's own refusal of that member states: the wire code
/// ([`Self::code`]), the sentence (its [`std::fmt::Display`]) and — for a refusal about one
/// member of the document — the `<ArgumentName>` / `<ArgumentValue>` pair naming it
/// ([`Self::argument`]).
///
/// The sentence of each is FIXED text for that class of fault; the only thing interpolated
/// into one is a value the REQUEST carried, where the sentence S3 publishes names it (a
/// rejected status code). Nothing about one request's wording reaches another's refusal.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebsiteConfigurationRejection {
    /// A document that does not validate against the schema S3 publishes for the container
    /// — including one that is not well-formed XML at all. See
    /// [`website_document_rejection`].
    MalformedDocument,
    /// `RedirectAllRequestsTo` beside another member of the container: "If you specify this
    /// property, you can't specify any other property"
    /// (`WebsiteConfiguration$RedirectAllRequestsTo`).
    ///
    /// Carries nothing of the request: what is wrong is that the container was STATED beside
    /// another property, so the refusal names the container and the state it was in
    /// ([`PRESENT_ARGUMENT_VALUE`]) rather than the host it named.
    RedirectAllNotExclusive,
    /// `RedirectAllRequestsTo` naming no host to redirect to: the container's `HostName`
    /// element carried no text, so the configuration redirects every request nowhere.
    ///
    /// Carries nothing of the request: the sentence S3 states for it names the member and
    /// gives an example of the value it owes, and echoes nothing that was sent.
    MissingRedirectAllHostName,
    /// A configuration that neither redirects every request nor names an index document:
    /// "the website configuration must provide an index document for the bucket, because
    /// some requests might not be redirected" (`PutBucketWebsite`'s own documentation).
    NoIndexDocument,
    /// An `IndexDocument$Suffix` that is empty or carries a slash: "The suffix must not be
    /// empty and must not include a slash character" (that member's documentation).
    MalformedIndexDocumentSuffix {
        /// The suffix the request carried, as it spelled it.
        suffix: String,
    },
    /// An `ErrorDocument$Key` that is not an object key: the empty string, which
    /// `ObjectKey`'s `length {min 1}` forbids.
    MalformedErrorDocumentKey {
        /// The key the request carried, as it spelled it.
        key: String,
    },
    /// More routing rules than [`MAX_WEBSITE_ROUTING_RULES`].
    TooManyRoutingRules {
        /// How many the request carried.
        count: usize,
    },
    /// A `Condition` naming neither of its members. See
    /// [`WebsiteRoutingCondition::is_empty`].
    EmptyCondition,
    /// A routing rule's `Redirect` whose `HostName` element carries no text: "the host name to
    /// use in the redirect request" (that member's own documentation), so an element naming no
    /// host states a redirect to nowhere, which the request makes by leaving the element out
    /// — "not required if one of the siblings is present" (the same documentation).
    ///
    /// Carries nothing of the request: the sentence S3 states for it names the member and what
    /// to do instead, and echoes nothing that was sent.
    BlankRedirectHostName,
    /// A `HostName` — on either member that carries one — whose text holds a SPACE, which no
    /// host name holds: "the host name to use in the redirect request" and "name of the host
    /// where requests are redirected" (both members' own documentation), and the redirect is
    /// made to that host, so a value no host can be named by describes a redirect that could
    /// never be followed.
    ///
    /// Carries nothing of the request: the sentence S3 states for it names the element and the
    /// character it may not hold, and echoes neither the host nor the rule it arrived on.
    HostNameWithSpace,
    /// A `Redirect` naming both `ReplaceKeyPrefixWith` and `ReplaceKeyWith`: each "can be
    /// present only if" the other "is not provided" (both members' documentation).
    ConflictingKeyReplacement,
    /// A `Protocol` outside [`PROTOCOL_VALUES`], on either member that carries one. The
    /// sentence S3 refuses it with names the two published values itself and echoes nothing
    /// from the request, so the value is not carried.
    UnsupportedProtocol,
    /// An `HttpRedirectCode` outside [`HTTP_REDIRECT_CODES`].
    InvalidHttpRedirectCode {
        /// The value that is not an HTTP redirect code, as the request spelled it.
        code: String,
    },
    /// An `HttpErrorCodeReturnedEquals` outside [`HTTP_ERROR_CODES`].
    InvalidHttpErrorCode {
        /// The value that is not an HTTP error code, as the request spelled it.
        code: String,
    },
}

impl WebsiteConfigurationRejection {
    /// The wire error code S3 answers this refusal with.
    ///
    /// Three codes from S3's published "Error responses" list, all HTTP 400. A document that
    /// does not satisfy the published schema is [`MALFORMED_XML_CODE`]. A member of the
    /// document whose VALUE — or whose absence — is not one the member may carry is
    /// [`INVALID_ARGUMENT_CODE`], and the refusal names that member in its
    /// `<ArgumentName>` / `<ArgumentValue>` pair ([`Self::argument`]). A document whose
    /// members are each acceptable on their own but which asks for behaviour the service
    /// cannot carry out — a redirect conditioned on a status that is not an error, a rule
    /// naming two replacements for one key, a redirect over a scheme the service does not
    /// make, more rules than a configuration may hold — is [`INVALID_REQUEST_CODE`].
    pub fn code(&self) -> &'static str {
        match self {
            Self::MalformedDocument => MALFORMED_XML_CODE,
            Self::RedirectAllNotExclusive
            | Self::NoIndexDocument
            | Self::MalformedIndexDocumentSuffix { .. }
            | Self::MalformedErrorDocumentKey { .. } => INVALID_ARGUMENT_CODE,
            Self::TooManyRoutingRules { .. }
            | Self::EmptyCondition
            | Self::BlankRedirectHostName
            | Self::HostNameWithSpace
            | Self::ConflictingKeyReplacement
            | Self::UnsupportedProtocol
            | Self::MissingRedirectAllHostName
            | Self::InvalidHttpRedirectCode { .. }
            | Self::InvalidHttpErrorCode { .. } => INVALID_REQUEST_CODE,
        }
    }

    /// The HTTP status this refusal is rendered with: 400 for all three codes
    /// ([`Self::code`]), read from that code's own constant rather than repeated here.
    pub fn status(&self) -> u16 {
        match self.code() {
            MALFORMED_XML_CODE => MALFORMED_XML_STATUS,
            INVALID_REQUEST_CODE => INVALID_REQUEST_STATUS,
            _ => INVALID_ARGUMENT_STATUS,
        }
    }

    /// The `<ArgumentName>` / `<ArgumentValue>` pair S3's error document names the refused
    /// member by, or `None` for a refusal that is about the document as a whole, or about a
    /// rule inside it, rather than about one member of the container.
    ///
    /// The name is the CONTAINER element the value arrived in, as the API publishes it, and
    /// the value is the state that container was in where THAT is what the refusal is about —
    /// [`ABSENT_ARGUMENT_VALUE`] for a member that held nothing at all and
    /// [`PRESENT_ARGUMENT_VALUE`] for one that may not be stated beside another — else the
    /// scalar the member carries.
    ///
    /// Only a refusal [`Self::code`] answers [`INVALID_ARGUMENT_CODE`] names an argument: the
    /// pair is that code's own document (Amazon S3 API Reference, *Error responses*).
    pub fn argument(&self) -> Option<(&'static str, Option<&str>)> {
        match self {
            Self::NoIndexDocument => Some(("IndexDocument", Some(ABSENT_ARGUMENT_VALUE))),
            Self::MalformedIndexDocumentSuffix { suffix } => {
                Some(("IndexDocument", Some(suffix.as_str())))
            }
            Self::MalformedErrorDocumentKey { key } => {
                Some(("ErrorDocument", Some(key.as_str())))
            }
            Self::RedirectAllNotExclusive => {
                Some(("RedirectAllRequestsTo", Some(PRESENT_ARGUMENT_VALUE)))
            }
            _ => None,
        }
    }
}

impl std::fmt::Display for WebsiteConfigurationRejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // The code's own FIXED published text, which states the fault class rather than
            // anything about this document.
            Self::MalformedDocument => write!(f, "{MALFORMED_XML_MESSAGE}"),
            Self::RedirectAllNotExclusive => write!(
                f,
                "RedirectAllRequestsTo cannot be provided in conjunction with other Routing \
                 Rules."
            ),
            Self::NoIndexDocument => write!(
                f,
                "A value for IndexDocument Suffix must be provided if RedirectAllRequestsTo \
                 is empty"
            ),
            Self::MalformedIndexDocumentSuffix { .. } => {
                write!(f, "The IndexDocument Suffix is not well formed")
            }
            Self::MalformedErrorDocumentKey { .. } => {
                write!(f, "The ErrorDocument Key is not well formed")
            }
            Self::TooManyRoutingRules { count } => write!(
                f,
                "{count} routing rules provided, the number of routing rules in a website \
                 configuration is limited to {MAX_WEBSITE_ROUTING_RULES}."
            ),
            Self::EmptyCondition => write!(
                f,
                "Condition cannot be empty. To redirect all requests without a condition, \
                 the condition element shouldn't be present."
            ),
            Self::ConflictingKeyReplacement => write!(
                f,
                "You can only define ReplaceKeyPrefix or ReplaceKey but not both."
            ),
            // The sentence S3 publishes for a redirect naming an EMPTY host: it states what the
            // element may not be and what a request that means the same thing does instead,
            // and echoes nothing of the document.
            Self::BlankRedirectHostName => write!(
                f,
                "The HostName cannot be blank. To redirect within the same domain, the element \
                 should not be present."
            ),
            // The sentence S3 publishes for a host name holding a space: fixed text naming the
            // element and the character, with nothing of the request in it.
            Self::HostNameWithSpace => write!(f, "The HostName cannot contain spaces."),
            Self::UnsupportedProtocol => write!(
                f,
                "Invalid protocol, protocol can be http or https. If not defined the \
                 protocol will be selected automatically."
            ),
            // The sentence S3 publishes for a redirect-all container that provides no host:
            // entirely fixed text, the example included, so nothing of the request reaches it.
            Self::MissingRedirectAllHostName => write!(
                f,
                "A host name must be provided to redirect all requests (e.g. \"example.com\")."
            ),
            // The two status-code sentences are the one place a REQUEST value reaches a
            // website refusal's text: S3 states the class the code had to be in and, in
            // parentheses, the code the request sent.
            Self::InvalidHttpRedirectCode { code } => write!(
                f,
                "The provided HTTP redirect code ({code}) is not valid. Valid codes are 3XX \
                 except 300."
            ),
            Self::InvalidHttpErrorCode { code } => write!(
                f,
                "The provided HTTP error code ({code}) is not valid. Valid codes are 4XX or \
                 5XX."
            ),
        }
    }
}

impl std::error::Error for WebsiteConfigurationRejection {}

/// Whether `configuration` is one S3 applies to a bucket, and what is wrong with it when it
/// is not.
///
/// Checked BEFORE anything is written, so a refused put leaves the bucket's current website
/// configuration exactly as it was — the same order every other bucket subresource put
/// keeps.
///
/// Two of the rules here are ALSO modelled constraints, which the request boundary would
/// refuse before any handler ran — `ErrorDocument$Key`'s `length {min 1}` and `Protocol`'s
/// value set — and S3 publishes a refusal of its own for each, which a boundary refusal
/// cannot state (it carries a code and a sentence, and the key's names the member and echoes
/// what it held). So a document carrying either is withheld from the codec
/// (`crate::service::wire`) and the refusal is read from the request's own document
/// ([`website_document_rejection`]), which is where those two values still exist. They are
/// still checked here because this function, not the wire, is what guards the STORE: a
/// configuration no reader could report back is never recorded, whoever writes it.
pub fn validate_website_configuration(
    configuration: &BucketWebsite,
) -> Result<(), WebsiteConfigurationRejection> {
    if let Some(redirect_all) = &configuration.redirect_all_requests_to {
        // "If you specify this property, you can't specify any other property"
        // (`WebsiteConfiguration$RedirectAllRequestsTo`).
        if configuration.index_document_suffix.is_some()
            || configuration.error_document_key.is_some()
            || !configuration.routing_rules.is_empty()
        {
            return Err(WebsiteConfigurationRejection::RedirectAllNotExclusive);
        }
        // Whether the container PROVIDES a host name is not a question about the value this
        // function is handed: "name of the host where requests are redirected"
        // (`RedirectAllRequestsTo$HostName`) reaches here with the whitespace that surrounded
        // the element's text dropped, as markup around the value rather than part of it
        // ([`host_name_holds_a_space`] reads the value the same way) — so an element that
        // STATED only whitespace and one that stated nothing at all arrive here as the same
        // empty string, and S3 refuses only the second. The question is therefore about the
        // ELEMENT and is answered where the element still exists
        // ([`website_document_rejection`] reads it from the document the request carried, and
        // withholds such a document from the codec in full).
        //
        // The host named still has to be one a host can be NAMED by: the same rule the host of
        // a routing rule's redirect is judged by ([`host_name_holds_a_space`]).
        if host_name_holds_a_space(&redirect_all.host_name) {
            return Err(WebsiteConfigurationRejection::HostNameWithSpace);
        }
        check_protocol(&redirect_all.protocol)?;
        return Ok(());
    }

    // No redirect-everything container, so the configuration serves the bucket as a website
    // and "must provide an index document for the bucket" (`PutBucketWebsite`).
    let Some(suffix) = configuration.index_document_suffix.as_deref() else {
        return Err(WebsiteConfigurationRejection::NoIndexDocument);
    };
    if suffix.is_empty() || suffix.contains('/') {
        return Err(WebsiteConfigurationRejection::MalformedIndexDocumentSuffix {
            suffix: suffix.to_string(),
        });
    }
    if let Some(key) = configuration
        .error_document_key
        .as_deref()
        .filter(|key| key.is_empty())
    {
        return Err(WebsiteConfigurationRejection::MalformedErrorDocumentKey {
            key: key.to_string(),
        });
    }
    if configuration.routing_rules.len() > MAX_WEBSITE_ROUTING_RULES {
        return Err(WebsiteConfigurationRejection::TooManyRoutingRules {
            count: configuration.routing_rules.len(),
        });
    }

    for rule in &configuration.routing_rules {
        if let Some(condition) = rule.condition.as_ref() {
            if condition.is_empty() {
                return Err(WebsiteConfigurationRejection::EmptyCondition);
            }
            if let Some(code) = condition.http_error_code_returned_equals.as_deref() {
                let status = code.parse::<u16>().ok();
                if !status.is_some_and(is_a_website_error_code) {
                    return Err(WebsiteConfigurationRejection::InvalidHttpErrorCode {
                        code: refused_status_code(code),
                    });
                }
            }
        }
        // The host a rule redirects to, judged before the rest of the container the way the
        // redirect-all container's own host is: an element that states no host states a
        // redirect to nowhere, which is what S3's refusal of it says
        // ([`WebsiteConfigurationRejection::BlankRedirectHostName`]).
        if rule
            .redirect
            .host_name
            .as_deref()
            .is_some_and(str::is_empty)
        {
            return Err(WebsiteConfigurationRejection::BlankRedirectHostName);
        }
        // And a host name has to be one a host can be NAMED by, judged by the one rule both
        // members that carry a host name are judged by ([`host_name_holds_a_space`]).
        if rule
            .redirect
            .host_name
            .as_deref()
            .is_some_and(host_name_holds_a_space)
        {
            return Err(WebsiteConfigurationRejection::HostNameWithSpace);
        }
        if rule.redirect.replace_key_prefix_with.is_some()
            && rule.redirect.replace_key_with.is_some()
        {
            return Err(WebsiteConfigurationRejection::ConflictingKeyReplacement);
        }
        check_protocol(&rule.redirect.protocol)?;
        if let Some(code) = rule.redirect.http_redirect_code.as_deref() {
            let status = code.parse::<u16>().ok();
            if !status.is_some_and(is_a_website_redirect_code) {
                return Err(WebsiteConfigurationRejection::InvalidHttpRedirectCode {
                    code: refused_status_code(code),
                });
            }
        }
    }

    Ok(())
}

/// The value S3's refusal of a status code NAMES, as its sentence states it: the status the
/// element stated.
///
/// An element carrying no text states no status at all, which S3 reads as the zero a status
/// defaults to and names in the refusal as that zero ([`ABSENT_STATUS_CODE`]) rather than as
/// the empty text the document carried. Text that states something which is no status — a word,
/// a number outside the class — is named as the document spelled it, since that text is what
/// the caller has to change.
fn refused_status_code(code: &str) -> String {
    match code.trim().is_empty() {
        true => ABSENT_STATUS_CODE.to_string(),
        false => code.to_string(),
    }
}

/// The status a status-code element stating NO text states: zero, which is no HTTP status, and
/// what S3's refusal of such an element names.
const ABSENT_STATUS_CODE: &str = "0";

/// Whether `host_name` holds a SPACE, which no host name holds.
///
/// A host name is "the host name to use in the redirect request" (`Redirect$HostName`) and "name
/// of the host where requests are redirected" (`RedirectAllRequestsTo$HostName`), and the two
/// members name the same thing, so ONE reading for both: a name is made of the labels a host is
/// reached by and a space separates no two of them, so text holding one names no host the
/// redirect could be made to. Every kind of space counts, the tab and the line break a document
/// may spell inside an element included, because none of them is part of a host name either.
///
/// The text is read AS IT WAS BOUND, with no trimming: an element's surrounding whitespace is
/// markup rather than value and the codec has already dropped it, so what is left is the value
/// the caller stated.
pub(super) fn host_name_holds_a_space(host_name: &str) -> bool {
    host_name.chars().any(char::is_whitespace)
}

/// Refuse a `Protocol` value outside [`PROTOCOL_VALUES`].
pub(super) fn check_protocol(protocol: &Option<String>) -> Result<(), WebsiteConfigurationRejection> {
    match protocol.as_deref() {
        Some(value) if !PROTOCOL_VALUES.contains(&value) => {
            Err(WebsiteConfigurationRejection::UnsupportedProtocol)
        }
        _ => Ok(()),
    }
}

/// Every element the published `WebsiteConfiguration` schema declares, with the elements
/// each one may contain — the ROOT element first.
///
/// Source: the `WebsiteConfiguration` shape closure
/// (`smithy_query(query="shape",shape="WebsiteConfiguration,ErrorDocument,IndexDocument,
/// RedirectAllRequestsTo,RoutingRules,RoutingRule,Condition,Redirect",
/// model_path="services/service-com-amazonaws-s3-amazons3/smithy-model/com-amazonaws-s3-amazons3.json")`).
/// Each structure's children are its members under the element name restXml spells them with
/// — their own declared names, none of the closure's members being renamed — and the one
/// list in the closure, `RoutingRules`, under its member's `xmlName` (`RoutingRule`). A
/// member whose target is a plain string is a LEAF, so it declares no child element.
///
/// What makes this a *schema*, rather than a list of words a document may contain: an
/// element is judged against the children of the element it arrived IN, so a declared name
/// in a position the schema does not declare it in fails the same way an undeclared one
/// does.
///
/// `pub`, with [`WEBSITE_DOCUMENT_REQUIRED_ELEMENTS`]: `tests/all/bucket_website_refusals.rs`
/// re-derives both from the model itself, so a model update that renames, adds or removes an
/// element of this closure cannot leave the table behind.
pub const WEBSITE_DOCUMENT_SCHEMA: &[(&str, &[&str])] = &[
    (
        "WebsiteConfiguration",
        &[
            "ErrorDocument",
            "IndexDocument",
            "RedirectAllRequestsTo",
            "RoutingRules",
        ],
    ),
    ("ErrorDocument", &["Key"]),
    ("IndexDocument", &["Suffix"]),
    ("RedirectAllRequestsTo", &["HostName", "Protocol"]),
    ("RoutingRules", &["RoutingRule"]),
    ("RoutingRule", &["Condition", "Redirect"]),
    (
        "Condition",
        &["HttpErrorCodeReturnedEquals", "KeyPrefixEquals"],
    ),
    (
        "Redirect",
        &[
            "HostName",
            "HttpRedirectCode",
            "Protocol",
            "ReplaceKeyPrefixWith",
            "ReplaceKeyWith",
        ],
    ),
];

/// The child element each of [`WEBSITE_DOCUMENT_SCHEMA`]'s containers REQUIRES.
///
/// Source: the same shape closure, whose `required` members are `IndexDocument$Suffix`,
/// `ErrorDocument$Key`, `RedirectAllRequestsTo$HostName` and `RoutingRule$Redirect`. A
/// container that names none of them does not validate against the published schema, however
/// well spelled the children it does name are.
///
/// `pub` for the reason [`WEBSITE_DOCUMENT_SCHEMA`] is: the same test re-derives it from the
/// model.
pub const WEBSITE_DOCUMENT_REQUIRED_ELEMENTS: &[(&str, &str)] = &[
    ("IndexDocument", "Suffix"),
    ("ErrorDocument", "Key"),
    ("RedirectAllRequestsTo", "HostName"),
    ("RoutingRule", "Redirect"),
];

/// What S3 refuses the website document `document` for, read from the DOCUMENT itself rather
/// than from the configuration parsed out of it, or `None` for a document it refuses nothing
/// about.
///
/// Five refusals can only be read here, and each is one the REQUEST BOUNDARY would otherwise
/// answer before `PutBucketWebsite` ran — in a document that carries a code and a sentence and
/// no room for the `<ArgumentName>` / `<ArgumentValue>` pair S3 names a refused member by. So
/// a document this reports a rejection for is withheld from the codec in full
/// (`crate::service::wire`), leaving the operation the ONE place a website document's refusal
/// is worded:
///
/// * a document that does not validate against the schema S3 publishes for it
///   ([`website_document_validates`]) — a misspelled, misnested or invented element, a list
///   container naming no entry, and an element the schema types as a number stating something
///   that is no number — which is a DIFFERENT answer from a refusal of the configuration the
///   document describes: a codec reads an element it does not know by
///   ignoring it, so a document that misspells, misnests or invents an element parses to a
///   configuration MISSING the member that element was meant to carry, and refusing that
///   configuration would state the absence of a member the caller did spell, under a code
///   saying the value was wrong rather than the document;
/// * an `ErrorDocument` whose `Key` is EMPTY, which `ObjectKey`'s `length {min 1}` makes a
///   modelled violation;
/// * a `RedirectAllRequestsTo` whose `HostName` element states NO character data at all, which
///   names no host to redirect to — the one reading that can answer that question, since the
///   codec drops the whitespace around an element's data and an element stating only whitespace
///   STATES a host; and
/// * a `Protocol` outside the two published schemes, which the modelled `Protocol` enum makes
///   one.
///
/// The document's own SHAPE is judged FIRST, before any value it carries and before the
/// exclusivity of the container it names: what S3 answers a document that departs from the
/// published schema is that the document did not validate, whatever the configuration it
/// parses to would be refused for.
///
/// Read from the document and not from the input because that is the only place these values
/// survive: a parsed input carries no element the codec did not know, carries nothing at
/// all for a request the boundary refused, and carries no element's data as the document spelled
/// it.
pub fn website_document_rejection(document: &[u8]) -> Option<WebsiteConfigurationRejection> {
    if !website_document_validates(document) {
        return Some(WebsiteConfigurationRejection::MalformedDocument);
    }
    // The EXCLUSIVITY of a redirect-all container is judged ahead of the values inside the
    // document, because it is about the document as a whole: "if you specify this property,
    // you can't specify any other property" (`WebsiteConfiguration$RedirectAllRequestsTo`), so
    // a document that specifies another is refused for that whatever the values it carries
    // say — which is the refusal `validate_website_configuration` makes of the configuration
    // such a document parses to, in the same order, so the two cannot disagree about which
    // fault a document carrying several is refused for.
    if website_document_redirects_all_beside_another_member(document) {
        return Some(WebsiteConfigurationRejection::RedirectAllNotExclusive);
    }
    if website_document_names_empty_error_document_key(document) {
        return Some(WebsiteConfigurationRejection::MalformedErrorDocumentKey {
            key: String::new(),
        });
    }
    // A redirect-all container whose `HostName` element states NO CHARACTER DATA AT ALL names
    // no host to redirect to, which is the one thing that container is for — so S3 answers the
    // sentence stating that a host name has to be provided
    // ([`WebsiteConfigurationRejection::MissingRedirectAllHostName`]) rather than storing a
    // configuration that cannot redirect. An element that states whitespace states a value, and
    // this is the only reading that can tell the two apart: the codec drops the whitespace
    // around an element's data as markup, so both reach the operation as the empty string
    // ([`website_document_names_an_empty_child`] says it in full).
    if website_document_names_an_empty_child(document, REDIRECT_ALL_ELEMENT, "HostName") {
        return Some(WebsiteConfigurationRejection::MissingRedirectAllHostName);
    }
    website_document_names_unsupported_protocol(document)
        .then_some(WebsiteConfigurationRejection::UnsupportedProtocol)
}

/// Whether `document` states a `RedirectAllRequestsTo` beside another member of the container
/// it belongs to — the state [`WebsiteConfigurationRejection::RedirectAllNotExclusive`] is
/// about.
///
/// Read from the DOCUMENT rather than from the configuration parsed out of it for the reason
/// [`website_document_rejection`] gives: a document this module reports a rejection for is
/// withheld from the codec in full, so by the time the operation runs the parsed input carries
/// nothing — and the state is still the one S3 refuses the document for.
///
/// The siblings are the other members the published schema declares for that container
/// ([`WEBSITE_DOCUMENT_SCHEMA`]'s root row), so a member added to the model is judged here
/// without this reader being changed. Only the root's own children count: the same element
/// name inside another container is a different member, which is what the schema walk that
/// has already run judges.
fn website_document_redirects_all_beside_another_member(document: &[u8]) -> bool {
    let root = WEBSITE_DOCUMENT_SCHEMA
        .iter()
        .find(|(element, _)| *element == WEBSITE_CONFIGURATION_ELEMENT);
    let Some((_, members)) = root else {
        return false;
    };
    let stated = stated_root_members(document, members);
    stated.contains(&REDIRECT_ALL_ELEMENT) && stated.len() > 1
}

/// The root element of a website document, as restXml spells the payload member's own shape
/// ([`WEBSITE_DOCUMENT_SCHEMA`]'s first row).
const WEBSITE_CONFIGURATION_ELEMENT: &str = "WebsiteConfiguration";

/// The element a document states a redirect-all rule in — the member whose presence bars every
/// other one ([`WEBSITE_CONFIGURATION_ELEMENT`]'s own child).
const REDIRECT_ALL_ELEMENT: &str = "RedirectAllRequestsTo";

/// Which of `members` `document` states directly inside its root element, each once however
/// many times it is spelled.
///
/// Depth-counted, so an element of the same name nested deeper — a `Redirect`'s `HostName`,
/// say — is not read as a member of the root.
fn stated_root_members<'m>(document: &[u8], members: &[&'m str]) -> Vec<&'m str> {
    let mut reader = ::quick_xml::Reader::from_reader(document);
    let mut depth: usize = 0;
    let mut stated: Vec<&str> = Vec::new();
    let mut note = |name: &[u8], depth: usize| {
        if depth != 1 {
            return;
        }
        if let Some(member) = members
            .iter()
            .find(|member| member.as_bytes() == name)
            .copied()
        {
            if !stated.contains(&member) {
                stated.push(member);
            }
        }
    };
    loop {
        match reader.read_event() {
            Ok(::quick_xml::events::Event::Start(start)) => {
                note(start.name().as_ref(), depth);
                depth = depth.saturating_add(1);
            }
            Ok(::quick_xml::events::Event::Empty(empty)) => note(empty.name().as_ref(), depth),
            Ok(::quick_xml::events::Event::End(_)) => depth = depth.saturating_sub(1),
            Ok(::quick_xml::events::Event::Eof) | Err(_) => break,
            _ => {}
        }
    }
    stated
}

/// Whether `document` names a `Protocol` — on either member that carries one — outside
/// [`PROTOCOL_VALUES`].
///
/// ANY one such element is enough: a document naming a scheme the service does not make is
/// refused for that element whatever the others carry.
///
/// Each element's value is the CHARACTER DATA it carries, read through the workspace's one
/// reading of an XML document ([`documented_elements`]), with the markup's own indentation
/// around it dropped — which is how the codec reads an element's text, so this and the parsed
/// input cannot disagree about which values are the two published schemes.
pub(super) fn website_document_names_unsupported_protocol(document: &[u8]) -> bool {
    let Ok(root) = ::service_common::xml_document::read(document) else {
        // Bytes no XML reader can walk are no document at all, which is the refusal the
        // schema walk ahead of this one already answered ([`website_document_validates`]).
        return false;
    };
    // An element that carries no character data at all states the empty string, which is no
    // published scheme either.
    documented_elements(&root, PROTOCOL_ELEMENT)
        .iter()
        .any(|element| !PROTOCOL_VALUES.contains(&element.text.as_str()))
}

/// The element both members that carry a `Protocol` are spelled with: the member's own
/// declared name, which restXml writes it under (`smithy_query(query="shape",
/// shape="RedirectAllRequestsTo,Redirect")` reports no `xmlName` on either).
pub(super) const PROTOCOL_ELEMENT: &str = "Protocol";

/// Every element of `root`, at any depth, whose name is `name`, in document order.
///
/// The tree is the workspace's ONE reading of an XML document
/// (`::service_common::xml_document`), which is what makes an element's value the character
/// data it carries HOWEVER the document spells it: plain text, a CDATA section, or a character
/// or entity reference all state the same value, and a walk that notes only plain text reads
/// the other two as an element carrying nothing — so a document that does state a value would
/// be refused for stating none.
fn documented_elements<'a>(
    root: &'a ::service_common::xml_document::Element,
    name: &str,
) -> Vec<&'a ::service_common::xml_document::Element> {
    let mut found = Vec::new();
    let mut pending = vec![root];
    while let Some(element) = pending.pop() {
        if element.name == name {
            found.push(element);
        }
        // Reversed, so the children are walked in document order.
        pending.extend(element.children.iter().rev());
    }
    found
}

/// Whether `document` names an `ErrorDocument` whose `Key` element states no character data at
/// all — the empty object key [`website_document_rejection`] reads from the document.
pub(super) fn website_document_names_empty_error_document_key(document: &[u8]) -> bool {
    website_document_names_an_empty_child(document, "ErrorDocument", "Key")
}

/// Whether `document` names a LIST container that holds no entry.
///
/// The published schema declares a list container for the entries inside it
/// ([`WEBSITE_DOCUMENT_REPEATABLE_ELEMENTS`] names each container and the child it holds), and
/// restXml spells a list with no entry by leaving the container out altogether — so a
/// container that names none states a list no document the schema admits can state, which is
/// the same fault as a container missing a child the schema requires
/// ([`DocumentFault::MissingRequiredChild`]).
///
/// Read over that table, so a list the model adds to this closure is judged here without this
/// reader being changed.
fn website_document_names_an_empty_list_container(document: &[u8]) -> bool {
    WEBSITE_DOCUMENT_REPEATABLE_ELEMENTS
        .iter()
        .any(|(container, child)| {
            website_document_names_a_childless_container(
                document,
                container.as_bytes(),
                child.as_bytes(),
            )
        })
}

/// Whether `document` names a `container` element that holds no `child` element at all.
///
/// The FIRST such container settles it, the way every other reading of this document answers
/// on the first element that decides the question; a self-closing container holds none either.
fn website_document_names_a_childless_container(
    document: &[u8],
    container: &[u8],
    child: &[u8],
) -> bool {
    let mut reader = ::quick_xml::Reader::from_reader(document);
    // Whether the reader is inside the container, and whether that ONE container has named the
    // child yet.
    let mut inside = false;
    let mut childless = false;
    loop {
        match reader.read_event() {
            Ok(::quick_xml::events::Event::Start(start)) => {
                let name = start.name();
                if name.as_ref() == container {
                    inside = true;
                    // Nothing read yet, so the container is childless until the child opens.
                    childless = true;
                } else if inside && name.as_ref() == child {
                    childless = false;
                }
            }
            Ok(::quick_xml::events::Event::Empty(empty)) => {
                let name = empty.name();
                if name.as_ref() == container {
                    return true;
                }
                if inside && name.as_ref() == child {
                    childless = false;
                }
            }
            Ok(::quick_xml::events::Event::End(end)) => {
                if end.name().as_ref() == container {
                    return childless;
                }
            }
            Ok(::quick_xml::events::Event::Eof) | Err(_) => return childless,
            _ => {}
        }
    }
}

/// Whether `document` names a `child` element inside `container` that states NO CHARACTER DATA
/// AT ALL.
///
/// The FIRST such container settles it, the way every other reading of this document answers on
/// the first element that decides the question. A container that names no such child at all
/// states no value for this to be about — what it left out is a child, which is the published
/// schema's own rule ([`WEBSITE_DOCUMENT_REQUIRED_ELEMENTS`]).
///
/// What counts as data is every form XML spells it in ([`character_data`]): an element that
/// opens and closes with nothing between them, and a self-closing one, state none, while plain
/// text, a CDATA section and a character or entity reference each state some.
///
/// Read with NOTHING TRIMMED, which is what makes this reading the one that can answer the
/// question at all: the codec drops the whitespace that surrounds an element's text, as markup
/// around the value rather than part of it, so an element stating only whitespace and one
/// stating nothing reach a handler as the same empty string — and S3 refuses only the second.
/// An element that states whitespace STATES something, which is why the member it binds is left
/// to the rules about the value and this one is about the element.
fn website_document_names_an_empty_child(document: &[u8], container: &str, child: &str) -> bool {
    let mut reader = ::quick_xml::Reader::from_reader(document);
    // Where in the container the reader is, whether that container has named the child at all,
    // and whether the child it named has stated any character data.
    let mut inside_container = false;
    let mut inside_child = false;
    let mut named_child = false;
    let mut stated = false;
    loop {
        match reader.read_event() {
            Ok(::quick_xml::events::Event::Start(start)) => {
                let name = start.name();
                if name.as_ref() == container.as_bytes() {
                    inside_container = true;
                } else if inside_container && name.as_ref() == child.as_bytes() {
                    inside_child = true;
                    named_child = true;
                }
            }
            // A self-closing element states no character data at all.
            Ok(::quick_xml::events::Event::Empty(empty)) => {
                if inside_container && empty.name().as_ref() == child.as_bytes() {
                    named_child = true;
                }
            }
            Ok(ref event @ (::quick_xml::events::Event::Text(_)
            | ::quick_xml::events::Event::CData(_)
            | ::quick_xml::events::Event::GeneralRef(_)))
                if inside_child =>
            {
                stated = stated || !character_data(event).is_empty();
            }
            Ok(::quick_xml::events::Event::End(end)) => {
                let name = end.name();
                if name.as_ref() == child.as_bytes() {
                    inside_child = false;
                } else if name.as_ref() == container.as_bytes() {
                    return named_child && !stated;
                }
            }
            Ok(::quick_xml::events::Event::Eof) | Err(_) => return named_child && !stated,
            _ => {}
        }
    }
}

/// Whether `document` — the XML a `PutBucketWebsite` request carried as its payload —
/// validates against the schema S3 publishes for it ([`WEBSITE_DOCUMENT_SCHEMA`]).
///
/// `false` for a document that is not a well-formed XML document at all — bytes no XML
/// reader can walk, an element left unclosed, an end tag naming another element, or no
/// element whatever — which is the same refusal: the code's own sentence states both ("not
/// well-formed or did not validate against our published schema").
///
/// A LIST container that names no entry does not validate either
/// ([`website_document_names_an_empty_list_container`]): the published schema declares the
/// container for the entries inside it, and restXml spells a list with no entry by leaving the
/// container out altogether, so a container naming none states a list no document the schema
/// admits can state. It is judged HERE, with the rest of the document's shape, because the
/// shape of a document is what S3 answers before it reads any value in it.
pub(super) fn website_document_validates(document: &[u8]) -> bool {
    document_fault(&WEBSITE_DOCUMENT, document).is_none()
        && !website_document_names_an_empty_list_container(document)
}

/// The tables above as the one schema a website document is walked against
/// (`super::document_schema`), which is the one reading of "validates" every document of this
/// service is judged by.
const WEBSITE_DOCUMENT: DocumentSchema = DocumentSchema {
    elements: WEBSITE_DOCUMENT_SCHEMA,
    required: WEBSITE_DOCUMENT_REQUIRED_ELEMENTS,
    repeatable: WEBSITE_DOCUMENT_REPEATABLE_ELEMENTS,
    numeric: WEBSITE_DOCUMENT_NUMERIC_ELEMENTS,
    repeats_that_agree: false,
};

/// The elements of [`WEBSITE_DOCUMENT_SCHEMA`] the published schema types as a NUMBER: the two
/// that carry an HTTP STATUS CODE.
///
/// A status code is a number — "the HTTP redirect code to use on the response" and "the HTTP
/// error code when the redirect is applied" (both members' own documentation) — and the model
/// types each of them a plain string (`smithy_query(query="shape",
/// shape="HttpRedirectCode,HttpErrorCodeReturnedEquals")`), so the codec binds whatever text the
/// element carried and this walk is the only place the number is owed. Text stating something
/// that is no number at all is therefore a document that does not validate against the published
/// schema ([`WebsiteConfigurationRejection::MalformedDocument`]), judged BEFORE the class each
/// code has to fall in ([`HTTP_REDIRECT_CODES`], [`HTTP_ERROR_CODES`]), which is a question
/// about the VALUE a number states.
///
/// `pub` for the reason [`WEBSITE_DOCUMENT_SCHEMA`] is: `tests/all/bucket_website_refusals.rs`
/// drives both of them.
pub const WEBSITE_DOCUMENT_NUMERIC_ELEMENTS: &[&str] =
    &["HttpRedirectCode", "HttpErrorCodeReturnedEquals"];

/// The one child of [`WEBSITE_DOCUMENT_SCHEMA`] a container may name MORE THAN ONCE.
///
/// Source: the same shape closure, whose only LIST member is
/// `WebsiteConfiguration$RoutingRules` — a `RoutingRules` container of `RoutingRule` entries
/// ("a list of routing rules", that member's own documentation). Every other declared child is
/// a single member of the structure it arrives in, so a document naming one of them twice does
/// not validate against the published schema.
const WEBSITE_DOCUMENT_REPEATABLE_ELEMENTS: &[(&str, &str)] = &[("RoutingRules", "RoutingRule")];
