// SPDX-License-Identifier: CC0-1.0

//! How a caller NAMES one of this plane's asynchronous invocations, and how the service
//! words a reference it cannot serve.
//!
//! Two references of that kind reach the async-invoke surfaces, and both are read here so
//! neither grows its own copy of the rule:
//!
//! * the `invocationArn` `GetAsyncInvoke` carries in its URI, resolved by
//!   [`resolve_invocation_arn`] — read as this service's resource, placed in a Region,
//!   attributed to the owner it was issued to, and only then looked up;
//! * the status `ListAsyncInvokes` filters on, whose value set a refusal quotes in the
//!   order this service lists those statuses in ([`ASYNC_INVOKE_STATUS_ORDER`]).

use super::*;

/// The service's message for an invocation ARN it cannot read as naming one of
/// its asynchronous invocations.
pub const INVALID_ASYNC_INVOKE_ARN_MESSAGE: &str = "The provided Async Invoke arn is not valid";

/// The service's message for a readable resource ARN that names a region other
/// than the one the request was made in: each region serves its own
/// invocations, so an ARN of another region names nothing this endpoint can
/// report on.
pub const FOREIGN_REGION_RESOURCE_ARN_MESSAGE: &str =
    "The provided ARN is invalid for the service region";

/// The service's message for an invocation ARN that is readable, is this
/// account's and this region's, and names no invocation this service holds.
///
/// The placeholder is part of the service's own fixed text, not a slot for the
/// requested ARN: the recorded refusal carries the template UNFILLED (the
/// behavioural check `bedrock-runtime.cross-account-async-invoke-not-visible`
/// asserts the message verbatim, braces included), and a client reads the ARN it
/// asked about from its own request.
pub const ASYNC_INVOKE_NOT_FOUND_MESSAGE: &str = "jobArn: {} is not found.";

/// The service's message for a resource ARN whose account field is not the
/// caller's own: the ARN is readable, so the refusal is an authorization one
/// (`AccessDeniedException`, HTTP 403) and not an input one.
pub const CROSS_ACCOUNT_RESOURCE_ARN_MESSAGE: &str =
    "The provided resource ARN is from a different account.";

/// The longest resource ARN a caller may name, in characters: the `@length`
/// maximum every ARN shape of this model carries
/// (`smithy_query(query="shape",shape="InvocationArn")`). A value past it is not
/// a readable reference.
pub const MAX_RESOURCE_ARN_LENGTH: usize = 2048;

/// Why a resource ARN cannot be resolved for the caller that named it.
///
/// The variants are the ORDER the resolution runs in, which is what decides
/// which refusal a caller sees when more than one holds: an ARN is read as this
/// service's resource, placed in a region, attributed to the owner it was issued
/// to, and only then looked up. Each variant carries the status and code its
/// refusal is answered with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArnRejection {
    /// Not readable as an ARN of this service's resource, and so naming no
    /// invocation whoever owns it: `ValidationException`, HTTP 400.
    Unreadable,
    /// Readable, but naming another region: `ValidationException`, HTTP 400.
    ForeignRegion,
    /// Readable and in region, but not issued to this caller — the ARN names
    /// another account, or carries an id this account's service could not have
    /// minted: `AccessDeniedException`, HTTP 403.
    ForeignAccount,
}

impl ArnRejection {
    /// The service's own sentence for this rejection.
    #[must_use]
    pub fn message(self) -> &'static str {
        match self {
            Self::Unreadable => INVALID_ASYNC_INVOKE_ARN_MESSAGE,
            Self::ForeignRegion => FOREIGN_REGION_RESOURCE_ARN_MESSAGE,
            Self::ForeignAccount => CROSS_ACCOUNT_RESOURCE_ARN_MESSAGE,
        }
    }
}

