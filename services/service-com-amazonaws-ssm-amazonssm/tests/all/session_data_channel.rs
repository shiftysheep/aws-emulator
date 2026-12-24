// SPDX-License-Identifier: CC0-1.0

//! The DATA CHANNEL a started session's `StreamUrl` names, driven end to end: the handshake it
//! completes, the token it admits, the shell in the node's guest it carries, and the log the
//! session leaves in Amazon S3 when it ends.
//!
//! # The rule under test
//!
//! > `StartSession` answers "a URL and token that can be used to open a WebSocket connection
//! > for sending input and receiving outputs", and that `StreamUrl` is a data channel THIS
//! > emulator serves: a client that opens it and presents that session's `TokenValue` types
//! > into the shell of the target node's own guest and reads back what the node wrote, so what
//! > one line sets is there for the next and the shell exiting ends the session. A token is one
//! > session's: a token no session was handed, another session's, a token presented a second
//! > time while the stream is already being carried, and the token of a session that has been
//! > terminated each open no stream. When the session ends, its log is written to the bucket
//! > its own Session document names, under that bucket's default encryption configuration.
//!
//! # What the rows span
//!
//! The lines a client types (what each writes, and what the line after it then sees), every way
//! a connection can present a token that is not the one its session admits, and — for the log —
//! whether the destination bucket carries a default encryption configuration of its own,
//! whether the document states a key prefix, and whether it names a bucket at all.
//!
//! Nothing is asserted off a state struct: every session is opened through `StartSession`'s own
//! wire call, every byte is read off a real connection to the announced channel framed the way
//! a Session Manager client frames it, and every object is read back through Amazon S3's own
//! front door.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use serde_json::json;
use service_common::session_manager_agent_message::{self as agent_message, AgentMessage};
use tokio::net::TcpStream;
use tokio_tungstenite::tungstenite::Message;

use super::ec2_instance_managed_nodes::{
    launched_long_enough_ago, Emulator, Grant, AL2023_NAME_PATTERN, REGION, SSM_CORE_POLICY_ARN,
};

/// How long a case waits for one frame off the channel before failing: generous for a loaded
/// test machine, and bounded so a case nothing answers fails instead of hanging the suite.
const FRAME_DEADLINE: Duration = Duration::from_secs(30);

/// The status a completed opening handshake carries (RFC 6455 §4.1).
const SWITCHING_PROTOCOLS: u16 = 101;

/// The loopback host the core binds a resource listener on by default, and so the only address
/// these cases ever dial.
const LOOPBACK_HOST: &str = "127.0.0.1";

/// The XML namespace a client puts on an Amazon S3 request payload.
const S3_XMLNS: &str = "http://s3.amazonaws.com/doc/2006-03-01/";

/// The headers Amazon S3 reports a stored object's encryption in.
const SSE_HEADER: &str = "x-amz-server-side-encryption";
/// See [`SSE_HEADER`].
const SSE_KMS_KEY_HEADER: &str = "x-amz-server-side-encryption-aws-kms-key-id";

/// The `ServerSideEncryption` value a bucket that was never configured encrypts an object
/// under: "by default, all buckets have a default encryption configuration that uses
/// server-side encryption with Amazon S3 managed keys (SSE-S3)" (`GetBucketEncryption`).
const SSE_S3: &str = "AES256";

/// The `SessionStatus` a session a client is connected to carries, and the one a session that
/// has ended carries (the modelled `SessionStatus` enum).
const CONNECTED: &str = "Connected";
/// See [`CONNECTED`].
const TERMINATED: &str = "Terminated";
/// The `SessionStatus` of a session whose client is no longer connected to it, which
/// "connections can be resumed for" (`ResumeSession`) — same enum.
const DISCONNECTED: &str = "Disconnected";

/// The socket a client gets from a completed handshake.
type ClientSocket = tokio_tungstenite::WebSocketStream<TcpStream>;

/// The prompt a Session Manager session's shell writes when it is ready for a line: the session
/// runs as the non-root session user, so what a client reads before it types ends in that user's
/// prompt character.
const PROMPT_END: &str = "$ ";

/// The prompt the SUPERUSER's shell writes, which a Session Manager session's shell is not.
const SUPERUSER_PROMPT_END: &str = "# ";

/// What a terminal writes to end a line, so the PROMPT is what follows the last of them.
const TERMINAL_NEWLINE: &str = "\r\n";

/// The RFC 6455 §7.4.1 status code a channel is closed with for data the endpoint does not
/// accept.
const UNSUPPORTED_DATA: u16 = 1003;

/// The RFC 6455 §7.4.1 status code a channel whose purpose has been fulfilled is closed with,
/// which is what a session whose stream is over is.
const NORMAL_CLOSURE: u16 = 1000;

/// The fixed text a channel presented a token it cannot read is closed with, followed by the
/// schema version that token read as on it.
const TOKEN_SCHEMA_REFUSAL: &str = "Token has invalid schema version: ";

/// A client of one session's data channel: the socket, and the sequence its own messages stand
/// in — a Session Manager client numbers what it sends.
struct Channel {
    socket: ClientSocket,
    written: i64,
    /// The CLOSE this channel was ended with, as a client reads it: the status code the close
    /// frame carried (`None` for a close carrying none) and the sentence with it.
    closed: Option<(Option<u16>, String)>,
}

