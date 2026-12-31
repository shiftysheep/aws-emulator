// SPDX-License-Identifier: CC0-1.0

//! The SFTP endpoint a connector's configuration names, resolved against this emulator,
//! and the verdict a connection to it earns.
//!
//! A Transfer Family connector connects OUT to an SFTP server. Where that server is one
//! this emulator serves — a server of this account, reached at its own endpoint host or
//! through the VPC endpoint it is hosted behind — the connection is one the emulator can
//! make: the server's host key is the key the
//! host-key exchange presents, the connector's `UserSecretId` holds the credentials the
//! session authenticates with, and `TrustedHostKeys` is what the connector checks that
//! host key against. All three are read from PERSISTED state — this service's own store
//! and the account's Secrets Manager — so the verdict is about a session that was
//! really evaluated against the named target rather than a fixed answer.
//!
//! WHERE that server is comes from the connector's egress, which is one of two things and
//! never both: the `Url` a `SERVICE_MANAGED` connector names its partner's endpoint with,
//! or the VPC Lattice resource configuration a `VPC_LATTICE` connector's `EgressConfig`
//! points at ([`Target`], resolved by [`super::vpc_lattice_egress`]). Either egress also
//! says which PORT the connection goes to, which has to be one the server serves SFTP on
//! ([`Target::port`], [`listens_on`]).
//!
//! What the verdict covers, in the order the SFTP protocol settles it:
//!
//! 1. a defect in the stored configuration alone
//!    ([`crate::state::sftp_configuration_defect`]) ends the test before any session;
//! 2. the host-key exchange comes FIRST on the wire, so the host key is reported
//!    whenever the endpoint resolves — including for the connector that trusts none
//!    yet, which is the call a client reads the key to pin out of;
//! 3. then authentication, against the named user of that server and the SSH key the
//!    secret holds;
//! 4. then the host key the connector trusts, which must be the one the server
//!    presented.
//!
//! [`probe`] is the one place that whole walk lives: `TestConnection` reports it, and
//! [`super::connector_delivery`] uses it to decide whether an accepted transfer has a
//! session to run over.
//!
//! An established [`Session`] is also the PROVENANCE of every file that arrives on the
//! server over it ([`Session::stored_object_metadata`]), which is what a later read of
//! the stored object reports about who delivered it.

use ::std::time::Instant;

use crate::ops::types::{ConnectorVpcLatticeEgressConfig, SftpConnectorConfig, SftpPortWithOptions};
use crate::state as st;

/// `StatusMessage` for a connector whose configuration names no SFTP server this emulator
/// can open a connection to: no endpoint at all, an endpoint outside this emulator, or a
/// server of this account that is not serving SFTP right now (one that is not `ONLINE`,
/// or whose `Protocols` do not include SFTP).
///
/// A one-line verdict, like every text beside it: what the member's documentation lists
/// for a caller to check is guidance to the reader of that documentation, not part of
/// the answer.
const SFTP_ENDPOINT_UNREACHABLE: &str =
    "No SFTP connection could be opened to the endpoint the connector configuration \
     names.";

/// `StatusMessage` for a connector whose `UserSecretId` names a secret whose value
/// cannot be read, or does not hold the `{\"Username\": ..., \"PrivateKey\": ...}`
/// document an SFTP connector's secret is made of.
const SFTP_SECRET_UNUSABLE: &str = "The secret the connector configuration names could \
     not be read as an SFTP user's credentials.";

/// `StatusMessage` for credentials the target server did not authenticate: the secret's
/// `Username` is no user of that server, or the key it holds is not one of that user's
/// SSH public keys.
const SFTP_CREDENTIALS_REJECTED: &str = "The SFTP server did not authenticate the \
     credentials the connector's secret holds.";

/// `StatusMessage` for a connection whose host-key exchange presented a key the
/// connector does not trust: `TrustedHostKeys` is "the public portion of the host key,
/// or keys, that are used to identify the external server to which you are connecting",
/// so a key set that does not carry the presented key identifies another server.
///
/// The service's recorded verdict for this condition, word for word — whole-sentence fixed
/// text with no variable part, like every verdict beside it.
const SFTP_HOST_KEY_NOT_TRUSTED: &str =
    "The server key did not match any of the TrustedHostKeys.";