/// Resolve `value` as an invocation ARN this endpoint may report on, for a
/// request served in `region`.
///
/// `Ok(())` says the ARN is one this endpoint owns the records for — whether or
/// not a record exists, which is the CALLER's next question and this service's
/// store's answer. The rungs are tried in the order [`ArnRejection`] documents,
/// so a reference that is wrong in more than one way is reported on the first
/// rule it breaks, and an ARN is never attributed to an account before it has
/// been read as this service's.
///
/// Reading the reference and attributing it are DIFFERENT questions, and the
/// refusals differ with them: whether the value is an async-invoke ARN of this
/// region at all is a fault in the request, while who that ARN was issued to is
/// an authorization answer. So an ARN this endpoint can read but that was issued
/// to another owner is refused as an authorization failure rather than as a bad
/// reference, and the id's own form is part of that attribution rather than a
/// constraint of its own.
///
/// READING it covers every field of the modelled `InvocationArn` form the
/// attribution does not answer — the partition, the service namespace and the
/// separator the resource field spells — so a value outside that form names no
/// invocation this endpoint holds a record of, whether it is outside it by one
/// character or by two thousand.
pub fn resolve_invocation_arn(value: &str, region: &str) -> Result<(), ArnRejection> {
    if value.chars().count() > MAX_RESOURCE_ARN_LENGTH {
        return Err(ArnRejection::Unreadable);
    }
    let arn = ::service_common::arn::parse(value).ok_or(ArnRejection::Unreadable)?;
    // The PARTITION the reference names. An async-invoke ARN is not a name a caller
    // chooses: it is minted by the endpoint that accepted the invocation, so one
    // naming another AWS partition names nothing THIS endpoint has a record of,
    // exactly as one naming another service's namespace does. The partition is also
    // the one field of the modelled `InvocationArn` form that is otherwise unbounded
    // (`arn:aws(-[^:]+)?:bedrock:…`,
    // `smithy_query(query="shape",shape="InvocationArn")`), so a value that carries
    // its padding there is read here rather than slipping through to the lookup.
    if arn.partition != emulator_arn_partition() {
        return Err(ArnRejection::Unreadable);
    }
    // The resource this operation reads is an async invocation of THIS service,
    // so an ARN of another service, or of another of this service's resources,
    // is not a reference it can read. `resource_id_of_type` is the shared reader
    // of a `<type>/<id>` (or `<type>:<id>`) resource field.
    let invocation_id = (arn.vendor == BEDROCK_ARN_VENDOR)
        .then(|| ::service_common::arn::resource_id_of_type(value, ASYNC_INVOKE_ARN_RESOURCE_TYPE))
        .flatten()
        .ok_or(ArnRejection::Unreadable)?;
    // An invocation ARN spells the separator between its resource TYPE and the id it
    // carries `/`, and only `/`
    // (`smithy_query(query="shape",shape="InvocationArn")`), so the `<type>:<id>`
    // spelling the shared reader also admits names no invocation of this service.
    if !arn
        .resource
        .strip_prefix(ASYNC_INVOKE_ARN_RESOURCE_TYPE)
        .is_some_and(|rest| rest.starts_with('/'))
    {
        return Err(ArnRejection::Unreadable);
    }
    // An ARN whose resource field names its type and nothing after it addresses no
    // invocation at all, so there is nothing to attribute to an owner.
    if invocation_id.is_empty() {
        return Err(ArnRejection::Unreadable);
    }
    if arn.region != region {
        return Err(ArnRejection::ForeignRegion);
    }
    // WHO the reference was ISSUED TO. An async-invoke ARN is not a name a caller
    // chooses: the service mints it for the account that submitted the invocation,
    // so both fields that record the minting answer the ownership question — the
    // account the ARN names, and whether the id it carries is one this account's
    // service could have issued ([`is_minted_invocation_id`]). A reference failing
    // either was issued to somebody else, which is an authorization refusal and
    // not a fault in the request's syntax; a reference failing neither is this
    // account's, whether or not a record for it is still held.
    //
    // The id's form belongs on THIS rung and not on the 400 one above, because that
    // is where the recorded refusal puts it: the recording this rule comes from
    // (`bedrock-runtime-async-invoke-lifecycle-and-errors#task#5`) asks about an
    // in-region ARN whose `async-invoke/` id is twice the width the modelled
    // `InvocationArn` `@pattern` admits — a constraint violation, had the service
    // read it as one — and it is answered 403 `AccessDeniedException` with the
    // cross-account sentence, not with a pattern violation. So ownership is decided
    // before the id is read as a constrained value at all.
    if arn.account != ::engine::emulator_account_id()
        || !is_minted_invocation_id(invocation_id)
    {
        return Err(ArnRejection::ForeignAccount);
    }
    Ok(())
}

/// The ARN PARTITION the resources of this endpoint are named in.
///
/// Read off an ARN this emulator MINTS rather than written out here, so the partition a
/// caller's reference is read against is by construction the one every ARN this service
/// answers with carries, and the two cannot drift.
fn emulator_arn_partition() -> &'static str {
    static PARTITION: ::std::sync::OnceLock<String> = ::std::sync::OnceLock::new();
    PARTITION.get_or_init(|| {
        let minted = ::engine::emulator_arn(
            BEDROCK_ARN_VENDOR,
            DEFAULT_REGION,
            ASYNC_INVOKE_ARN_RESOURCE_TYPE,
        );
        ::service_common::arn::parse(&minted)
            .map(|arn| arn.partition.to_string())
            .unwrap_or_default()
    })
}

/// Whether `id` is an invocation id of the form this service mints: the twelve
/// lowercase alphanumerics the modelled `InvocationArn` `@pattern` admits after
/// `async-invoke/` (`smithy_query(query="shape",shape="InvocationArn")`), which
/// is what [`ComAmazonawsBedrockruntimeAmazonbedrockfrontendserviceState::mint_invocation_id`]
/// produces.
pub(super) fn is_minted_invocation_id(id: &str) -> bool {
    id.len() == INVOCATION_ID_LENGTH
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
}

/// How many characters an invocation id carries.
pub(super) const INVOCATION_ID_LENGTH: usize = 12;

/// The ARN vendor (service namespace) field every resource of this service
/// carries.
///
/// The family's one statement of it
/// (`service_common::bedrock::ARN_NAMESPACE`): every Bedrock-family model
/// publishes the same `aws.api#service$arnNamespace`, so an ARN any of them
/// addresses carries that one value — which is the control plane's namespace and
/// not this data plane's endpoint prefix.
pub(super) const BEDROCK_ARN_VENDOR: &str = ::service_common::bedrock::ARN_NAMESPACE;

/// The resource type an invocation ARN addresses
/// (`smithy_query(query="shape",shape="InvocationArn")`).
pub(super) const ASYNC_INVOKE_ARN_RESOURCE_TYPE: &str = "async-invoke";

/// The order this service lists the statuses an asynchronous invocation may hold in —
/// the value set a refusal of the status FILTER quotes.
///
/// As with the other value sets this service states an order for
/// (`super::CONTENT_FILTER_CATEGORY_ORDER` and its neighbours), the order is the
/// service's own and not a model artefact: the model declares the same three values in
/// another one (`smithy_query(query="shape",shape="AsyncInvokeStatus")` lists
/// `InProgress`, `Completed`, `Failed`), and the recorded refusal of a `statusEquals`
/// outside the enum lists them in this one. The MEMBERSHIP stays the model's: these are
/// exactly the values that enum declares, which is what selects this row
/// (`super::service_value_order`).
pub const ASYNC_INVOKE_STATUS_ORDER: [&str; 3] = ["Completed", "InProgress", "Failed"];
