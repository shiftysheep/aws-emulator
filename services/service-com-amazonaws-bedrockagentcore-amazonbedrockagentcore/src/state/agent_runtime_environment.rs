// SPDX-License-Identifier: CC0-1.0

//! WHO a deployed agent runs AS, and how its own code reaches AWS with it: the session of the
//! runtime's own execution role, the variables the runtime publishes that session to the agent
//! in, and the metadata endpoint the agent's execution environment answers it at.
//!
//! # The rule this module implements
//!
//! `AgentRuntimeVersion$roleArn` is the role the agent runs under, and an agent uses the
//! services of the account by calling them with temporary credentials for that role. So a call
//! the deployed code makes is a call made BY THAT ROLE, and the service serving it judges the
//! call against the policies in force on the role exactly as it judges any other signed
//! request — which is also what makes two agents deployed with two different roles two
//! principals, however they are placed: each is handed its own role's session and neither can
//! make the other's calls.
//!
//! The session itself is this workspace's ONE mint for work a service runs as a role
//! ([`::service_com_amazonaws_lambda_awsgirapiservice::state::function_sdk_access`]): it is
//! minted by the token service, recorded wherever a temporary credential's principal is read
//! from, and nothing here constructs an access key id or a secret. It is held by HOST code —
//! the seam the run's calls are dispatched on — and reaches no response and no log of this
//! service's.
//!
//! # How the agent itself reads it
//!
//! A managed runtime hands its code the credentials it signs with, and an AWS SDK's default
//! credential chain inside that code reads them without asking for anything: the three reserved
//! variables of the environment ([`CREDENTIAL_VARIABLES`]) carry the session, and the Region
//! variables beside them carry the Region the invocation was addressed to, so a client built
//! with no configuration of its own calls as the runtime's execution role in the runtime's own
//! Region.
//!
//! Code that reads its credentials the way a workload on an instance does is answered too: the
//! environment publishes the address of a METADATA ENDPOINT of its own
//! ([`METADATA_ENDPOINT_VARIABLE`], the variable an AWS SDK reads that address from) and
//! answers the credential categories there ([`AgentMetadataEndpoint`]) out of the very session
//! the seam signs with. The endpoint is ONE AGENT's, which is the whole point of publishing an
//! address to the agent rather than leaving it to read the one its host would answer: two
//! agents placed on one host each read their own role's credentials there.
//!
//! Nothing here opens a socket or resolves a name: the endpoint is a server the run's own HTTP
//! client is given ([`::service_com_amazonaws_lambda_awsgirapiservice::state::execution::python::GuestNetwork`]),
//! answering in this process out of the state this call was built from.

use std::collections::BTreeMap;
use std::time::SystemTime;

use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::aws_api::CallerIdentity;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::aws_api::Refusal;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::guest_http::Answered;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::python::GuestNetwork;
use ::service_com_amazonaws_lambda_awsgirapiservice::state::execution::AwsAccess;
use ::service_common::instance_metadata_service::{
    metadata_address, metadata_path, minted_token, role_credentials_document, RoleCredentials,
    BAD_REQUEST, GET_METHOD, LONGEST_TOKEN_LIFETIME, METADATA_PREFIX, METADATA_TOKEN_PATH,
    METADATA_TOKEN_TTL_HEADER, METHOD_NOT_ALLOWED, NOT_FOUND, PUT_METHOD,
    SECURITY_CREDENTIALS_PREFIX, SERVED, SERVED_MEDIA_TYPE, SERVICE_UNAVAILABLE,
    SHORTEST_TOKEN_LIFETIME,
};

/// The three RESERVED environment variables a managed runtime exports the invocation's own
/// credentials in, in the order a credential's parts are named: the access key id, the secret
/// access key and the session token.
///
/// They are what an AWS SDK's DEFAULT credential chain inside the agent resolves, so code that
/// builds a client with no credentials of its own calls as the runtime's execution role without
/// reading anything itself.
const CREDENTIAL_VARIABLES: [&str; 3] = [
    "AWS_ACCESS_KEY_ID",
    "AWS_SECRET_ACCESS_KEY",
    "AWS_SESSION_TOKEN",
];

/// The two variables the Region an invocation was addressed to is published in, which is the
/// Region a client the agent builds without one calls in.
const REGION_VARIABLES: [&str; 2] = ["AWS_REGION", "AWS_DEFAULT_REGION"];