impl Channel {
    /// Send one `input_stream_data` message carrying `payload` of `payload_type`, as a client
    /// sends its keystrokes, its terminal size and its handshake answer.
    async fn send(&mut self, case: &str, payload_type: u32, payload: Vec<u8>) {
        let sequence = self.written;
        self.written += 1;
        let message = AgentMessage::new(
            agent_message::INPUT_STREAM_DATA,
            sequence,
            payload_type,
            payload,
            [u8::try_from(sequence % 251).unwrap_or_default(); 16],
            0,
            if sequence == 0 {
                agent_message::FLAG_FIRST
            } else {
                0
            },
        );
        self.socket
            .send(Message::Binary(message.encode().into()))
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the client's message must be sent, got {error}")
            });
    }

    /// Type one command LINE into the session, as a client types it: the characters and the
    /// return that ends the line.
    async fn type_line(&mut self, case: &str, line: &str) {
        self.send(
            case,
            agent_message::PAYLOAD_TYPE_OUTPUT,
            format!("{line}\n").into_bytes(),
        )
        .await;
    }

    /// State the size of the client's terminal, as a client does when its window changes.
    async fn resize(&mut self, case: &str, rows: u32, columns: u32) {
        self.send(
            case,
            agent_message::PAYLOAD_TYPE_SIZE,
            json!({ "cols": columns, "rows": rows })
                .to_string()
                .into_bytes(),
        )
        .await;
    }

    /// The next agent message the channel delivers, or `None` when the channel closed or none
    /// arrives within [`FRAME_DEADLINE`]. A close is KEPT ([`Channel::closed`]), because the
    /// status code and reason it carries are what a client reads a refusal off.
    async fn next_message(&mut self, case: &str) -> Option<AgentMessage> {
        match tokio::time::timeout(FRAME_DEADLINE, self.socket.next()).await {
            Ok(Some(Ok(Message::Binary(bytes)))) => Some(
                AgentMessage::decode(&bytes)
                    .unwrap_or_else(|| panic!("case {case:?}: a frame is not an agent message")),
            ),
            Ok(Some(Ok(Message::Close(frame)))) => {
                self.closed = Some(match frame {
                    Some(frame) => (Some(u16::from(frame.code)), frame.reason.to_string()),
                    None => (None, String::new()),
                });
                None
            }
            Ok(None) => None,
            Ok(Some(Ok(other))) => panic!("case {case:?}: unexpected frame {other:?}"),
            Ok(Some(Err(error))) => panic!("case {case:?}: the channel failed: {error}"),
            Err(_elapsed) => None,
        }
    }

    /// Read the stream until everything it has delivered so far CONTAINS `wanted`, and answer
    /// what was read. The output of a line is written as the line runs, so a case reads until
    /// what it is waiting for is there rather than assuming one message carries it.
    async fn read_until(&mut self, case: &str, wanted: &str) -> String {
        let mut read = String::new();
        while !read.contains(wanted) {
            let Some(message) = self.next_message(case).await else {
                panic!(
                    "case {case:?}: expected the stream to carry {wanted:?}, got {read:?} \
                     before it ended"
                );
            };
            if message.message_type == agent_message::OUTPUT_STREAM_DATA
                && message.payload_type == agent_message::PAYLOAD_TYPE_OUTPUT
            {
                read.push_str(message.payload_text().unwrap_or_default());
            }
        }
        read
    }
}

/// An emulator holding one managed node a session can be opened to, with that node's id.
async fn node(emulator: &Emulator, case: &str, role: &str) -> String {
    let profile = emulator
        .profile(case, role, &Grant::Attached(SSM_CORE_POLICY_ARN))
        .await;
    let image = emulator.image(case, AL2023_NAME_PATTERN).await;
    let instance = emulator.launch(case, &image, Some(&profile)).await;
    emulator.launched_ago(&instance, launched_long_enough_ago());
    let reported = emulator.nodes(case, REGION).await;
    assert!(
        reported.contains_key(&instance),
        "case {case:?}: the launched instance must become a managed node first, got {:?}",
        reported.keys().collect::<Vec<_>>()
    );
    instance
}

/// Start one session against `target`, optionally running the Session document `document`, and
/// answer its id, the channel it announced and the token that channel admits.
async fn start_session(
    emulator: &Emulator,
    case: &str,
    target: &str,
    document: Option<&str>,
) -> (String, String, String) {
    let mut request = json!({ "Target": target });
    if let Some(name) = document {
        request["DocumentName"] = json!(name);
    }
    let (status, body) = emulator.ssm(REGION, "StartSession", &request).await;
    assert_eq!(
        status, 200,
        "case {case:?}: StartSession must be served, got {status}: {body}"
    );
    let read = |member: &str| {
        body[member]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: StartSession must answer {member}: {body}"))
            .to_string()
    };
    (read("SessionId"), read("StreamUrl"), read("TokenValue"))
}