/// What follows the first label in a Transfer Family server's own endpoint host: a
/// server is reached at `<server-id>.server.transfer.<region>.amazonaws.com`, so the
/// label in FRONT of this is the `ServerId` the endpoint belongs to.
const SERVER_ENDPOINT_PREFIX: &str = "server.transfer.";

/// The DNS suffix every endpoint host of this partition ends in.
const ENDPOINT_SUFFIX: &str = ".amazonaws.com";

/// The `Metadata` key of the provenance entry naming WHAT stored an object in a
/// Transfer Family server's Amazon S3 domain.
///
/// A key of S3's `Metadata` map, which `GetObject`/`HeadObject` bind with
/// `@httpPrefixHeaders("x-amz-meta-")`, so the stored entry is served back on the
/// header `x-amz-meta-user-agent`.
pub const UPLOAD_AGENT_METADATA_KEY: &str = "user-agent";

/// The value of [`UPLOAD_AGENT_METADATA_KEY`]: the fixed text Transfer Family stamps on
/// a file it stored in the server's storage on a client's behalf, which is what lets a
/// later reader of the object tell that this service wrote it.
pub const UPLOAD_AGENT: &str = "AWSTransfer";

/// The `Metadata` key of the provenance entry naming WHICH session stored the object —
/// served back on the header `x-amz-meta-user-agent-id`.
pub const UPLOAD_AGENT_ID_METADATA_KEY: &str = "user-agent-id";

/// The session one connector would run its transfers over, once a connection to the
/// endpoint its `Url` names has been established and authenticated.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Session {
    /// The server of this account the connector connected to.
    pub server_id: String,
    /// The user of that server the session authenticated as — whose home directory
    /// every remote path of this session resolves within.
    pub user_name: String,
}

impl Session {
    /// WHICH session this is, as the provenance of an object it stored names it: the
    /// user the session authenticated as and the server it is a session on, joined by
    /// `@` — both read off the session itself, never off a request.
    pub fn upload_agent_id(&self) -> String {
        format!("{}@{}", self.user_name, self.server_id)
    }

    /// The user metadata an object this session delivers into the server's Amazon S3
    /// domain is stored with: the provenance of the delivery, as the two entries
    /// [`UPLOAD_AGENT_METADATA_KEY`] and [`UPLOAD_AGENT_ID_METADATA_KEY`] name — what
    /// wrote the file and which session it arrived over.
    ///
    /// ONE place for it, so every path that stores a file arriving on a server stamps
    /// the same provenance, and a later `GetObject` or `HeadObject` of any such object
    /// serves the same two `x-amz-meta-*` headers. Nothing of the SOURCE object is
    /// carried with it: a transfer moves a file's BYTES over SFTP, which carries no
    /// user metadata of its own, so what the delivered object holds is this provenance.
    pub fn stored_object_metadata(&self) -> Vec<(String, String)> {
        vec![
            (
                UPLOAD_AGENT_METADATA_KEY.to_string(),
                UPLOAD_AGENT.to_string(),
            ),
            (
                UPLOAD_AGENT_ID_METADATA_KEY.to_string(),
                self.upload_agent_id(),
            ),
        ]
    }
}

/// What a connection attempt on one connector's SFTP configuration answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Probe {
    /// The host key the endpoint presented, when one was reached: `HostKey` is "the SSH
    /// public key of the remote SFTP server ... returned during the initial connection
    /// attempt", so it is reported for every attempt that got as far as the host-key
    /// exchange, whatever the verdict below.
    pub host_key: Option<String>,
    /// `TEST_CONNECTION_STATUS_OK` or `TEST_CONNECTION_STATUS_ERROR`.
    pub status: &'static str,
    /// The `StatusMessage` that says which: the model's success sentence, or the fixed
    /// text of the first condition that stopped the connection.
    pub message: &'static str,
    /// The authenticated session — `Some` exactly when [`Self::status`] is `OK`.
    pub session: Option<Session>,
}

impl Probe {
    /// The verdict for a connection that did not get established, with the condition
    /// that stopped it.
    fn refused(host_key: Option<String>, message: &'static str) -> Self {
        Self {
            host_key,
            status: st::TEST_CONNECTION_STATUS_ERROR,
            message,
            session: None,
        }
    }
}