/// The variable an AWS SDK reads the address of the INSTANCE METADATA endpoint it is to use
/// from, which an execution environment serving an endpoint of its own publishes that address
/// in.
///
/// The address itself is the one every metadata service of this workspace answers at
/// ([`metadata_address`]), reached inside the agent's own environment — so the credentials read
/// there are the credentials of THIS agent's execution role and not of whatever else shares its
/// host.
pub const METADATA_ENDPOINT_VARIABLE: &str = "AWS_EC2_METADATA_SERVICE_ENDPOINT";

// The members of the credential document, the words its `Code` and `Type` carry and the form its
// timestamps are rendered in are the shared statement of that wire
// (`role_credentials_document`), which every node and environment of this emulator that
// publishes a role's credentials composes its document through — as are the statuses it answers
// with, the methods a read and a token request are made with, the media type it serves and the
// mint of its session tokens (`minted_token`).

/// What the execution environment of ONE invocation is given beside the deployed code itself.
#[derive(Debug, Clone, Default)]
pub struct AgentEnvironment {
    /// The seam every AWS SDK call the agent makes is dispatched on, signed as the session of
    /// the runtime's own execution role. `None` where nothing could be shown about that role
    /// or no call can be dispatched at all, in which case the agent is given no SDK rather than
    /// one signed by someone else.
    pub aws: Option<AwsAccess>,
    /// The metadata endpoint the environment answers the agent's own reads of its credentials
    /// at. `None` for a run whose credentials this emulator minted none of, which publishes no
    /// endpoint rather than an address that answers no credential.
    pub metadata: Option<AgentMetadataEndpoint>,
}

/// The access and the endpoint one invocation of the agent deployed to `role_arn` is given, in
/// the Region the invocation was addressed to.
///
/// `session_name` is what the session of that role is OPENED UNDER, which is how a service
/// refusing one of the agent's calls says which runtime was refused: AgentCore opens it for the
/// agent runtime, so the runtime's own id is the name.
///
/// It is built where the REQUEST's own context is, because the session is minted with that
/// context's credential store and the call travels on that context's callback.
#[must_use]
pub fn agent_environment<Eng: Send + Sync + 'static>(
    engine: &Eng,
    ctx: &::smithy_server_runtime::OperationContext<'_>,
    region: &str,
    role_arn: &str,
    session_name: &str,
) -> AgentEnvironment {
    let aws = ::service_com_amazonaws_lambda_awsgirapiservice::state::function_sdk_access(
        engine,
        ctx,
        region,
        role_arn,
        session_name,
    );
    let metadata = aws.as_ref().and_then(|access| {
        access.identity().map(|identity| {
            AgentMetadataEndpoint::serving(
                role_arn,
                identity.clone(),
                // When the credential stops being valid, read off the session the token service
                // really minted: a client that refreshes on expiry is told the instant the
                // session this emulator holds runs out, and nothing is claimed about one this
                // emulator holds no session for.
                session_expiry(engine, &identity.access_key_id),
            )
        })
    });
    AgentEnvironment { aws, metadata }
}

impl AgentEnvironment {
    /// The SESSION this environment publishes to the agent, where one was minted for the run:
    /// the credential the seam signs with, which is the one the endpoint answers and the one the
    /// reserved variables carry — one session, stated once.
    #[must_use]
    pub fn session(&self) -> Option<&CallerIdentity> {
        self.metadata.as_ref().map(|endpoint| &endpoint.identity)
    }
}

/// The environment the runtime publishes to the deployed code, written into `environment`: the
/// Region the invocation was addressed to, the credentials of the runtime's execution role, and
/// the address of the metadata endpoint those credentials are also answered at.
///
/// A run this emulator minted no session for carries NONE of the three credential variables —
/// AWS vends no part of a temporary credential, so code reading one variable and not the others
/// would sign with something no service can resolve — and publishes no endpoint address either.
pub fn publish_runtime_environment(
    environment: &mut BTreeMap<String, String>,
    region: &str,
    given: &AgentEnvironment,
) {
    for name in REGION_VARIABLES {
        environment.insert(name.to_string(), region.to_string());
    }
    let identity = given.session();
    let parts = identity.map(|identity| {
        [
            identity.access_key_id.clone(),
            identity.secret_access_key.clone(),
            identity.session_token.clone(),
        ]
    });
    match parts.filter(|parts| !parts.iter().any(String::is_empty)) {
        Some(parts) => {
            for (name, value) in CREDENTIAL_VARIABLES.iter().zip(parts) {
                environment.insert((*name).to_string(), value);
            }
        }
        None => {
            for name in CREDENTIAL_VARIABLES {
                environment.remove(name);
            }
        }
    }
    match &given.metadata {
        Some(_) => {
            environment.insert(
                METADATA_ENDPOINT_VARIABLE.to_string(),
                format!("http://{}", metadata_address()),
            );
        }
        None => {
            environment.remove(METADATA_ENDPOINT_VARIABLE);
        }
    }
}