/// The `Status` this endpoint reports for `session_id`, or `None` when it reports no such
/// session.
async fn session_status(emulator: &Emulator, case: &str, session_id: &str) -> Option<String> {
    for state in ["Active", "History"] {
        let (status, body) = emulator
            .ssm(
                REGION,
                "DescribeSessions",
                &json!({
                    "State": state,
                    "Filters": [{ "key": "SessionId", "value": session_id }],
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: DescribeSessions({state}) must be served, got {status}: {body}"
        );
        if let Some(reported) = body["Sessions"].as_array().and_then(|found| found.first()) {
            return reported["Status"].as_str().map(str::to_string);
        }
    }
    None
}

/// End `session_id` through this service's own front door.
async fn terminate_session(emulator: &Emulator, case: &str, session_id: &str) {
    let (status, body) = emulator
        .ssm(REGION, "TerminateSession", &json!({ "SessionId": session_id }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: TerminateSession must be served, got {status}: {body}"
    );
}

/// The port of an announced `StreamUrl`, having checked its host is [`LOOPBACK_HOST`] — so the
/// dial below names that literal and reaches nothing else — and the path it carries.
fn dialled(case: &str, stream_url: &str) -> (u16, String) {
    let rest = stream_url
        .strip_prefix("wss://")
        .unwrap_or_else(|| panic!("case {case:?}: expected a wss:// URL, got {stream_url:?}"));
    let (authority, path) = rest
        .split_once('/')
        .unwrap_or_else(|| panic!("case {case:?}: expected a path, got {stream_url:?}"));
    let (host, port) = authority
        .rsplit_once(':')
        .unwrap_or_else(|| panic!("case {case:?}: expected a host:port, got {authority:?}"));
    assert_eq!(
        host, LOOPBACK_HOST,
        "case {case:?}: a session's channel must be served on this emulator's own loopback \
         listener, got {authority:?}"
    );
    let port = port
        .parse()
        .unwrap_or_else(|_| panic!("case {case:?}: expected a port, got {authority:?}"));
    (port, format!("/{path}"))
}

/// Open the data channel `stream_url` names and present `token` on it, as a Session Manager
/// client does — up to and including the channel's own opening message, which is what carries
/// the token. What the agent then sends is the caller's to read.
async fn opened(case: &str, stream_url: &str, token: &str) -> Channel {
    let (port, path) = dialled(case, stream_url);
    // The emulator's own loopback port, named as a literal: a case dials this address and
    // nothing else ([`dialled`] has already held the announced host to it).
    let stream = TcpStream::connect(("127.0.0.1", port))
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the announced channel must accept a connection, got {error}")
        });
    let (socket, response) =
        tokio_tungstenite::client_async(format!("ws://{LOOPBACK_HOST}:{port}{path}"), stream)
            .await
            .unwrap_or_else(|error| {
                panic!("case {case:?}: the opening handshake must complete, got {error}")
            });
    assert_eq!(
        response.status().as_u16(),
        SWITCHING_PROTOCOLS,
        "case {case:?}: a completed handshake must answer 101"
    );
    let mut channel = Channel {
        socket,
        written: 0,
        closed: None,
    };
    // The opening message a Session Manager client sends on a data channel, carrying the token
    // the call that minted the session answered.
    channel
        .socket
        .send(Message::Text(
            json!({
                "MessageSchemaVersion": "1.0",
                "RequestId": "00000000-0000-0000-0000-000000000001",
                "TokenValue": token,
                "ClientId": "00000000-0000-0000-0000-000000000002",
                "ClientVersion": "1.2.0.0",
            })
            .to_string()
            .into(),
        ))
        .await
        .unwrap_or_else(|error| {
            panic!("case {case:?}: the opening message must be sent, got {error}")
        });
    channel
}

/// Answer the agent's handshake, as a Session Manager client does: the session type it was asked
/// to process.
async fn answer_handshake(channel: &mut Channel, case: &str) {
    channel
        .send(
            case,
            agent_message::PAYLOAD_TYPE_HANDSHAKE_RESPONSE,
            json!({
                "ClientVersion": "1.2.0.0",
                "ProcessedClientActions": [{ "ActionType": "SessionType", "ActionStatus": 1 }],
            })
            .to_string()
            .into_bytes(),
        )
        .await;
}

/// Open the data channel `stream_url` names and present `token` on it, as a Session Manager
/// client does: the established channel, or `None` when the channel closed instead of carrying
/// the session.
///
/// The agent states its handshake first, on the handshake's own message; a client answers it and
/// the session's own stream follows.
async fn dial(case: &str, stream_url: &str, token: &str) -> Option<Channel> {
    let mut channel = opened(case, stream_url, token).await;
    let first = channel.next_message(case).await?;
    if first.message_type == agent_message::CHANNEL_CLOSED {
        return None;
    }
    assert_eq!(
        (first.message_type.as_str(), first.payload_type),
        (
            agent_message::HANDSHAKE,
            agent_message::PAYLOAD_TYPE_HANDSHAKE_REQUEST
        ),
        "case {case:?}: expected the agent's handshake request first, got {first:?}"
    );
    answer_handshake(&mut channel, case).await;
    Some(channel)
}

/// Open the channel `stream_url` names presenting `token` and read it until it ends, answering
/// the CLOSE it was ended with: the status code the close frame carried and the sentence with it
/// — `(None, "")` for a channel nothing closed, which is what a client reads off one left open.
async fn dial_refused(case: &str, stream_url: &str, token: &str) -> (Option<u16>, String) {
    let mut channel = opened(case, stream_url, token).await;
    while channel.next_message(case).await.is_some() {}
    channel.closed.clone().unwrap_or_default()
}

/// Read the channel until the session's shell writes its prompt, and answer what was read,
/// having held that prompt to the one a Session Manager session's shell writes: the non-root
/// session user's, never the superuser's.
async fn read_until_prompt(channel: &mut Channel, case: &str) -> String {
    let read = channel.read_until(case, PROMPT_END).await;
    let prompt = read.rsplit(TERMINAL_NEWLINE).next().unwrap_or(&read);
    assert!(
        read.ends_with(PROMPT_END) && !prompt.ends_with(SUPERUSER_PROMPT_END),
        "case {case:?}: expected the session user's prompt, ending in {PROMPT_END:?} and not in \
         {SUPERUSER_PROMPT_END:?}, got {prompt:?} of {read:?}"
    );
    read
}

/// RULE: the `StreamUrl` a start announces completes a WebSocket handshake on this emulator and
/// then carries the shell of the target node's own guest — each line the client types echoed,
/// run in that guest and answered with what the guest wrote, with what one line left there for
/// the next.
#[tokio::test]
async fn a_started_sessions_stream_url_carries_the_shell_of_the_nodes_guest() {
    let emulator = Emulator::new();
    let case = "the session of a managed node";
    let instance = node(&emulator, case, "session-channel-shell").await;
    let (session_id, stream_url, token) = start_session(&emulator, case, &instance, None).await;

    let mut channel = dial(case, &stream_url, &token)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the session's own token must open its channel"));
    // The prompt the shell writes when it is ready for a line, which is what a client reads
    // before it types.
    read_until_prompt(&mut channel, case).await;
    // A client states the size of its terminal; the channel acknowledges it and the session
    // goes on.
    channel.resize(case, 40, 120).await;

    /// One row: what the case is, the line the client types, and what the stream must then
    /// carry.
    ///
    /// The rows differ along what the rule generalises over: a line whose output is its own
    /// argument, one the SHELL computes, and a pair where what the first line left in the
    /// session is what the second reads — which is what makes it one session rather than a
    /// line at a time.
    type Row = (&'static str, &'static str, &'static str);
    let rows: [Row; 4] = [
        ("a line that writes its argument", "echo opened-marker", "opened-marker"),
        (
            "a line the shell computes",
            "echo $((6*7))-marker",
            "42-marker",
        ),
        ("a line that sets a variable", "kept=held-marker", PROMPT_END),
        (
            "a line that reads what the line before it set",
            "echo $kept",
            "held-marker",
        ),
    ];
    for (row, typed, wanted) in rows {
        channel.type_line(row, typed).await;
        let read = channel.read_until(row, wanted).await;
        assert!(
            read.contains(typed),
            "case {row:?}: expected the terminal to echo {typed:?}, got {read:?}"
        );
        assert!(
            read.contains(wanted),
            "case {row:?}: expected the stream to carry {wanted:?}, got {read:?}"
        );
    }
    assert_eq!(
        session_status(&emulator, case, &session_id).await.as_deref(),
        Some(CONNECTED),
        "case {case:?}: a session whose stream is being carried is connected"
    );

    // The shell EXITING ends the session: the channel says it is over, the WebSocket is closed
    // normally, and from then on the session is reported as terminated.
    channel.type_line(case, "exit").await;
    let mut closed = false;
    while let Some(message) = channel.next_message(case).await {
        if message.message_type == agent_message::CHANNEL_CLOSED {
            closed = true;
        }
    }
    assert!(
        closed,
        "case {case:?}: expected the channel to be closed when the shell exited"
    );
    assert_eq!(
        channel.closed.as_ref().map(|(code, reason)| (*code, reason.as_str())),
        Some((Some(NORMAL_CLOSURE), "")),
        "case {case:?}: expected the channel of a session whose stream is over to be closed \
         normally, got {:?}",
        channel.closed
    );
    assert_eq!(
        session_status(&emulator, case, &session_id).await.as_deref(),
        Some(TERMINATED),
        "case {case:?}: a session whose shell exited has ended"
    );
}

/// RULE: a session's data channel admits the token THAT session was handed and nothing else —
/// a token no session was handed, another session's, the same token a second time while the
/// stream is already being carried, and the token of a session that has been terminated each
/// open no stream, and are told so ON the channel rather than at the handshake.
#[tokio::test]
async fn a_data_channel_admits_only_the_token_its_own_session_was_handed() {
    let emulator = Emulator::new();
    let case = "the sessions of a managed node";
    let instance = node(&emulator, case, "session-channel-tokens").await;
    let (_, carried_url, carried_token) =
        start_session(&emulator, case, &instance, None).await;
    let (other_id, _, other_token) = start_session(&emulator, case, &instance, None).await;
    let (ended_id, ended_url, ended_token) = start_session(&emulator, case, &instance, None).await;
    terminate_session(&emulator, case, &ended_id).await;

    // The stream of the first session IS carried, which is what makes the "already carried" row
    // below a second connection rather than the first.
    let mut held = dial(case, &carried_url, &carried_token)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the session's own token must open its channel"));
    read_until_prompt(&mut held, case).await;

    /// One row: what the case is, the channel dialled and the token presented on it.
    type Row = (&'static str, String, String);
    let rows: [Row; 4] = [
        (
            "a token no session was handed",
            carried_url.clone(),
            "not-a-token-this-endpoint-minted".to_string(),
        ),
        (
            "another session's token",
            carried_url.clone(),
            other_token.clone(),
        ),
        (
            "the same token while the stream is already carried",
            carried_url.clone(),
            carried_token.clone(),
        ),
        (
            "the token of a session that has been terminated",
            ended_url.clone(),
            ended_token.clone(),
        ),
    ];
    for (row, url, token) in rows {
        let refused = dial(row, &url, &token).await;
        assert!(
            refused.is_none(),
            "case {row:?}: expected the channel to be closed rather than carry a session"
        );
    }
    // None of the refusals changed what the endpoint holds of the sessions they named.
    assert_eq!(
        session_status(&emulator, case, &other_id).await.as_deref(),
        Some(CONNECTED),
        "case {case:?}: a session whose token was presented elsewhere is untouched"
    );
    assert_eq!(
        session_status(&emulator, case, &ended_id).await.as_deref(),
        Some(TERMINATED),
        "case {case:?}: a terminated session stays terminated"
    );
}

/// RULE: the HANDSHAKE is about the channel and the STREAM is the session. The agent states its
/// handshake on the handshake's own message, the client answers it and the agent completes it,
/// and the session's stream follows: every `output_stream_data` message on it carries the shell's
/// output and nothing else, numbered from the stream's first without a gap — neither the
/// handshake, nor the acknowledgement of a client's message, nor the message that ends the
/// channel is one of them. The stream's first bytes are the prompt of the shell the session runs
/// as.
#[tokio::test]
async fn the_handshake_is_the_channels_and_the_streams_messages_are_the_sessions_output() {
    let emulator = Emulator::new();
    let case = "the stream of a managed node's session";
    let instance = node(&emulator, case, "session-channel-stream").await;
    let (_, stream_url, token) = start_session(&emulator, case, &instance, None).await;

    let mut channel = opened(case, &stream_url, &token).await;
    // The agent's first message is the handshake REQUEST, which states the actions the client
    // must process — on the handshake's own message, so a client rendering the session's stream
    // never renders it.
    let request = channel
        .next_message(case)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the agent must state its handshake"));
    assert_eq!(
        (request.message_type.as_str(), request.payload_type),
        (
            agent_message::HANDSHAKE,
            agent_message::PAYLOAD_TYPE_HANDSHAKE_REQUEST
        ),
        "case {case:?}: expected the handshake request on the handshake's own message, got \
         {request:?}"
    );
    let stated: serde_json::Value =
        serde_json::from_str(request.payload_text().unwrap_or_default()).unwrap_or_else(|error| {
            panic!("case {case:?}: the handshake request must be its own payload, got {error}")
        });
    assert!(
        stated["RequestedClientActions"]
            .as_array()
            .is_some_and(|actions| !actions.is_empty()),
        "case {case:?}: expected the actions the client must process, got {stated}"
    );
    let handshake_text = request.payload_text().unwrap_or_default().to_string();
    answer_handshake(&mut channel, case).await;

    let marker = "stream-marker";
    let typed = format!("echo {marker}");
    let mut streamed: Vec<AgentMessage> = Vec::new();
    let mut completed = false;
    let mut read = String::new();
    // Read until the typed line's output is on the stream, collecting every message the agent
    // wrote along the way.
    let mut sent = false;
    while !read.contains(marker) {
        if !sent && read.ends_with(PROMPT_END) {
            channel.type_line(case, &typed).await;
            sent = true;
        }
        let message = channel
            .next_message(case)
            .await
            .unwrap_or_else(|| panic!("case {case:?}: expected the session's stream, got {read:?}"));
        if message.message_type == agent_message::HANDSHAKE
            && message.payload_type == agent_message::PAYLOAD_TYPE_HANDSHAKE_COMPLETE
        {
            completed = true;
            continue;
        }
        if message.message_type == agent_message::OUTPUT_STREAM_DATA {
            if streamed.is_empty() {
                // The handshake is COMPLETED before the session's own stream begins, and the
                // stream begins with the shell's prompt.
                assert!(
                    completed,
                    "case {case:?}: expected the handshake completed before the session's stream, \
                     got {message:?}"
                );
                assert!(
                    message
                        .payload_text()
                        .unwrap_or_default()
                        .ends_with(PROMPT_END),
                    "case {case:?}: expected the stream to open with the shell's prompt, got \
                     {message:?}"
                );
            }
            read.push_str(message.payload_text().unwrap_or_default());
            streamed.push(message);
        }
    }

    let kinds: Vec<u32> = streamed
        .iter()
        .map(|message| message.payload_type)
        .collect();
    assert!(
        kinds
            .iter()
            .all(|kind| *kind == agent_message::PAYLOAD_TYPE_OUTPUT),
        "case {case:?}: every message of the session's stream carries its output, got {kinds:?}"
    );
    assert!(
        !read.contains(&handshake_text),
        "case {case:?}: the handshake is not the session's terminal output, got {read:?}"
    );
    let sequences: Vec<i64> = streamed
        .iter()
        .map(|message| message.sequence_number)
        .collect();
    assert_eq!(
        sequences,
        (0..i64::try_from(sequences.len()).unwrap_or_default()).collect::<Vec<i64>>(),
        "case {case:?}: the stream's messages are numbered from 0 without a gap, got {sequences:?}"
    );
    assert!(
        read.contains(&typed) && read.contains(marker),
        "case {case:?}: expected the line echoed and its output on the stream, got {read:?}"
    );
}

/// RULE: a client that answers NOTHING after the agent's handshake is carried all the same — the
/// session's own stream starts and the shell's prompt is written to it — because what such a
/// client sends next is the stream itself.
#[tokio::test]
async fn a_client_that_answers_no_handshake_still_reads_the_sessions_prompt() {
    let emulator = Emulator::new();
    let case = "a session whose client answers no handshake";
    let instance = node(&emulator, case, "session-channel-silent").await;
    let (_, stream_url, token) = start_session(&emulator, case, &instance, None).await;

    let mut channel = opened(case, &stream_url, &token).await;
    let request = channel
        .next_message(case)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the agent must state its handshake"));
    assert_eq!(
        (request.message_type.as_str(), request.payload_type),
        (
            agent_message::HANDSHAKE,
            agent_message::PAYLOAD_TYPE_HANDSHAKE_REQUEST
        ),
        "case {case:?}: expected the agent's handshake request first, got {request:?}"
    );
    // Nothing is answered, and the stream is read until the prompt is on it.
    read_until_prompt(&mut channel, case).await;
}

/// RULE: every prompt a session's shell writes is the prompt of the non-root session user the
/// Session Manager shell runs as — it ends in that user's prompt character and never in the
/// superuser's — whatever the line before it did.
#[tokio::test]
async fn every_prompt_the_session_writes_is_the_session_users_and_not_the_superusers() {
    let emulator = Emulator::new();
    let case = "the prompts of a managed node's session";
    let instance = node(&emulator, case, "session-channel-prompts").await;
    let (_, stream_url, token) = start_session(&emulator, case, &instance, None).await;
    let mut channel = dial(case, &stream_url, &token)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the session's own token must open its channel"));

    // The prompt the session opens with, before anything has been typed into it.
    read_until_prompt(&mut channel, "the prompt a session opens with").await;

    /// One row: what the case is and the line typed before the prompt it reads back.
    ///
    /// The rows differ along what the line DID, which is what the prompt follows: a line that
    /// wrote output, one that wrote none at all, one the shell reported it could not run, and
    /// one that wrote on both of the shell's streams.
    type Row = (&'static str, &'static str);
    let rows: [Row; 4] = [
        ("after a line that wrote output", "echo prompt-after-output"),
        ("after a line that wrote nothing", "kept=prompt-after-nothing"),
        (
            "after a line the shell could not run",
            "prompt-after-no-such-command",
        ),
        (
            "after a line that wrote on both streams",
            "echo prompt-on-both; prompt-after-both-streams",
        ),
    ];
    for (row, typed) in rows {
        channel.type_line(row, typed).await;
        read_until_prompt(&mut channel, row).await;
    }
}

/// The schema VERSION a refusal names, read off the sentence it closed the channel with, having
/// held the close to the status code and the fixed text the service words such a refusal with.
fn refused_schema_version(case: &str, closed: &(Option<u16>, String)) -> u32 {
    let (code, reason) = closed;
    assert_eq!(
        *code,
        Some(UNSUPPORTED_DATA),
        "case {case:?}: expected the channel closed with {UNSUPPORTED_DATA}, got {closed:?}"
    );
    let stated = reason.strip_prefix(TOKEN_SCHEMA_REFUSAL).unwrap_or_else(|| {
        panic!("case {case:?}: expected the refusal to be worded {TOKEN_SCHEMA_REFUSAL:?}, got {reason:?}")
    });
    stated.parse().unwrap_or_else(|_| {
        panic!("case {case:?}: expected a schema version the channel read, got {stated:?}")
    })
}

/// A token stating the schema `version` in the leading field of its envelope, with the rest of
/// it no token any session was handed.
///
/// The field is the two bytes of the version written as hexadecimal digits
/// (`service_com_amazonaws_ssm_amazonssm::state::sessions::TOKEN_SCHEMA_FIELD_CHARS`), which is
/// what a start writes and what the channel reads back.
fn token_stating_schema(version: u16) -> String {
    format!("{version:04x}-no-session-was-handed-this")
}

/// RULE: a token presented on the channel of a session that did not mint it is refused ON the
/// channel — closed with the status code of data this endpoint does not serve and the schema
/// version THAT token states, read off the token the client presented — rather than left open. A
/// presented token stating no schema at all is closed with the code and no sentence, and a
/// session whose own token was read but which has no stream to establish is closed on without
/// that refusal.
#[tokio::test]
async fn a_token_the_session_did_not_mint_closes_the_channel_for_the_schema_it_states() {
    let emulator = Emulator::new();
    let case = "the sessions of a managed node";
    let instance = node(&emulator, case, "session-channel-foreign-tokens").await;
    let (_, first_url, first_token) = start_session(&emulator, case, &instance, None).await;
    let (_, second_url, second_token) = start_session(&emulator, case, &instance, None).await;
    let (ended_id, _, ended_token) = start_session(&emulator, case, &instance, None).await;
    terminate_session(&emulator, case, &ended_id).await;

    // The schema every token this service mints states, read off one of them rather than stated
    // here: the rows below hold the refusals of those tokens to it.
    let minted = refused_schema_version(
        "another running session's token",
        &dial_refused("another running session's token", &first_url, &second_token).await,
    );

    /// One row: what the case is, the channel dialled, the token presented on it and the schema
    /// version the refusal must name — `None` for a token that states none.
    ///
    /// The rows differ along what the presented token IS: another running session's, an ended
    /// session's, the reverse pairing of two channels, and tokens whose envelope states a schema
    /// of its own — the lowest, the highest and one in between — so what the refusal names is
    /// held to the token presented rather than to one value.
    struct Row {
        case: &'static str,
        url: String,
        token: String,
        version: Option<u32>,
    }
    let rows: [Row; 7] = [
        Row {
            case: "another running session's token",
            url: first_url.clone(),
            token: second_token.clone(),
            version: Some(minted),
        },
        Row {
            case: "the token of a session that has ended",
            url: first_url.clone(),
            token: ended_token.clone(),
            version: Some(minted),
        },
        Row {
            case: "the first session's token on the second session's channel",
            url: second_url.clone(),
            token: first_token.clone(),
            version: Some(minted),
        },
        Row {
            case: "a token stating a schema of its own",
            url: first_url.clone(),
            token: token_stating_schema(0x0203),
            version: Some(0x0203),
        },
        Row {
            case: "a token stating the lowest schema there is",
            url: first_url.clone(),
            token: token_stating_schema(0),
            version: Some(0),
        },
        Row {
            case: "a token stating the highest schema the field holds",
            url: first_url.clone(),
            token: token_stating_schema(u16::MAX),
            version: Some(u32::from(u16::MAX)),
        },
        Row {
            case: "a token stating no schema at all",
            url: first_url.clone(),
            token: "not-a-token-this-endpoint-minted".to_string(),
            version: None,
        },
    ];
    for row in &rows {
        let closed = dial_refused(row.case, &row.url, &row.token).await;
        match row.version {
            Some(version) => assert_eq!(
                refused_schema_version(row.case, &closed),
                version,
                "case {:?}: expected the refusal to name the schema the presented token states",
                row.case
            ),
            // Nothing was read, so nothing is named: the code alone says the channel does not
            // serve what was presented.
            None => assert_eq!(
                (closed.0, closed.1.as_str()),
                (Some(UNSUPPORTED_DATA), ""),
                "case {:?}: expected the code alone for a token stating no schema, got {closed:?}",
                row.case
            ),
        }
        // Presenting it again reads the same thing off it: a client that reconnects is told what
        // it was told before.
        let again = dial_refused(row.case, &row.url, &row.token).await;
        assert_eq!(
            (again.0, again.1.as_str()),
            (closed.0, closed.1.as_str()),
            "case {:?}: expected one token on one channel to be refused the same way twice",
            row.case
        );
    }

    // A session whose own token WAS read is carried; a SECOND connection presenting that same
    // token has no stream to establish and is closed on WITHOUT the token refusal, because the
    // token it presented is the one that session minted.
    let mut carried = dial(case, &first_url, &first_token)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the session's own token must open its channel"));
    read_until_prompt(&mut carried, case).await;
    let held = "the same token while the stream is already carried";
    let second = dial_refused(held, &first_url, &first_token).await;
    assert!(
        second.0 != Some(UNSUPPORTED_DATA) && !second.1.starts_with(TOKEN_SCHEMA_REFUSAL),
        "case {held:?}: a token this session DID mint is not refused for its schema, got \
         {second:?}"
    );
}

/// RULE: what the end of a CONNECTION does to the session is what ended it — a client whose data
/// channel goes away leaves the session DISCONNECTED, which the service still holds for a
/// reconnect and for an end of its own, rather than ending it.
#[tokio::test]
async fn a_client_whose_channel_goes_away_leaves_the_session_for_a_reconnect() {
    let emulator = Emulator::new();
    let case = "a session whose client went away";
    let instance = node(&emulator, case, "session-channel-disconnect").await;
    let (session_id, stream_url, token) = start_session(&emulator, case, &instance, None).await;

    let mut channel = dial(case, &stream_url, &token)
        .await
        .unwrap_or_else(|| panic!("case {case:?}: the session's own token must open its channel"));
    read_until_prompt(&mut channel, case).await;
    assert_eq!(
        session_status(&emulator, case, &session_id).await.as_deref(),
        Some(CONNECTED),
        "case {case:?}: a session whose stream is being carried is connected"
    );

    // The client GOES AWAY: its socket is dropped with nothing typed and no shell exit.
    drop(channel);

    // The session is reported disconnected rather than ended. The channel's own end of this is
    // asynchronous, so the report is polled for the state it must reach rather than read once.
    let deadline = tokio::time::Instant::now() + FRAME_DEADLINE;
    let mut reported = session_status(&emulator, case, &session_id).await;
    while reported.as_deref() != Some(DISCONNECTED) && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
        reported = session_status(&emulator, case, &session_id).await;
    }
    assert_eq!(
        reported.as_deref(),
        Some(DISCONNECTED),
        "case {case:?}: a client that went away leaves the session disconnected"
    );

    // And such a session is still the service's to end: "connections can be resumed for
    // disconnected sessions, but not terminated sessions", so the end is the one a caller asks
    // for.
    terminate_session(&emulator, case, &session_id).await;
    assert_eq!(
        session_status(&emulator, case, &session_id).await.as_deref(),
        Some(TERMINATED),
        "case {case:?}: the end of a disconnected session is the one its caller asked for"
    );
}

/// Re-establish a connection to `session_id` through this service's own front door, and answer
/// the channel that reconnect announced and the token that channel admits from then on.
async fn resume_session(emulator: &Emulator, case: &str, session_id: &str) -> (String, String) {
    let (status, body) = emulator
        .ssm(REGION, "ResumeSession", &json!({ "SessionId": session_id }))
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: ResumeSession must be served, got {status}: {body}"
    );
    let read = |member: &str| {
        body[member]
            .as_str()
            .unwrap_or_else(|| panic!("case {case:?}: ResumeSession must answer {member}: {body}"))
            .to_string()
    };
    assert_eq!(
        read("SessionId"),
        session_id,
        "case {case:?}: a reconnect is of the session it named, got {body}"
    );
    (read("StreamUrl"), read("TokenValue"))
}

/// Read this endpoint's report of `session_id` until it says `wanted`, and answer what it last
/// said. What the end of a CONNECTION does to the session is the channel's own asynchronous
/// work, so the report is polled for the state it must reach rather than read once.
async fn status_settles_on(
    emulator: &Emulator,
    case: &str,
    session_id: &str,
    wanted: &str,
) -> Option<String> {
    let deadline = tokio::time::Instant::now() + FRAME_DEADLINE;
    let mut reported = session_status(emulator, case, session_id).await;
    while reported.as_deref() != Some(wanted) && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(50)).await;
        reported = session_status(emulator, case, session_id).await;
    }
    reported
}