/// WHERE one connector's SFTP connection goes, as the connector is stored.
///
/// `Url` and `EgressConfig` are mutually exclusive — a `VPC_LATTICE` connector carries the
/// egress configuration and no `Url`, a `SERVICE_MANAGED` one the other way round — so this
/// is the ONE value every path that opens a connection on a connector hands over, and
/// [`endpoint_of`] is the one place that reads the server out of it.
#[derive(Debug, Clone, Default)]
pub struct Target {
    /// `Url`: "the URL of the partner's AS2 or SFTP endpoint".
    pub url: Option<String>,
    /// `EgressConfig.VpcLattice`: the resource configuration that "defines the target SFTP
    /// server location", with the port the target listens on.
    pub egress_config: Option<ConnectorVpcLatticeEgressConfig>,
}

impl Target {
    /// The target the stored connector `connector` connects to.
    pub fn of(connector: &st::Connector) -> Self {
        Self {
            url: connector.url.clone(),
            egress_config: connector.egress_config.clone(),
        }
    }

    /// The TCP port a connection on this target goes to.
    ///
    /// A `VPC_LATTICE` connector names it outright (`PortNumber`, "defaults to 22 if not
    /// specified", already materialised on the stored connector), and a `Url` carries it in
    /// its authority — that member is "an SSH host and port a transfer dials" — read by the
    /// URL crate rather than by a hand-written split. A target that names none takes
    /// `SftpPorts`' documented default, which is the port an SFTP server serves on when its
    /// own configuration names none.
    fn port(&self) -> i32 {
        if let Some(egress) = self.egress_config.as_ref() {
            return egress.port_number.unwrap_or(st::DEFAULT_VPC_LATTICE_PORT);
        }
        self.url
            .as_deref()
            .and_then(|url| ::url::Url::parse(url).ok())
            .and_then(|parsed| parsed.port())
            .map_or(st::DEFAULT_SFTP_PORT, i32::from)
    }
}

/// The endpoint one connector's target names, as this emulator holds it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Endpoint {
    server_id: String,
    /// The public half of the host key that server serves with, when it has one that
    /// encodes.
    host_key: Option<String>,
}

/// Make the connection one connector's SFTP configuration describes and report what it
/// answered.
///
/// `region` is the Region the calling request was signed for — where a secret named by
/// a bare name, rather than by an ARN, is looked up, and where the peers that resolve a
/// VPC Lattice egress are addressed when the resource configuration's ARN names no Region
/// label. The state lock is taken for each
/// lookup and RELEASED before the secret is read, so no other request of this service
/// waits on Secrets Manager.
pub async fn probe(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    state: &::engine::ServiceState<st::ComAmazonawsTransferTransferserviceState>,
    region: &str,
    target: &Target,
    config: &SftpConnectorConfig,
) -> Probe {
    // The endpoint comes first, because the host-key exchange comes first: a key is
    // reported for every attempt that reached a server, including the attempts the
    // checks below then refuse.
    let endpoint = endpoint_of(callback, state, region, target).await;
    let host_key = endpoint.as_ref().and_then(|found| found.host_key.clone());

    // A configuration this service can already see is unusable needs no session to
    // decide it.
    if let Some(defect) = st::sftp_configuration_defect(config) {
        return Probe::refused(host_key, defect);
    }
    let Some(endpoint) = endpoint else {
        return Probe::refused(host_key, SFTP_ENDPOINT_UNREACHABLE);
    };

    // `UserSecretId` is "the identifier for the secret ... that contains the SFTP
    // user's private key, password, or both": the credentials the session offers are
    // read out of it, never taken from the request. The configuration check above has
    // already refused a connector that names no secret, so the member is here. WHICH
    // version of that secret they come out of is the connector's own ordered list of
    // staging labels, walked in order ([`authenticated_credentials`]).
    let secret_id = config.user_secret_id.as_deref().unwrap_or_default();
    let offered = authenticated_credentials(
        callback,
        state,
        region,
        &endpoint.server_id,
        secret_id,
        &st::ordered_version_stages(config),
    )
    .await;
    let credentials = match offered {
        Offered::Authenticated(credentials) => credentials,
        // Credentials were read and the server admitted none of them.
        Offered::Rejected => return Probe::refused(host_key, SFTP_CREDENTIALS_REJECTED),
        // No listed version stage could be read as credentials at all.
        Offered::Unreadable => return Probe::refused(host_key, SFTP_SECRET_UNUSABLE),
    };

    // The key the server presented has to be one the connector trusts, compared as
    // KEYS: two encodings of one key (a differing comment, say) are the same key, which
    // is what the OpenSSH fingerprint of each decides.
    let presented = host_key.as_deref().and_then(key_fingerprint);
    let trusts_it = config
        .trusted_host_keys
        .as_deref()
        .unwrap_or_default()
        .iter()
        .filter_map(|trusted| key_fingerprint(trusted))
        .any(|trusted| Some(&trusted) == presented.as_ref());
    if !trusts_it {
        return Probe::refused(host_key, SFTP_HOST_KEY_NOT_TRUSTED);
    }

    Probe {
        host_key,
        status: st::TEST_CONNECTION_STATUS_OK,
        message: st::TEST_CONNECTION_SUCCESS_MESSAGE,
        session: Some(Session {
            server_id: endpoint.server_id,
            user_name: credentials.user_name,
        }),
    }
}