/// The NAME of the role `role_arn` identifies, which is what the credential categories list and
/// publish the credentials under: the last segment of the ARN's resource, so a role inside a
/// path is named by its own name.
fn role_name_of(role_arn: &str) -> String {
    role_arn
        .rsplit('/')
        .next()
        .unwrap_or(role_arn)
        .to_string()
}

/// When the session the access key id `access_key_id` names stops being valid, read out of the
/// token service's own registry — `None` for a credential that service holds no session for.
fn session_expiry<Eng: Send + Sync + 'static>(
    engine: &Eng,
    access_key_id: &str,
) -> Option<SystemTime> {
    let state = ::service_com_amazonaws_sts_awssecuritytokenservicev20110615::state::service_state(
        engine,
    )?;
    let store = state.lock();
    store.session(access_key_id).map(|session| session.expires_at)
}

/// The METADATA ENDPOINT one agent's execution environment answers: the credentials of the
/// runtime's own execution role, at the categories a workload reads a role's credentials at.
///
/// Holds the session the run's own calls are signed with, so what a program reads there and
/// what this emulator signs with cannot be two credentials.
#[derive(Clone)]
pub struct AgentMetadataEndpoint {
    /// The name of the execution role, which is what the categories publish the credentials
    /// under.
    role_name: String,
    /// The session the credentials speak for.
    identity: CallerIdentity,
    /// When that session stops being valid, where the token service holds one.
    expires_at: Option<SystemTime>,
}

/// Written by hand rather than derived: what is diagnosable about this endpoint is which role
/// it speaks for, and no part of the credential it serves may reach a log through a debug form.
impl ::std::fmt::Debug for AgentMetadataEndpoint {
    fn fmt(&self, formatter: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
        formatter
            .debug_struct("AgentMetadataEndpoint")
            .field("role_name", &self.role_name)
            .finish()
    }
}

impl AgentMetadataEndpoint {
    /// The endpoint of an agent deployed to `role_arn`, answering `identity` — the session this
    /// emulator minted for that role, which stops being valid at `expires_at` where the token
    /// service holds one.
    #[must_use]
    pub fn serving(
        role_arn: &str,
        identity: CallerIdentity,
        expires_at: Option<SystemTime>,
    ) -> Self {
        Self {
            role_name: role_name_of(role_arn),
            identity,
            expires_at,
        }
    }

    /// What this endpoint answers for the read of `path`.
    fn read(&self, path: &str) -> Answered {
        let listing = format!("{METADATA_PREFIX}/{SECURITY_CREDENTIALS_PREFIX}");
        if path == listing {
            // "If there is an IAM role associated with the instance, contains the role name":
            // the one role the agent runs as.
            return served(self.role_name.clone());
        }
        match path.strip_prefix(&format!("{listing}/")) {
            // The credentials of the role the agent runs as, which are the session the host
            // signs the agent's own calls with.
            Some(named) if named == self.role_name => served(self.document()),
            // Every other path is one this endpoint publishes nothing at — another role's
            // credentials among them, there being one role an agent runs as.
            _ => refused(NOT_FOUND),
        }
    }

    /// The credential document the endpoint serves for the role, composed through the ONE
    /// statement of that document this workspace has ([`role_credentials_document`]).
    fn document(&self) -> String {
        role_credentials_document(&RoleCredentials {
            access_key_id: &self.identity.access_key_id,
            secret_access_key: &self.identity.secret_access_key,
            session_token: &self.identity.session_token,
            // The session was minted for THIS run, so the document reports it as current.
            issued_at: SystemTime::now(),
            expires_at: self.expires_at,
        })
    }
}