/// RULE: the `StreamUrl` and `TokenValue` a RECONNECT answers address the same data channel this
/// emulator serves as the start's did, and a session's channel admits the token that session was
/// LAST handed — so each reconnect carries the session's shell again on the token it minted, and
/// every token the session was handed before that one opens nothing.
#[tokio::test]
async fn a_reconnect_carries_the_session_on_the_token_it_minted_and_retires_the_one_before() {
    let emulator = Emulator::new();
    let case = "a session reconnected by its client";
    let instance = node(&emulator, case, "session-channel-resume").await;
    let (session_id, first_url, first_token) =
        start_session(&emulator, case, &instance, None).await;
    // The socket the START announced, which every session of this store is carried on: a
    // reconnect announces that same socket and that same session, never a new address.
    let announced = dialled(case, &first_url);

    // The rows differ along the CALL that handed the token out — the start, and each reconnect
    // after it. The rule is about the LAST token a session was handed, so it has to go on
    // holding past the first reconnect.
    let rounds: [&str; 3] = [
        "the token the start handed",
        "the token the first reconnect handed",
        "the token the second reconnect handed",
    ];
    let mut current = (first_url, first_token);
    let mut retired: Vec<String> = Vec::new();
    for (round, label) in rounds.iter().enumerate() {
        assert_eq!(
            dialled(label, &current.0),
            announced,
            "case {label:?}: every connection of one session is announced on the one socket this \
             endpoint opened for it"
        );
        let mut channel = dial(label, &current.0, &current.1).await.unwrap_or_else(|| {
            panic!("case {label:?}: the token this session was last handed must open its channel")
        });
        // The channel carries the shell of the node's own guest: its prompt, and a line it runs.
        read_until_prompt(&mut channel, label).await;
        let marker = format!("round-{round}-marker");
        channel.type_line(label, &format!("echo {marker}")).await;
        let read = channel.read_until(label, &marker).await;
        assert!(
            read.contains(&marker),
            "case {label:?}: expected the stream to carry {marker:?}, got {read:?}"
        );
        assert_eq!(
            session_status(&emulator, label, &session_id).await.as_deref(),
            Some(CONNECTED),
            "case {label:?}: a session whose stream is being carried is connected"
        );
        // Every token this session was handed BEFORE this one opens nothing — on the very channel
        // this one is carrying the session on.
        for (older, token) in retired.iter().enumerate() {
            let replaced = format!("{label}, with the token of round {older} it replaced");
            assert!(
                dial(&replaced, &current.0, token).await.is_none(),
                "case {replaced:?}: a token a reconnect replaced must open no stream"
            );
        }

        // The client goes away with no shell exit, which leaves the session for a reconnect.
        drop(channel);
        retired.push(current.1.clone());
        if round + 1 == rounds.len() {
            break;
        }
        assert_eq!(
            status_settles_on(&emulator, label, &session_id, DISCONNECTED)
                .await
                .as_deref(),
            Some(DISCONNECTED),
            "case {label:?}: a client that went away leaves the session for a reconnect"
        );
        let (url, token) = resume_session(&emulator, label, &session_id).await;
        assert!(
            !retired.contains(&token),
            "case {label:?}: a reconnect mints a token of its own, got one already handed out"
        );
        current = (url, token);
    }
}