/// The endpoint `target` names, when it names one this emulator serves AND that endpoint
/// is accepting SFTP sessions at the port the target reaches it on.
///
/// WHICH server the target names is read from the egress the connector carries: the first
/// label of the host a `Url` addresses ([`endpoint_server_id`]), or the server the resource
/// configuration a `VPC_LATTICE` connector points at resolves to
/// ([`super::vpc_lattice_egress::target_server_id`]). Whether that server is one a session
/// can be opened on is then decided ONCE, here, whichever egress found it.
///
/// A server that is not `ONLINE` has no SFTP endpoint listening ("the state of the
/// server ... `ONLINE` indicates that the server can accept jobs and transfer files"),
/// one whose `Protocols` do not include SFTP serves another protocol at it, and one whose
/// `ProtocolDetails.SftpPorts` do not carry the port the connector reaches it on has nothing
/// listening THERE — the port "must match the port on which the target SFTP server is
/// listening" ([`Target::port`]) — so none of the three is an SFTP endpoint a connector can
/// reach. The lock is taken MUTABLY because
/// a server's state transition is owed to the clock: the same settle every reader of
/// `State` performs, which materialises only a change that was already due.
async fn endpoint_of(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    state: &::engine::ServiceState<st::ComAmazonawsTransferTransferserviceState>,
    region: &str,
    target: &Target,
) -> Option<Endpoint> {
    let port = target.port();
    let server_id = match (target.url.as_deref(), target.egress_config.as_ref()) {
        (Some(url), _) => endpoint_server_id(url)?,
        // The peers that own the resource configuration and the endpoint interfaces are
        // asked with NO lock held, so the servers an address could resolve to are read out
        // first.
        (None, Some(egress)) => {
            let candidates = endpointed_servers(state);
            st::vpc_lattice_egress::target_server_id(callback, region, egress, port, &candidates)
                .await?
        }
        (None, None) => return None,
    };
    let mut guard = state.lock();
    let server = guard.servers.get_mut(&server_id)?;
    server.settle(Instant::now());
    let serving = server.state == st::SERVER_STATE_ONLINE
        && server
            .protocols
            .iter()
            .any(|protocol| protocol == st::PROTOCOL_SFTP)
        && listens_on(server.protocol_details.sftp_ports.as_deref(), port);
    if !serving {
        return None;
    }
    Some(Endpoint {
        host_key: guard.active_host_key_public(&server_id),
        server_id,
    })
}

/// Whether a server whose `ProtocolDetails.SftpPorts` are `configured` serves SFTP on `port`.
///
/// `SftpPorts` is "the ports and communication modes for SFTP connections to the server",
/// materialised at create time to the documented default
/// (`SftpPorts`: "if you don't specify any configurations during `CreateServer`, the service
/// uses port 22 ... by default"), so a server holding no entry at all is one that serves on
/// that default rather than one that serves nowhere.
fn listens_on(configured: Option<&[SftpPortWithOptions]>, port: i32) -> bool {
    let configured = configured.unwrap_or_default();
    if configured.is_empty() {
        return port == st::DEFAULT_SFTP_PORT;
    }
    configured.iter().any(|entry| entry.sftp_port == port)
}