impl GuestNetwork for AgentMetadataEndpoint {
    /// What the agent's own environment answers for ONE request it sent.
    ///
    /// `None` for every URL that is not this endpoint's address, so a request the agent makes
    /// to a service of this emulator still reaches it.
    ///
    /// A READ: the document is composed from the session the run was already given, and nothing
    /// is minted or moved for it — a program reading its credentials is handed the credential
    /// its own invocation is already making calls with.
    fn request(
        &self,
        method: &str,
        url: &str,
        headers: &[(String, String)],
        body: &[u8],
    ) -> Option<Result<Answered, Refusal>> {
        // What the endpoint answers is read off the request's method and path; the body a
        // program composed decides nothing.
        let _ = body;
        let path = metadata_path(url)?;
        let answered = match method.to_ascii_uppercase().as_str() {
            // "In addition, the PUT request is rejected if it contains an X-Forwarded-For
            // header" is the token path's own rule; every other path takes reads alone.
            PUT_METHOD if path == METADATA_TOKEN_PATH => token(headers),
            PUT_METHOD => refused(METHOD_NOT_ALLOWED),
            GET_METHOD if path == METADATA_TOKEN_PATH => refused(METHOD_NOT_ALLOWED),
            GET_METHOD => self.read(&path),
            _ => refused(METHOD_NOT_ALLOWED),
        };
        Some(Ok(answered))
    }
}

/// The SESSION TOKEN a token request is answered with: random bytes from the operating system's
/// own generator, as the metadata service publishes a token. Nothing derives it from the agent —
/// a token is a credential of the session, not a fact of the workload — and a request stating no
/// usable lifetime is answered the status such a request is answered with rather than a token.
///
/// A READ of this endpoint is served whether or not it presents one, which is what a metadata
/// service whose node does not REQUIRE a session token does: nothing of an agent runtime
/// configures that requirement, and this endpoint is reachable from inside the one agent's own
/// execution environment and from nowhere else — no socket is opened for it. So the lifetime a
/// request asks for decides only whether a token is issued at all.
fn token(headers: &[(String, String)]) -> Answered {
    let stated = headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(METADATA_TOKEN_TTL_HEADER))
        .and_then(|(_, value)| value.trim().parse::<i64>().ok());
    // A request that states a lifetime this service issues no token for is refused; one that
    // states none at all is a request made the way a client of the first version of this
    // interface makes it, which is answered a token all the same.
    if stated.is_some_and(|seconds| {
        !(SHORTEST_TOKEN_LIFETIME..=LONGEST_TOKEN_LIFETIME).contains(&seconds)
    }) {
        return refused(BAD_REQUEST);
    }
    match minted_token() {
        Some(token) => served(token),
        // No token was minted at all, rather than a predictable one: the service could not
        // complete the request, which is what that status says.
        None => refused(SERVICE_UNAVAILABLE),
    }
}

/// The endpoint serving `body`.
fn served(body: String) -> Answered {
    Answered {
        status: SERVED,
        headers: vec![("content-type".to_string(), SERVED_MEDIA_TYPE.to_string())],
        body: body.into_bytes(),
    }
}