/// Create the bucket `name` through Amazon S3's own front door, with `encryption` as the
/// default encryption configuration a row configures on it.
async fn bucket(emulator: &Emulator, case: &str, name: &str, encryption: Option<&str>) {
    let location = format!(
        "<CreateBucketConfiguration xmlns=\"{S3_XMLNS}\">\
         <LocationConstraint>{REGION}</LocationConstraint></CreateBucketConfiguration>"
    );
    let (status, body) = emulator
        .s3("PUT", &format!("/{name}"), &location, "application/xml")
        .await;
    assert_eq!(
        status, 200,
        "case {case:?}: CreateBucket must be served, got {status}: {body}"
    );
    if let Some(payload) = encryption {
        let (status, body) = emulator
            .s3(
                "PUT",
                &format!("/{name}?encryption"),
                payload,
                "application/xml",
            )
            .await;
        assert_eq!(
            status, 200,
            "case {case:?}: PutBucketEncryption must be served, got {status}: {body}"
        );
    }
}

/// The Session document a row runs: a `Standard_Stream` preferences document whose `inputs`
/// name the bucket a session's log goes to, and the key prefix when the row states one.
fn preferences_document(bucket: Option<&str>, prefix: Option<&str>) -> String {
    let mut inputs = json!({ "s3EncryptionEnabled": true });
    if let Some(bucket) = bucket {
        inputs["s3BucketName"] = json!(bucket);
    }
    if let Some(prefix) = prefix {
        inputs["s3KeyPrefix"] = json!(prefix);
    }
    json!({
        "schemaVersion": "1.0",
        "description": "Session Manager preferences",
        "sessionType": "Standard_Stream",
        "inputs": inputs,
    })
    .to_string()
}