/// Every server of this account that is reached THROUGH a VPC endpoint, with the id of that
/// endpoint: the servers a private address can resolve to.
///
/// The endpoint a server is reached through is the one this service placed for a server
/// hosted in the caller's VPC, or the one a `VPC_ENDPOINT` server names itself — the same
/// id a description of the server reports ([`st::reported_endpoint_details`]). The settle
/// is left to the serving check above: this is only WHICH servers an address could belong
/// to.
fn endpointed_servers(
    state: &::engine::ServiceState<st::ComAmazonawsTransferTransferserviceState>,
) -> Vec<st::vpc_lattice_egress::EndpointedServer> {
    let guard = state.lock();
    guard
        .servers
        .values()
        .filter_map(|server| {
            let vpc_endpoint_id = server.managed_vpc_endpoint_id.clone().or_else(|| {
                server
                    .endpoint_details
                    .as_ref()
                    .and_then(|details| details.vpc_endpoint_id.clone())
            })?;
            Some(st::vpc_lattice_egress::EndpointedServer {
                server_id: server.server_id.clone(),
                vpc_endpoint_id,
            })
        })
        .collect()
}

/// The `ServerId` of the Transfer Family server endpoint `url` addresses, when it
/// addresses one.
///
/// A server's endpoint host is `<server-id>.server.transfer.<region>.amazonaws.com`, so
/// the server is named by the first label of the host and the rest of the host is what
/// says the endpoint is a Transfer server's at all: a partner host that merely starts
/// with the same label names somebody else's server. The scheme, any port and any path
/// are not part of the host.
pub fn endpoint_server_id(url: &str) -> Option<String> {
    let after_scheme = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = after_scheme.split(['/', '?']).next()?;
    let host = authority.rsplit_once('@').map_or(authority, |(_, host)| host);
    let host = host.split(':').next()?.to_ascii_lowercase();
    let (label, rest) = host.split_once('.')?;
    let is_server_endpoint =
        rest.starts_with(SERVER_ENDPOINT_PREFIX) && rest.ends_with(ENDPOINT_SUFFIX);
    (is_server_endpoint && is_server_id(label)).then(|| label.to_string())
}

/// Whether `label` is a `ServerId` (`len 19..19`, pattern `^s-([0-9a-f]{17})$`).
fn is_server_id(label: &str) -> bool {
    label.len() == 19
        && label.starts_with("s-")
        && label[2..].bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

/// The credentials an SFTP connector's secret holds.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Credentials {
    /// `Username`: the user of the remote server the session authenticates as.
    pub user_name: String,
    /// `PrivateKey`: the SSH private key the session offers, when the secret holds one.
    pub private_key: Option<String>,
    /// `Password`: the password the session offers, when the secret holds one.
    pub password: Option<String>,
}

/// What the connector's secret offered the session: the credentials a listed version
/// stage held that the target server admitted, or why none were offered.
enum Offered {
    /// The credentials the session authenticated with.
    Authenticated(Credentials),
    /// Credentials were read, and the server admitted none of them.
    Rejected,
    /// No listed version stage could be read as an SFTP user's credentials at all.
    Unreadable,
}