/// The endpoint answering `status` and no document, which is what it answers every request it
/// does not serve: the body of such a response is the service's own error page, and this
/// endpoint publishes none.
fn refused(status: u16) -> Answered {
    Answered {
        status,
        headers: Vec::new(),
        body: Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The statuses a metadata service answers a served read, a path it publishes nothing at and
    /// a method a path does not take with — written out here rather than taken from the shared
    /// statement the implementation answers through, so a row asserts the status itself.
    const SERVED_STATUS: u16 = 200;
    /// See [`SERVED_STATUS`].
    const NOT_FOUND_STATUS: u16 = 404;
    /// See [`SERVED_STATUS`].
    const NOT_ALLOWED_STATUS: u16 = 405;

    /// A session of an execution role, as the token service mints one.
    fn session() -> CallerIdentity {
        CallerIdentity {
            access_key_id: "ASIAEXAMPLEEXAMPLE00".to_string(),
            secret_access_key: "an-example-secret".to_string(),
            session_token: "an-example-session-token".to_string(),
        }
    }

    /// The endpoint of an agent deployed to `role_arn`.
    fn endpoint(role_arn: &str) -> AgentMetadataEndpoint {
        AgentMetadataEndpoint::serving(role_arn, session(), Some(SystemTime::now()))
    }

    /// The body the endpoint answered one GET of `path` with, and the status beside it.
    fn asked(endpoint: &AgentMetadataEndpoint, method: &str, path: &str) -> (u16, String) {
        let url = format!("http://{}{path}", metadata_address());
        let answered = endpoint
            .request(method, &url, &[], &[])
            .unwrap_or_else(|| panic!("case {path:?}: expected the endpoint to answer"))
            .unwrap_or_else(|refusal| panic!("case {path:?}: expected an answer, got {refusal:?}"));
        (
            answered.status,
            String::from_utf8_lossy(&answered.body).to_string(),
        )
    }

    /// RULE: the metadata endpoint of an agent's environment publishes the role the agent runs
    /// as and that role's own session, and publishes nothing at any other path — whichever ARN
    /// form the role was deployed under.
    #[test]
    fn the_endpoint_publishes_the_agents_own_role_and_credentials() {
        // (case, the `roleArn` the runtime was deployed with, the role's own name)
        let rows = [
            (
                "a role at the account's root",
                "arn:aws:iam::000000000000:role/agent-runtime",
                "agent-runtime",
            ),
            (
                "a role inside a path",
                "arn:aws:iam::000000000000:role/service-role/agent-runtime-2",
                "agent-runtime-2",
            ),
            (
                "a role whose name carries the characters IAM admits",
                "arn:aws:iam::000000000000:role/Agent_Runtime.3-x",
                "Agent_Runtime.3-x",
            ),
        ];
        for (case, role_arn, role_name) in rows {
            let endpoint = endpoint(role_arn);
            let listing = format!("{METADATA_PREFIX}/{SECURITY_CREDENTIALS_PREFIX}/");
            let (status, listed) = asked(&endpoint, "GET", &listing);
            assert_eq!(
                (status, listed.as_str()),
                (SERVED_STATUS, role_name),
                "case {case:?}: expected the role {role_name:?} listed, got {status} {listed:?}"
            );
            let (status, document) = asked(
                &endpoint,
                "GET",
                &format!("{METADATA_PREFIX}/{SECURITY_CREDENTIALS_PREFIX}/{role_name}"),
            );
            assert_eq!(
                status, SERVED_STATUS,
                "case {case:?}: expected the credentials served, got {status} {document:?}"
            );
            let read: ::serde_json::Value = ::serde_json::from_str(&document).unwrap_or_else(|_| {
                panic!("case {case:?}: expected a credential document, got {document:?}")
            });
            let held = session();
            // The member names and the two words AWS's own credential document carries, written
            // out here rather than taken from the composer the implementation calls.
            for (member, expected) in [
                ("Code", "Success".to_string()),
                ("Type", "AWS-HMAC".to_string()),
                ("AccessKeyId", held.access_key_id.clone()),
                ("SecretAccessKey", held.secret_access_key.clone()),
                ("Token", held.session_token.clone()),
            ] {
                let answered = read.get(member).and_then(|value| value.as_str());
                assert_eq!(
                    answered,
                    Some(expected.as_str()),
                    "case {case:?}: expected {member} to carry {expected:?}, got {answered:?}"
                );
            }
            assert!(
                read.get("Expiration")
                    .and_then(|value| value.as_str())
                    .is_some_and(|stated| !stated.is_empty()),
                "case {case:?}: expected the session's own expiry, got {read:?}"
            );
            // A path this endpoint publishes nothing at, including another role's credentials.
            for unpublished in [
                format!("{METADATA_PREFIX}/{SECURITY_CREDENTIALS_PREFIX}/another-role"),
                format!("{METADATA_PREFIX}/instance-id"),
                "/latest/dynamic/instance-identity/document".to_string(),
            ] {
                let (status, body) = asked(&endpoint, "GET", &unpublished);
                assert_eq!(
                    status, NOT_FOUND_STATUS,
                    "case {case:?}: expected {unpublished} to publish nothing, got {status} \
                     {body:?}"
                );
            }
        }
    }

    /// RULE: a token request is answered a token of its own, a read is not addressed to the
    /// token path, and a request to any other address is not this endpoint's at all.
    #[test]
    fn the_endpoint_answers_the_token_path_and_only_its_own_address() {
        let endpoint = endpoint("arn:aws:iam::000000000000:role/agent-runtime");
        let (status, first) = asked(&endpoint, "PUT", METADATA_TOKEN_PATH);
        assert_eq!(
            status, SERVED_STATUS,
            "case {:?}: expected a token, got {status} {first:?}",
            "a token request"
        );
        let (_, second) = asked(&endpoint, "PUT", METADATA_TOKEN_PATH);
        assert_ne!(
            first, second,
            "case {:?}: expected each token request its own token, got {first:?} twice",
            "two token requests"
        );
        let (status, body) = asked(&endpoint, "GET", METADATA_TOKEN_PATH);
        assert_eq!(
            status, NOT_ALLOWED_STATUS,
            "case {:?}: expected the method to be refused, got {status} {body:?}",
            "a read of the token path"
        );
        for elsewhere in [
            "https://sts.us-east-1.amazonaws.com/",
            "http://127.0.0.1:9002/2026-01-15/metadata/execution-environment",
        ] {
            assert!(
                endpoint.request("GET", elsewhere, &[], &[]).is_none(),
                "case {elsewhere:?}: expected the request to be left to the emulator's own \
                 resolution, got an answer"
            );
        }
    }

    /// RULE: the environment the runtime publishes carries the Region and the WHOLE session of
    /// the runtime's own execution role — the three reserved credential variables and the address
    /// of the metadata endpoint that same session is answered at — and a run this emulator minted
    /// no session for carries no part of a credential and publishes no endpoint.
    ///
    /// The rows span what the rule generalises over: the Region the invocation was addressed to,
    /// the role the runtime was deployed with, and whether a session was minted at all. Each row
    /// starts from an environment the DEPLOYMENT configured a credential variable in, so what the
    /// runtime publishes is asserted to stand over the deployment's own value.
    #[test]
    fn the_published_environment_carries_the_region_and_the_whole_credential() {
        // (case, the Region, the role the runtime was deployed with — `None` for a run no
        // session was minted for)
        let rows: [(&str, &str, Option<&str>); 4] = [
            (
                "a run with no session at all",
                "eu-west-2",
                None,
            ),
            (
                "a session of a role at the account's root",
                "us-east-1",
                Some("arn:aws:iam::000000000000:role/agent-runtime"),
            ),
            (
                "a session of a role inside a path",
                "eu-west-2",
                Some("arn:aws:iam::000000000000:role/service-role/agent-runtime-2"),
            ),
            (
                "a session of a role in another partition's Region",
                "us-gov-west-1",
                Some("arn:aws-us-gov:iam::000000000000:role/agent-runtime-3"),
            ),
        ];
        for (case, region, role_arn) in rows {
            let mut environment: BTreeMap<String, String> = BTreeMap::from([(
                "AWS_ACCESS_KEY_ID".to_string(),
                "a-value-of-the-deployments-own".to_string(),
            )]);
            let given = match role_arn {
                Some(role_arn) => AgentEnvironment {
                    // No call is dispatched here, so the run carries no seam; what this rule is
                    // about is the SESSION, which the endpoint beside it answers.
                    aws: None,
                    metadata: Some(AgentMetadataEndpoint::serving(
                        role_arn,
                        session(),
                        Some(SystemTime::now()),
                    )),
                },
                None => AgentEnvironment::default(),
            };
            publish_runtime_environment(&mut environment, region, &given);
            for name in REGION_VARIABLES {
                assert_eq!(
                    environment.get(name).map(String::as_str),
                    Some(region),
                    "case {case:?}: expected {name} to carry the Region, got {:?}",
                    environment.get(name)
                );
            }
            let held = session();
            match role_arn {
                Some(_) => {
                    // The whole credential, in the order a credential's parts are named.
                    for (name, expected) in CREDENTIAL_VARIABLES.iter().zip([
                        held.access_key_id.clone(),
                        held.secret_access_key.clone(),
                        held.session_token.clone(),
                    ]) {
                        assert_eq!(
                            environment.get(*name).map(String::as_str),
                            Some(expected.as_str()),
                            "case {case:?}: expected {name} to carry the session's own value, \
                             got {:?}",
                            environment.get(*name)
                        );
                    }
                    let published = environment.get(METADATA_ENDPOINT_VARIABLE);
                    assert_eq!(
                        published.map(String::as_str),
                        Some(format!("http://{}", metadata_address()).as_str()),
                        "case {case:?}: expected the metadata endpoint's own address to be \
                         published, got {published:?}"
                    );
                }
                None => {
                    for name in CREDENTIAL_VARIABLES {
                        assert!(
                            !environment.contains_key(name),
                            "case {case:?}: expected no {name} at all, got {:?}",
                            environment.get(name)
                        );
                    }
                    assert!(
                        !environment.contains_key(METADATA_ENDPOINT_VARIABLE),
                        "case {case:?}: expected no metadata endpoint published, got {:?}",
                        environment.get(METADATA_ENDPOINT_VARIABLE)
                    );
                }
            }
        }
    }
}
