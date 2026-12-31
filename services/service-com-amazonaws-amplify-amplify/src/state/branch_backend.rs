// SPDX-License-Identifier: CC0-1.0

//! The BACKEND a branch is bound to, and the two members that bind it.
//!
//! A branch carries its backend two ways, one per Amplify generation, and each of them is a
//! REFERENCE to something outside the branch record:
//!
//! * `Backend$stackArn` names the CloudFormation stack a Gen 2 app's backend is provisioned
//!   as. Amplify provisions one such stack PER BRANCH and names it for that branch
//!   (`amplify-<appId>-<branchName>-branch-<suffix>`), so the stack a request attaches and
//!   the branch it attaches it to have to agree: a stack whose name names another branch of
//!   the app belongs to that other branch, and attaching it would report one branch's backend
//!   as another's. See [`stack_names_another_branch`].
//! * `backendEnvironmentArn` names a Gen 1 backend environment of the app. Its shape is free
//!   text at the boundary (`@pattern ^(?s)`), so both halves of the reference are the
//!   service's own check: whether the value NAMES a backend environment at all
//!   ([`is_backend_environment_arn`]), and whether the environment it names EXISTS
//!   ([`holds_backend_environment`]), answered from the app's own environment map.
//!
//! Both are read-only questions about the request and the store: nothing here writes.

use super::AmplifyApp;

/// `StackArn`'s modelled `@pattern`, verbatim from the model
/// (`smithy_query(query="shape",shape="Backend,StackArn")`).
///
/// Held as a constant because it is BOTH the grammar a stack ARN satisfies and, for this
/// service, the text a refusal of a value outside it quotes: `crate::service` lists it among
/// the expressions this service publishes exactly as the model declares them.
pub const STACK_ARN_PATTERN: &str = r"^arn:aws:cloudformation:[a-z0-9-]+:\d{12}:stack/.+/.+$";

/// The two parts of the name Amplify gives a Gen 2 BRANCH stack, around the app and the
/// branch it was provisioned for: `amplify-<appId>-<branchName>-branch-<suffix>`.
const BRANCH_STACK_PREFIX: &str = "amplify-";
const BRANCH_STACK_MARKER: &str = "-branch-";

/// The stack NAME inside a CloudFormation stack ARN, which is the first segment of its
/// resource part: `arn:aws:cloudformation:<region>:<account>:stack/<stackName>/<stackId>`.
fn stack_name_of(stack_arn: &str) -> Option<&str> {
    let (_, resource) = stack_arn.split_once(":stack/")?;
    resource.split('/').next()
}

/// The branch the Gen 2 stack `stack_arn` was provisioned for, as the stack's own name names
/// it, or `None` for a stack name that is not an `app_id` branch stack's and so names no
/// branch of that app at all.
///
/// Amplify names a branch's backend stack `amplify-<appId>-<branchName>-branch-<suffix>`, so
/// the branch is what the name carries between the app's own prefix and the branch marker.
/// Both delimiters are required: a stack name a hyphen-carrying app id or branch name would
/// make ambiguous cannot be read as naming a branch by its trailing run alone.
fn branch_named_by_stack<'arn>(stack_arn: &'arn str, app_id: &str) -> Option<&'arn str> {
    let stack_name = stack_name_of(stack_arn)?;
    let named = stack_name.strip_prefix(&format!("{BRANCH_STACK_PREFIX}{app_id}-"))?;
    named
        .rsplit_once(BRANCH_STACK_MARKER)
        .map(|(branch_name, _suffix)| branch_name)
}

/// Does the CloudFormation stack `stack_arn` names belong to a branch of `app_id` OTHER than
/// `branch_name`?
///
/// The branch a Gen 2 branch stack belongs to is the one its name carries
/// ([`branch_named_by_stack`]), so the question is whether that branch is the one being
/// addressed. A stack name that names no branch of this app names no OTHER branch of it
/// either: it is left to the caller as given.
pub fn stack_names_another_branch(stack_arn: &str, app_id: &str, branch_name: &str) -> bool {
    branch_named_by_stack(stack_arn, app_id).is_some_and(|named| named != branch_name)
}

/// The `message` a `CreateBranch` whose `backend.stackArn` names another branch's stack is
/// refused with.
///
/// Entirely fixed text: it states which two members disagree and carries no value from the
/// request. Recorded behaviour — the model declares the ARN's grammar but not this
/// cross-member rule.
pub const STACK_ARN_BRANCH_MISMATCH_MESSAGE: &str =
    "The branchName in the request does not match the branchName in the stackArn";

/// Does `app` hold the backend environment `arn` names?
///
/// A backend environment is addressed under its app and reports the ARN the app's own record
/// derived for it (`<appArn>/backendenvironments/<environmentName>`), so the reference
/// resolves exactly when one of the app's environments reports that ARN — a region, an
/// account or an app the store does not hold resolves to nothing, as does a name no
/// environment of this app was created under.
pub fn holds_backend_environment(app: &AmplifyApp, arn: &str) -> bool {
    app.backend_environments
        .values()
        .any(|environment| environment.backend_environment_arn == arn)
}

/// The vendor field of an ARN naming an Amplify resource.
const AMPLIFY_VENDOR: &str = "amplify";

/// The two resource-path segments a backend environment's ARN is written with:
/// `apps/<appId>/backendenvironments/<environmentName>`.
const APPS_SEGMENT: &str = "apps";
const BACKEND_ENVIRONMENTS_SEGMENT: &str = "backendenvironments";

/// Is `value` an ARN that NAMES a backend environment at all?
///
/// `BackendEnvironmentArn` is free text at the boundary (`@length 0..1000, @pattern ^(?s)`),
/// so the form is the service's to read: the value has to be a well-formed Amplify resource
/// ARN — in a Region and an account, since a backend environment lives in both — whose
/// resource field addresses an environment of an app and nothing further. The parse is the
/// workspace's one caller-supplied-ARN parse, so this service cannot disagree with another
/// about what an ARN is.
pub fn is_backend_environment_arn(value: &str) -> bool {
    let Some(arn) = ::service_common::arn::parse_of(value, AMPLIFY_VENDOR) else {
        return false;
    };
    if ::service_common::arn::region_label(arn.region).is_none()
        || !::service_common::arn::is_account_id(arn.account)
    {
        return false;
    }
    let mut segments = arn.resource.split('/');
    segments.next() == Some(APPS_SEGMENT)
        && segments.next().is_some_and(|app_id| !app_id.is_empty())
        && segments.next() == Some(BACKEND_ENVIRONMENTS_SEGMENT)
        && segments.next().is_some_and(|name| !name.is_empty())
        && segments.next().is_none()
}

/// The `message` a request whose `backendEnvironmentArn` names no backend environment AT ALL
/// is refused with.
///
/// Entirely fixed text: it names the member's subject and the rule the value broke, and
/// carries nothing from the request, so a value that is not an ARN at all is not echoed back.
/// Recorded behaviour; the model constrains the member by length alone.
pub const BACKEND_ENVIRONMENT_ARN_INVALID_MESSAGE: &str = "Backend environment arn is not valid";