/// The credentials of the secret `secret_id` names that the server `server_id` ADMITS,
/// looked for in the version stages `stages` lists, in that order.
///
/// `OrderedUserSecretVersionStages` is what says where the credentials come from: "when
/// establishing a connection, the connector attempts to retrieve the SFTP user's
/// credentials from each version stage in the order listed, and uses the first version it
/// can successfully retrieve. This lets you rotate the user secret without interrupting
/// connector operations." Rotation is what that order is FOR: a new version the remote
/// server does not accept yet is exactly the case the second stage covers, so a stage is
/// walked past both when the secret holds no version under it and when the version it
/// holds is one the server does not authenticate — and the session is opened with the
/// first version that does. A connector whose order lists one stage therefore offers that
/// one version and nothing else.
///
/// The state lock is taken per candidate and RELEASED before the next version is read, so
/// no other request of this service waits on Secrets Manager.
async fn authenticated_credentials(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    state: &::engine::ServiceState<st::ComAmazonawsTransferTransferserviceState>,
    region: &str,
    server_id: &str,
    secret_id: &str,
    stages: &[&str],
) -> Offered {
    let mut read_any = false;
    for stage in stages {
        let Some(credentials) = read_credentials(callback, region, secret_id, stage).await else {
            continue;
        };
        read_any = true;
        let admitted = {
            let guard = state.lock();
            authenticates(&guard, server_id, &credentials)
        };
        if admitted {
            return Offered::Authenticated(credentials);
        }
    }
    if read_any {
        Offered::Rejected
    } else {
        Offered::Unreadable
    }
}