/// RULE: when a session ENDS, its log — what the client read on the stream — is written to the
/// bucket the session's own Session document names, at the session's id under the key prefix
/// that document states, and under the DESTINATION BUCKET's default encryption configuration.
/// A document that names no bucket leaves no log.
#[tokio::test]
async fn a_session_log_is_written_under_the_destination_buckets_default_encryption() {
    let emulator = Emulator::new();
    let case = "the logged sessions of a managed node";
    let instance = node(&emulator, case, "session-channel-logs").await;

    // The destination buckets: one that was never configured, so it stands on the SSE-S3 base
    // default, and one a row configures explicitly.
    bucket(&emulator, case, "session-logs-default", None).await;
    bucket(
        &emulator,
        case,
        "session-logs-configured",
        Some(
            &format!(
                "<ServerSideEncryptionConfiguration xmlns=\"{S3_XMLNS}\"><Rule>\
                 <ApplyServerSideEncryptionByDefault><SSEAlgorithm>{SSE_S3}</SSEAlgorithm>\
                 </ApplyServerSideEncryptionByDefault><BucketKeyEnabled>false</BucketKeyEnabled>\
                 </Rule></ServerSideEncryptionConfiguration>"
            ),
        ),
    )
    .await;

    /// One row: what the case is, the document it creates and whether the start NAMES it, the
    /// bucket its `inputs` name, the key prefix it states, and the bucket and key prefix the log
    /// must then stand under.
    struct Row {
        case: &'static str,
        document: &'static str,
        /// Whether the start names that document. A row that does not relies on the account's
        /// own preferences document, which is what a session that names none runs under.
        named: bool,
        bucket: Option<&'static str>,
        prefix: Option<&'static str>,
        logged: Option<(&'static str, &'static str)>,
    }
    let rows: [Row; 5] = [
        Row {
            case: "a bucket that was never configured, with no prefix",
            document: "SSM-SessionLogsDefault",
            named: true,
            bucket: Some("session-logs-default"),
            prefix: None,
            logged: Some(("session-logs-default", "")),
        },
        Row {
            case: "a configured bucket, under a stated prefix",
            document: "SSM-SessionLogsConfigured",
            named: true,
            bucket: Some("session-logs-configured"),
            prefix: Some("sessions"),
            logged: Some(("session-logs-configured", "sessions/")),
        },
        Row {
            case: "a prefix written with the separator, which a key carries as stated",
            document: "SSM-SessionLogsPrefixed",
            named: true,
            bucket: Some("session-logs-default"),
            prefix: Some("deep/nested/"),
            logged: Some(("session-logs-default", "deep/nested//")),
        },
        Row {
            case: "a document naming no bucket",
            document: "SSM-SessionLogsUnset",
            named: true,
            bucket: None,
            prefix: None,
            logged: None,
        },
        Row {
            // "SSM-SessionManagerRunShell" is the document Session Manager keeps an account's
            // session preferences in, and a start that names no document runs under them.
            case: "a session naming no document, under the account's own preferences",
            document: "SSM-SessionManagerRunShell",
            named: false,
            bucket: Some("session-logs-configured"),
            prefix: Some("account"),
            logged: Some(("session-logs-configured", "account/")),
        },
    ];

    for row in rows {
        let content = preferences_document(row.bucket, row.prefix);
        let (status, body) = emulator
            .ssm(
                REGION,
                "CreateDocument",
                &json!({
                    "Name": row.document,
                    "DocumentType": "Session",
                    "Content": content,
                }),
            )
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: CreateDocument must be served, got {status}: {body}",
            row.case
        );
        let named = row.named.then_some(row.document);
        let (session_id, stream_url, token) =
            start_session(&emulator, row.case, &instance, named).await;

        let mut channel = dial(row.case, &stream_url, &token)
            .await
            .unwrap_or_else(|| panic!("case {:?}: the session's channel must open", row.case));
        read_until_prompt(&mut channel, row.case).await;
        let typed = format!("echo logged-{}", row.document);
        channel.type_line(row.case, &typed).await;
        let read = channel
            .read_until(row.case, &format!("logged-{}", row.document))
            .await;
        // The session's log is what its client READ on the stream, so the bytes asserted below
        // are the bytes this client was handed.
        terminate_session(&emulator, row.case, &session_id).await;

        let Some((bucket_name, prefix)) = row.logged else {
            // A document naming no bucket states nowhere to put a log, so no object of this
            // session stands in either bucket.
            for held in ["session-logs-default", "session-logs-configured"] {
                let (status, _) = emulator
                    .s3_head_headers(&format!("/{held}/{session_id}.log"), &[SSE_HEADER])
                    .await;
                assert_eq!(
                    status, 404,
                    "case {:?}: expected no log object in {held}, got HTTP {status}",
                    row.case
                );
            }
            continue;
        };
        let key = format!("{prefix}{session_id}.log");
        let path = format!("/{bucket_name}/{key}");
        let (status, headers) = emulator
            .s3_head_headers(&path, &[SSE_HEADER, SSE_KMS_KEY_HEADER])
            .await;
        assert_eq!(
            status, 200,
            "case {:?}: expected the session's log at {path}, got HTTP {status}",
            row.case
        );
        // The ENCRYPTION the object reports is the destination bucket's own default, read off
        // that bucket rather than stated here — so a log written under anything else fails
        // whatever either bucket is configured with.
        let (_, configured) = emulator
            .s3(
                "GET",
                &format!("/{bucket_name}?encryption"),
                "",
                "application/xml",
            )
            .await;
        let stated = configured
            .split("<SSEAlgorithm>")
            .nth(1)
            .and_then(|rest| rest.split("</SSEAlgorithm>").next())
            .unwrap_or_else(|| {
                panic!(
                    "case {:?}: the destination bucket must report a default algorithm, got \
                     {configured}",
                    row.case
                )
            });
        assert_eq!(
            headers.first().cloned().flatten().as_deref(),
            Some(stated),
            "case {:?}: expected the log to carry the bucket's own default encryption {stated:?}",
            row.case
        );
        assert_eq!(
            headers.get(1).cloned().flatten(),
            None,
            "case {:?}: a bucket default that names no key leaves the object naming none",
            row.case
        );
        // And the object's BYTES are the session's stream: what the client read is what the log
        // holds.
        let (status, stored) = emulator.s3("GET", &path, "", "application/xml").await;
        assert_eq!(
            status, 200,
            "case {:?}: the stored log must be readable, got HTTP {status}: {stored}",
            row.case
        );
        assert!(
            stored.contains(&typed) && stored.contains(&format!("logged-{}", row.document)),
            "case {:?}: expected the log to hold the stream the client read ({read:?}), got \
             {stored:?}",
            row.case
        );
    }
}