/// Read the SFTP user's credentials out of the version of the secret `secret_id` names
/// that carries the staging label `stage`.
///
/// The value of that version is the documented
/// `{"Username": ..., "PrivateKey": ..., "Password": ...}` document, of which the user
/// name and at least one credential are what a session can be offered. `None` when the
/// secret holds no version under that label, when it cannot be read at all, or when the
/// version read is not that document — none of which is a credential this service may
/// invent one for.
async fn read_credentials(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
    secret_id: &str,
    stage: &str,
) -> Option<Credentials> {
    let region = secret_region(secret_id, region);
    let answer = secrets_manager_client(callback, &region)
        .get_secret_value()
        .secret_id(secret_id)
        .version_stage(stage)
        .send()
        .await;
    let value = match answer {
        Ok(value) => value,
        Err(error) => {
            // Visible to an operator: the test reports that the secret could not be
            // read as credentials, and this is what says which answer each listed
            // stage got.
            ::tracing::info!(
                error = %::aws_smithy_types::error::display::DisplayErrorContext(&error),
                "a version stage of the secret an SFTP connector names could not be read"
            );
            return None;
        }
    };
    let document: ::serde_json::Value = ::serde_json::from_str(value.secret_string()?).ok()?;
    let member = |name: &str| {
        document
            .get(name)
            .and_then(::serde_json::Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(str::to_string)
    };
    let credentials = Credentials {
        user_name: member("Username")?,
        private_key: member("PrivateKey"),
        password: member("Password"),
    };
    // A document that names a user and no credential at all offers the session nothing
    // to authenticate with, so it is not a credential document either.
    (credentials.private_key.is_some() || credentials.password.is_some()).then_some(credentials)
}

/// The Region the secret `secret_id` lives in: the Region segment of its ARN, and —
/// for a secret named by its bare name, which the ARN pattern is not — the Region the
/// request that reached this code was signed for.
fn secret_region(secret_id: &str, request_region: &str) -> String {
    secret_id
        .strip_prefix("arn:")
        .and_then(|rest| rest.split(':').nth(2))
        .filter(|segment| !segment.is_empty())
        .unwrap_or(request_region)
        .to_string()
}

/// Whether the target server authenticates `credentials`.
///
/// A SERVICE_MANAGED server authenticates an SFTP user by the SSH keys that user holds,
/// so the session is admitted when the user is one of that server's and its keys are
/// what the offered credential belongs to:
///
/// * a user the server does not hold, and a user that holds no readable SSH public key
///   at all, authenticate nothing — both are definite negatives;
/// * an offered PRIVATE key the emulator can read is admitted exactly when its public
///   half is one of that user's keys, compared as KEYS (by the OpenSSH fingerprint of
///   each), so an encoding difference is not a different key;
/// * an offered credential whose correspondence to those keys this emulator cannot
///   establish — a private key in a format it does not implement, a password, which a
///   service-managed server stores nothing to compare against — is EVIDENCE OF NOTHING
///   about that credential, so the session is not refused on it; what admits it is the
///   user's own keys, which are what the server authenticates with.
fn authenticates(
    state: &st::ComAmazonawsTransferTransferserviceState,
    server_id: &str,
    credentials: &Credentials,
) -> bool {
    let Some(user) = state
        .users
        .get(&(server_id.to_string(), credentials.user_name.clone()))
    else {
        return false;
    };
    let held: Vec<String> = user
        .ssh_public_keys
        .iter()
        .filter_map(|held| key_fingerprint(&held.ssh_public_key_body))
        .collect();
    if held.is_empty() {
        return false;
    }
    match credentials
        .private_key
        .as_deref()
        .and_then(st::read_host_key)
    {
        Some(offered) => held.contains(&offered.fingerprint),
        None => true,
    }
}

/// The SHA256 fingerprint of an SSH PUBLIC key, when `material` is one.
///
/// The identity of a key, read by the crate that implements the OpenSSH key formats:
/// comparing fingerprints is comparing keys, where comparing the encodings would make
/// a comment or a trailing newline a different key. Rendered through the service's own
/// one renderer (`state::fingerprint_of`), so a fingerprint computed here to compare two
/// keys is the same text as the one a reader of either key reports.
fn key_fingerprint(material: &str) -> Option<String> {
    Some(st::fingerprint_of(
        &::ssh_key::PublicKey::from_openssh(material).ok()?,
    ))
}

/// A Secrets Manager client over the IN-PROCESS callback into this same emulator: the
/// secret an SFTP connector names is one this emulator holds, so the lookup never
/// leaves the process.
///
/// The transport is in-process, so everything a network client needs and this one
/// cannot have is disabled: retries, timeouts, stalled-stream protection and identity
/// caching each need a sleep implementation the callback transport is not given, and
/// there is nothing behind it to retry.
fn secrets_manager_client(
    callback: &::smithy_server_runtime::EmbeddedEmulator,
    region: &str,
) -> ::aws_sdk_secretsmanager::Client {
    let config = ::aws_sdk_secretsmanager::Config::builder()
        .behavior_version(::aws_sdk_secretsmanager::config::BehaviorVersion::latest())
        .region(::aws_sdk_secretsmanager::config::Region::new(
            region.to_string(),
        ))
        .endpoint_url(format!("https://secretsmanager.{region}.amazonaws.com"))
        .credentials_provider(callback.aws_credentials_provider())
        .http_client(callback.http_client())
        .retry_config(::aws_sdk_secretsmanager::config::retry::RetryConfig::disabled())
        .timeout_config(::aws_sdk_secretsmanager::config::timeout::TimeoutConfig::disabled())
        .identity_cache(::aws_sdk_secretsmanager::config::IdentityCache::no_cache())
        .stalled_stream_protection(
            ::aws_sdk_secretsmanager::config::StalledStreamProtectionConfig::disabled(),
        )
        .build();
    ::aws_sdk_secretsmanager::Client::from_conf(config)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A server endpoint host names the server in its first label; anything else names
    /// no server of this emulator.
    #[test]
    fn a_server_endpoint_url_names_its_server() {
        let server = "s-0123456789abcdef0";
        // (case, url, the ServerId it names)
        let rows: [(&str, &str, Option<&str>); 8] = [
            (
                "the endpoint host of a server",
                "sftp://s-0123456789abcdef0.server.transfer.us-west-2.amazonaws.com",
                Some(server),
            ),
            (
                "the same host with a port and a path",
                "sftp://s-0123456789abcdef0.server.transfer.eu-west-1.amazonaws.com:22/inbox",
                Some(server),
            ),
            (
                "the same host with no scheme",
                "s-0123456789abcdef0.server.transfer.us-east-1.amazonaws.com",
                Some(server),
            ),
            (
                "a partner host whose first label looks like a ServerId",
                "sftp://s-0123456789abcdef0.partner.example.com",
                None,
            ),
            ("a partner host", "sftp://partner.example.com", None),
            (
                "a host whose first label is no ServerId",
                "sftp://files.server.transfer.us-west-2.amazonaws.com",
                None,
            ),
            (
                "a ServerId with a non-hex digit",
                "sftp://s-0123456789abcdefg.server.transfer.us-west-2.amazonaws.com",
                None,
            ),
            ("no host at all", "sftp://", None),
        ];
        for (case, url, expected) in rows {
            let actual = endpoint_server_id(url);
            assert_eq!(
                actual.as_deref(),
                expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }

    /// RULE: the port a connection on a target goes to is the one that target's egress
    /// names — `PortNumber` for a VPC Lattice egress, the authority's port for a `Url` —
    /// falling back to the documented default; and a server serves SFTP on the ports its
    /// `SftpPorts` carry, which is that same default when it carries none.
    ///
    /// The rows span both halves over values the recorded call never carried: a named port,
    /// an absent one, a `Url` with and without a port, a server configured with one
    /// non-default port, one configured with several, and the port bounds `SftpPort` admits
    /// (`smithy_query(query="shape",shape="SftpPort")` -> `@range min 1 max 65535`).
    #[test]
    fn the_targets_port_is_the_egress_port_and_a_server_serves_on_its_own_ports() {
        let egress = |port_number: Option<i32>| Target {
            url: None,
            egress_config: Some(ConnectorVpcLatticeEgressConfig {
                resource_configuration_arn: "arn:aws:vpc-lattice:us-east-1:000000000000:\
                     resourceconfiguration/rcfg-0123456789abcdef0"
                    .to_string(),
                port_number,
            }),
        };
        let url = |url: &str| Target {
            url: Some(url.to_string()),
            egress_config: None,
        };
        // (case, the target, the port a connection on it goes to)
        let targets: [(&str, Target, i32); 7] = [
            ("a VPC Lattice egress naming the SFTP port", egress(Some(22)), 22),
            ("a VPC Lattice egress naming another port", egress(Some(2222)), 2222),
            ("a VPC Lattice egress naming the lowest port", egress(Some(1)), 1),
            (
                "a VPC Lattice egress naming the highest port",
                egress(Some(65_535)),
                65_535,
            ),
            ("a VPC Lattice egress naming none", egress(None), 22),
            (
                "a Url carrying a port in its authority",
                url("sftp://s-0123456789abcdef0.server.transfer.us-east-1.amazonaws.com:2222"),
                2222,
            ),
            (
                "a Url carrying no port",
                url("sftp://s-0123456789abcdef0.server.transfer.us-east-1.amazonaws.com"),
                22,
            ),
        ];
        for (case, target, expected) in targets {
            let port = target.port();
            assert_eq!(
                port, expected,
                "case {case:?}: expected the connection to go to port {expected}, got {port}"
            );
        }

        let entry = |sftp_port: i32| SftpPortWithOptions {
            sftp_port,
            communication_mode: None,
        };
        // (case, the server's SftpPorts, the port asked about, whether it serves there)
        let served: [(&str, Option<Vec<SftpPortWithOptions>>, i32, bool); 7] = [
            ("no configuration at all: the default port", None, 22, true),
            ("no configuration at all: another port", None, 2222, false),
            ("an empty list: the default port", Some(Vec::new()), 22, true),
            ("one non-default port, asked for", Some(vec![entry(2222)]), 2222, true),
            (
                "one non-default port, asked for the default",
                Some(vec![entry(2222)]),
                22,
                false,
            ),
            (
                "several ports, the second of them",
                Some(vec![entry(22), entry(2222)]),
                2222,
                true,
            ),
            (
                "several ports, none of them",
                Some(vec![entry(22), entry(2222)]),
                443,
                false,
            ),
        ];
        for (case, configured, port, expected) in served {
            let serves = listens_on(configured.as_deref(), port);
            assert_eq!(
                serves, expected,
                "case {case:?}: expected the server to serve port {port}: {expected}, got \
                 {serves}"
            );
        }
    }

    /// A secret named by an ARN is looked up where the ARN says it lives; one named by
    /// its bare name, where the request was signed for.
    #[test]
    fn a_secrets_region_comes_from_its_arn() {
        let rows = [
            (
                "an ARN naming its Region",
                "arn:aws:secretsmanager:eu-central-1:000000000000:secret:sftp-ab12cd",
                "eu-central-1",
            ),
            ("a bare secret name", "aws/transfer/partner", "us-west-2"),
            (
                "an ARN with an empty Region segment",
                "arn:aws:secretsmanager::000000000000:secret:sftp-ab12cd",
                "us-west-2",
            ),
        ];
        for (case, secret_id, expected) in rows {
            let actual = secret_region(secret_id, "us-west-2");
            assert_eq!(
                actual, expected,
                "case {case:?}: expected {expected:?}, got {actual:?}"
            );
        }
    }
}
