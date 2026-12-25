// SPDX-License-Identifier: CC0-1.0

//! The SESSION a client has on a Memcached node's socket: the Memcached text protocol
//! itself.
//!
//! One of these runs per accepted connection. It reads commands off the connection, answers
//! them out of the items THIS node holds ([`super::memcached_items`]), and answers the
//! auto-discovery command ElastiCache's own clients dial a Memcached cluster's configuration
//! endpoint for (`config get cluster`) out of the cluster's node list in the control plane's
//! state. The core owns the socket, the TLS, the idle timeout and the connection caps; this
//! owns only the protocol.
//!
//! Every fact a command is judged by — the engine version the node reports, how much it may
//! hold, which nodes the cluster has — is read from the STORE on each command rather than
//! captured when the connection was accepted, so a cluster that has since grown, shrunk or
//! been deleted is what the next command is answered against.
//!
//! The protocol is the plain text one every Memcached client speaks: a command line
//! terminated by `\r\n`, a storage command's data block after it, and a reply of the fixed
//! words the protocol states (`STORED`, `NOT_STORED`, `EXISTS`, `NOT_FOUND`, `DELETED`,
//! `TOUCHED`, `END`, `ERROR`, `CLIENT_ERROR <reason>`, `SERVER_ERROR <reason>`). It is
//! hand-written because it IS this cache engine's own wire and no maintained crate serves
//! the server side of it.
//!
//! # Bounds
//!
//! * one command line is at most [`MAX_LINE_BYTES`], and a connection that sends more
//!   without a line terminator is answered an error and closed;
//! * one read off the connection is at most [`READ_CHUNK`] bytes;
//! * a data block is swallowed only up to [`MAX_SWALLOW_BYTES`]; a client announcing more
//!   than that is answered that the item is too large and the connection is closed, so no
//!   client can make this process buffer an unbounded block;
//! * what the node may hold is bounded by the cluster's own parameters
//!   ([`super::memcached_items::ItemLimits`]);
//! * the connection's idle timeout, its lifetime and the cap on how many may be open are the
//!   CORE's, which owns the socket.

use ::std::future::Future;
use ::std::pin::Pin;
use ::std::sync::{Arc, Mutex, PoisonError};
use ::std::time::{Duration, SystemTime};

use ::emulator_server::{ListenerConn, NativeHandler};
use ::tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::memcached_items::{
    expiry_at, Arithmetic, ItemLimits, MemcachedItems, StorageOp, Stored,
};
use super::node_admission::NodeGate;
use super::CacheIdentity;

/// How many bytes one read off a connection takes at most.
const READ_CHUNK: usize = 16 * 1024;

/// How long one command line may be. The protocol's own limit is far smaller than this; what
/// matters is that a client cannot make this process buffer an unbounded line, and that a
/// `get` naming many keys still fits.
const MAX_LINE_BYTES: usize = 16 * 1024;

/// The largest data block this node reads off a connection at all, whatever a storage command
/// announces: a client that announces more is answered that the item is too large and the
/// connection is closed, rather than this process buffering a block nobody could store.
const MAX_SWALLOW_BYTES: usize = 2 * 1024 * 1024;

/// The most bytes ONE reply may carry, which is what keeps a bounded command from producing an
/// unbounded answer.
///
/// A `get` names a LIST of keys and a key may be repeated, so the size of its answer is the
/// product of how many keys the line holds and how large an item is — neither the line's own
/// cap nor the item ceiling bounds it alone. One reply may carry at most what one whole cache
/// may hold ([`super::keyspace::MAX_REPLY_BYTES`], the same ceiling the RESP wire holds a reply
/// to): everything a node really holds can be answered, and a line asking for more than that is
/// answered `SERVER_ERROR` instead of a buffer this process would have to build.
const MAX_REPLY_BYTES: usize = super::keyspace::MAX_REPLY_BYTES;

/// The longest key the protocol allows: "the length limit of a key is set at 250 characters".
const MAX_KEY_BYTES: usize = 250;

/// The items one node holds, shared by every session on that node's socket — as a Memcached
/// node's own store is shared by every client of it.
pub type SharedItems = Arc<Mutex<MemcachedItems>>;

/// Lock a node's items, recovering from a poisoned lock the way the rest of this data plane
/// does: one session that panicked must not wedge the node for every later client.
pub fn lock_items(items: &SharedItems) -> ::std::sync::MutexGuard<'_, MemcachedItems> {
    items.lock().unwrap_or_else(PoisonError::into_inner)
}

/// One node of a Memcached cluster, as `config get cluster` reports it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemcachedNode {
    /// The hostname the node answers at — the name the account's VPC resolves for it, and the
    /// address it is published at for a cluster in no VPC of the account.
    pub host: String,
    /// The address the node is published at, which is where a client reaches it.
    pub address: String,
    /// The port the node's engine accepts connections on.
    pub port: i32,
}

/// The cluster a Memcached node belongs to, as it is NOW: the facts every command on that
/// node's socket is judged by.
#[derive(Debug, Clone, Default)]
pub struct MemcachedFacts {
    /// Whether the cluster this socket serves a node of still exists.
    pub exists: bool,
    /// The release the cluster runs, which `version` reports.
    pub engine_version: String,
    /// What this node may hold, from the cluster's own parameter group.
    pub limits: Option<ItemLimits>,
    /// Every node of the cluster, in the cluster's own node order, which is what
    /// `config get cluster` lists.
    pub nodes: Vec<MemcachedNode>,
    /// The version of the cluster's node list, which an auto-discovery client compares
    /// against the one it last read to see whether the membership has changed.
    pub config_version: u64,
}

impl MemcachedFacts {
    /// What this node may hold: the cluster's own parameters, or — for a cluster whose
    /// parameters cannot be read at all — nothing, which is what makes a storage command
    /// refuse rather than guess a ceiling.
    fn limits(&self) -> ItemLimits {
        self.limits.unwrap_or(ItemLimits {
            max_item_bytes: 0,
            max_bytes: 0,
        })
    }
}

/// What every session on ONE Memcached node's socket is served from.
#[derive(Clone)]
pub struct MemcachedSocket {
    /// The store, so each command is judged against the cluster as it is NOW.
    pub state:
        ::engine::ServiceState<crate::state::ComAmazonawsElasticacheAmazonelasticachev9State>,
    /// Which node this socket serves.
    pub identity: CacheIdentity,
    /// That node's items.
    pub items: SharedItems,
    /// The gate the cache's own VPC security groups are, read on every connection
    /// ([`super::node_admission`]).
    pub gate: NodeGate,
}

impl MemcachedSocket {
    /// The cluster this node belongs to, as it is now.
    pub fn facts(&self) -> MemcachedFacts {
        super::memcached_facts(&self.state.lock(), &self.identity)
    }
}

/// The Memcached server one node's socket answers with.
pub struct MemcachedWire {
    socket: MemcachedSocket,
}

impl MemcachedWire {
    pub fn new(socket: MemcachedSocket) -> Self {
        Self { socket }
    }
}

impl NativeHandler for MemcachedWire {
    fn serve(&self, conn: ListenerConn) -> Pin<Box<dyn Future<Output = ()> + Send>> {
        let socket = self.socket.clone();
        Box::pin(async move {
            // A connection the cache's security groups do not admit never reaches the engine:
            // it is DROPPED — closed with nothing written and no command read — exactly as the
            // RESP server drops one ([`super::resp_wire`]).
            if !socket
                .gate
                .admits(::service_common::dialable_data_planes::connected_from())
            {
                drop(conn);
                return;
            }
            Session { socket }.run(conn).await;
        })
    }
}

/// WHAT a command line leads to.
enum Answer {
    /// Bytes to write back — empty for a command the client asked no reply to.
    Reply(Vec<u8>),
    /// A storage command whose data block has still to be read.
    Data(PendingData),
    /// Bytes to write back, after which the session ends.
    Leave(Vec<u8>),
}

/// A data block a storage command announced, and what to do once it has been read.
struct PendingData {
    /// How many bytes the client said the block carries.
    bytes: usize,
    /// The write to carry out with it, or `None` for a block that is read and discarded —
    /// which is what an item too large for the cache leaves behind.
    write: Option<PendingWrite>,
    /// What to answer once the block has been read, for a block that is discarded.
    refusal: Vec<u8>,
}

/// The write a storage command makes once its data block has arrived.
struct PendingWrite {
    op: StorageOp,
    key: Vec<u8>,
    flags: u32,
    exptime: i64,
    cas: u64,
    noreply: bool,
}

/// One client's session on a Memcached node's socket.
struct Session {
    socket: MemcachedSocket,
}

impl Session {
    /// Read commands off `conn` and answer them until the client leaves, the command stream
    /// stops making sense, or the core severs the connection.
    async fn run(&mut self, mut conn: ListenerConn) {
        let mut buffered: Vec<u8> = Vec::new();
        let mut chunk = vec![0u8; READ_CHUNK];
        let mut pending: Option<PendingData> = None;
        loop {
            // Everything already buffered, before another read: a client may pipeline.
            loop {
                if let Some(wanted) = pending.as_ref().map(|data| data.bytes) {
                    if buffered.len() < wanted.saturating_add(2) {
                        break;
                    }
                    let block = buffered[..wanted].to_vec();
                    let terminated = &buffered[wanted..wanted.saturating_add(2)] == b"\r\n";
                    buffered.drain(..wanted.saturating_add(2));
                    let data = pending.take().unwrap_or(PendingData {
                        bytes: 0,
                        write: None,
                        refusal: Vec::new(),
                    });
                    let reply = self.stored(data, block, terminated);
                    if !reply.is_empty() && conn.write_all(&reply).await.is_err() {
                        return;
                    }
                    continue;
                }
                let Some(end) = line_end(&buffered) else {
                    if buffered.len() > MAX_LINE_BYTES {
                        let _ = conn
                            .write_all(client_error("bad command line format").as_slice())
                            .await;
                        let _ = conn.flush().await;
                        return;
                    }
                    break;
                };
                let line = buffered[..end].to_vec();
                // The terminator itself: `\r\n`, and a bare `\n` for a client that sent one.
                let consumed = match buffered.get(end) {
                    Some(b'\r') => end.saturating_add(2),
                    _ => end.saturating_add(1),
                };
                buffered.drain(..consumed.min(buffered.len()));
                match self.answer(&line) {
                    Answer::Reply(reply) => {
                        if !reply.is_empty() && conn.write_all(&reply).await.is_err() {
                            return;
                        }
                    }
                    Answer::Data(data) => pending = Some(data),
                    Answer::Leave(reply) => {
                        if !reply.is_empty() {
                            let _ = conn.write_all(&reply).await;
                        }
                        let _ = conn.flush().await;
                        return;
                    }
                }
            }
            if conn.flush().await.is_err() {
                return;
            }
            match conn.read(&mut chunk).await {
                Ok(0) | Err(_) => return,
                Ok(read) => buffered.extend_from_slice(&chunk[..read]),
            }
        }
    }

    /// The answer one command line gets.
    fn answer(&mut self, line: &[u8]) -> Answer {
        let parts: Vec<&[u8]> = line
            .split(|byte| *byte == b' ')
            .filter(|part| !part.is_empty())
            .collect();
        let Some(name) = parts.first() else {
            return Answer::Reply(ERROR.to_vec());
        };
        let name = String::from_utf8_lossy(name).to_ascii_lowercase();
        let arguments = &parts[1..];
        let facts = self.socket.facts();
        if !facts.exists {
            // The cluster this socket served a node of is gone; the port goes with it, and a
            // command that arrives in between is told so rather than answered out of a store
            // nothing owns.
            return Answer::Leave(server_error("this cache is no longer available"));
        }
        match name.as_str() {
            "get" => self.retrieve(arguments, false),
            "gets" => self.retrieve(arguments, true),
            "set" => self.storage(StorageOp::Set, arguments, &facts),
            "add" => self.storage(StorageOp::Add, arguments, &facts),
            "replace" => self.storage(StorageOp::Replace, arguments, &facts),
            "append" => self.storage(StorageOp::Append, arguments, &facts),
            "prepend" => self.storage(StorageOp::Prepend, arguments, &facts),
            "cas" => self.storage(StorageOp::Cas, arguments, &facts),
            "delete" => self.delete(arguments),
            "incr" => self.arithmetic(arguments, true, &facts),
            "decr" => self.arithmetic(arguments, false, &facts),
            "touch" => self.touch(arguments),
            "flush_all" => self.flush_all(arguments),
            "stats" => Answer::Reply(self.stats(arguments, &facts)),
            "version" => Answer::Reply(
                format!("VERSION {}\r\n", facts.engine_version).into_bytes(),
            ),
            // "Change the verbosity output of debug messages": nothing of this node's output
            // is a debug log a client reads, so the level is accepted and nothing changes.
            "verbosity" => Answer::Reply(answered(OK, noreply(arguments))),
            "config" => Answer::Reply(configured(arguments, &facts)),
            "quit" => Answer::Leave(Vec::new()),
            _unknown_to_this_engine => Answer::Reply(ERROR.to_vec()),
        }
    }

    /// `get` / `gets`: every item the client named that this node holds, then `END`.
    ///
    /// The answer is held to [`MAX_REPLY_BYTES`]: a line naming more than that is answered
    /// `SERVER_ERROR` rather than built, because a client may repeat a key and so ask for a
    /// multiple of what the node holds.
    fn retrieve(&mut self, keys: &[&[u8]], with_cas: bool) -> Answer {
        if keys.is_empty() || keys.iter().any(|key| !is_a_key(key)) {
            return Answer::Reply(client_error("bad command line format"));
        }
        let now = SystemTime::now();
        let mut reply: Vec<u8> = Vec::new();
        let mut items = lock_items(&self.socket.items);
        for key in keys {
            let Some(item) = items.get(key, now) else {
                continue;
            };
            let header = match with_cas {
                true => format!(
                    "VALUE {} {} {} {}\r\n",
                    String::from_utf8_lossy(key),
                    item.flags,
                    item.value.len(),
                    item.cas
                ),
                false => format!(
                    "VALUE {} {} {}\r\n",
                    String::from_utf8_lossy(key),
                    item.flags,
                    item.value.len()
                ),
            };
            let carried = header
                .len()
                .saturating_add(item.value.len())
                .saturating_add(END.len().saturating_add(2));
            if reply.len().saturating_add(carried) > MAX_REPLY_BYTES {
                return Answer::Reply(server_error(REPLY_TOO_LARGE));
            }
            reply.extend_from_slice(header.as_bytes());
            reply.extend_from_slice(&item.value);
            reply.extend_from_slice(b"\r\n");
        }
        reply.extend_from_slice(END);
        Answer::Reply(reply)
    }

    /// A storage command: its line is read here, and the write waits for the data block the
    /// line announced.
    fn storage(&mut self, op: StorageOp, arguments: &[&[u8]], facts: &MemcachedFacts) -> Answer {
        let noreply = noreply(arguments);
        let named: Vec<&[u8]> = arguments
            .iter()
            .copied()
            .filter(|part| part != &NOREPLY)
            .collect();
        let wanted = match op {
            // `cas` carries the identity the client read, after the byte count.
            StorageOp::Cas => 5,
            _ => 4,
        };
        if named.len() != wanted || !is_a_key(named[0]) {
            return Answer::Reply(client_error("bad command line format"));
        }
        let (Some(flags), Some(exptime), Some(bytes)) = (
            number::<u32>(named[1]),
            number::<i64>(named[2]),
            number::<usize>(named[3]),
        ) else {
            return Answer::Reply(client_error("bad command line format"));
        };
        let cas = match op {
            StorageOp::Cas => match number::<u64>(named[4]) {
                Some(cas) => cas,
                None => return Answer::Reply(client_error("bad command line format")),
            },
            _ => 0,
        };
        // An item larger than this cache may hold is refused and its block is read and
        // discarded, which is what leaves the connection usable for the next command. A block
        // larger than this process will buffer at all ends the session instead.
        if bytes > facts.limits().max_item_bytes {
            if bytes > MAX_SWALLOW_BYTES {
                return Answer::Leave(server_error(TOO_LARGE));
            }
            return Answer::Data(PendingData {
                bytes,
                write: None,
                refusal: answered(&server_error(TOO_LARGE), noreply),
            });
        }
        Answer::Data(PendingData {
            bytes,
            write: Some(PendingWrite {
                op,
                key: named[0].to_vec(),
                flags,
                exptime,
                cas,
                noreply,
            }),
            refusal: Vec::new(),
        })
    }

    /// The write a storage command's data block completes, once that block has arrived.
    ///
    /// `terminated` is whether the block was followed by the `\r\n` the protocol requires; a
    /// block that was not is a client that miscounted its own bytes, which is what
    /// `CLIENT_ERROR bad data chunk` says.
    fn stored(&mut self, data: PendingData, block: Vec<u8>, terminated: bool) -> Vec<u8> {
        let Some(write) = data.write else {
            return data.refusal;
        };
        if !terminated {
            return client_error("bad data chunk");
        }
        let now = SystemTime::now();
        let facts = self.socket.facts();
        let answer = lock_items(&self.socket.items).store(
            super::memcached_items::Write {
                op: write.op,
                key: &write.key,
                value: block,
                flags: write.flags,
                expires_at: expiry_at(write.exptime, now),
                cas: write.cas,
            },
            facts.limits(),
            now,
        );
        let reply = match answer {
            Stored::Stored => STORED.to_vec(),
            Stored::NotStored => NOT_STORED.to_vec(),
            Stored::Exists => EXISTS.to_vec(),
            Stored::NotFound => NOT_FOUND.to_vec(),
            Stored::TooLarge => server_error(TOO_LARGE),
            Stored::OutOfMemory => server_error("out of memory storing object"),
        };
        answered(&reply, write.noreply)
    }

    /// `delete <key>`: the item, if this node holds one.
    fn delete(&mut self, arguments: &[&[u8]]) -> Answer {
        let noreply = noreply(arguments);
        let named: Vec<&[u8]> = arguments
            .iter()
            .copied()
            .filter(|part| part != &NOREPLY)
            .collect();
        if named.len() != 1 || !is_a_key(named[0]) {
            return Answer::Reply(client_error("bad command line format"));
        }
        let deleted = lock_items(&self.socket.items).delete(named[0], SystemTime::now());
        let reply = match deleted {
            true => DELETED,
            false => NOT_FOUND,
        };
        Answer::Reply(answered(reply, noreply))
    }

    /// `incr` / `decr`: the item read as a decimal number and changed by the delta.
    fn arithmetic(
        &mut self,
        arguments: &[&[u8]],
        increment: bool,
        facts: &MemcachedFacts,
    ) -> Answer {
        let noreply = noreply(arguments);
        let named: Vec<&[u8]> = arguments
            .iter()
            .copied()
            .filter(|part| part != &NOREPLY)
            .collect();
        if named.len() != 2 || !is_a_key(named[0]) {
            return Answer::Reply(client_error("bad command line format"));
        }
        let Some(delta) = number::<u64>(named[1]) else {
            return Answer::Reply(client_error(
                "invalid numeric delta argument",
            ));
        };
        let answer = lock_items(&self.socket.items).arithmetic(
            named[0],
            delta,
            increment,
            facts.limits(),
            SystemTime::now(),
        );
        let reply = match answer {
            Arithmetic::Value(value) => format!("{value}\r\n").into_bytes(),
            Arithmetic::NotFound => NOT_FOUND.to_vec(),
            Arithmetic::NonNumeric => {
                client_error("cannot increment or decrement non-numeric value")
            }
        };
        Answer::Reply(answered(&reply, noreply))
    }

    /// `touch <key> <exptime>`: a new expiry for an item already held.
    fn touch(&mut self, arguments: &[&[u8]]) -> Answer {
        let noreply = noreply(arguments);
        let named: Vec<&[u8]> = arguments
            .iter()
            .copied()
            .filter(|part| part != &NOREPLY)
            .collect();
        if named.len() != 2 || !is_a_key(named[0]) {
            return Answer::Reply(client_error("bad command line format"));
        }
        let Some(exptime) = number::<i64>(named[1]) else {
            return Answer::Reply(client_error("bad command line format"));
        };
        let now = SystemTime::now();
        let touched = lock_items(&self.socket.items).touch(named[0], expiry_at(exptime, now), now);
        let reply = match touched {
            true => TOUCHED,
            false => NOT_FOUND,
        };
        Answer::Reply(answered(reply, noreply))
    }

    /// `flush_all [delay]`: every item this node holds, invalidated now or at the delay the
    /// client named.
    fn flush_all(&mut self, arguments: &[&[u8]]) -> Answer {
        let noreply = noreply(arguments);
        let named: Vec<&[u8]> = arguments
            .iter()
            .copied()
            .filter(|part| part != &NOREPLY)
            .collect();
        let delay = match named.first() {
            None => 0,
            Some(delay) => match number::<u64>(delay) {
                Some(delay) => delay,
                None => return Answer::Reply(client_error("bad command line format")),
            },
        };
        let now = SystemTime::now();
        // A delay no clock of this machine can reach is a flush that would never fall due,
        // which is no flush at all: the line is refused rather than carried out with an
        // instant this process cannot compute.
        let Some(due) = now.checked_add(Duration::from_secs(delay)) else {
            return Answer::Reply(client_error("bad command line format"));
        };
        lock_items(&self.socket.items).flush_all(due, now);
        Answer::Reply(answered(OK, noreply))
    }

    /// `stats`: the counters this node kept, as `STAT <name> <value>` lines.
    ///
    /// A `stats` naming a SECTION is answered `ERROR`: this node keeps no slab, item or
    /// setting breakdown to report one out of, and an empty section would claim it holds
    /// nothing rather than that the section is not served.
    fn stats(&mut self, arguments: &[&[u8]], facts: &MemcachedFacts) -> Vec<u8> {
        if !arguments.is_empty() {
            return ERROR.to_vec();
        }
        let mut reply = format!("STAT version {}\r\n", facts.engine_version);
        let limits = facts.limits();
        reply.push_str(&format!("STAT limit_maxbytes {}\r\n", limits.max_bytes));
        for (name, value) in lock_items(&self.socket.items).stats() {
            reply.push_str(&format!("STAT {name} {value}\r\n"));
        }
        let mut reply = reply.into_bytes();
        reply.extend_from_slice(END);
        reply
    }
}

/// `config get cluster`: the auto-discovery answer an ElastiCache client dials a Memcached
/// cluster's configuration endpoint for — the version of the node list, then every node as
/// `<host>|<address>|<port>`.
///
/// Any other `config` is answered `ERROR`: `cluster` is the one configuration ElastiCache
/// serves here, and this node has nothing else to report under that command.
fn configured(arguments: &[&[u8]], facts: &MemcachedFacts) -> Vec<u8> {
    let asked: Vec<String> = arguments
        .iter()
        .map(|part| String::from_utf8_lossy(part).to_ascii_lowercase())
        .collect();
    let asked: Vec<&str> = asked.iter().map(String::as_str).collect();
    if asked != ["get", "cluster"] {
        return ERROR.to_vec();
    }
    let nodes: Vec<String> = facts
        .nodes
        .iter()
        .map(|node| format!("{}|{}|{}", node.host, node.address, node.port))
        .collect();
    // The payload is the version line and the node line, each terminated by a single `\n`,
    // and the block carries the byte count of exactly that.
    let payload = format!("{}\n{}\n", facts.config_version, nodes.join(" "));
    let mut reply = format!("CONFIG cluster 0 {}\r\n{payload}\r\n", payload.len()).into_bytes();
    reply.extend_from_slice(END);
    reply
}

/// The reply to a command, or nothing at all for one the client asked no reply to
/// ("`noreply` … instructs the server to not send the reply").
fn answered(reply: &[u8], noreply: bool) -> Vec<u8> {
    match noreply {
        true => Vec::new(),
        false => reply.to_vec(),
    }
}

/// Whether the client asked for no reply, which is the last word of the command line.
fn noreply(arguments: &[&[u8]]) -> bool {
    arguments.last().is_some_and(|last| last == &NOREPLY)
}

/// Whether `key` is a key this engine takes: at most [`MAX_KEY_BYTES`] bytes, and no space or
/// control character, which the protocol's own framing forbids.
fn is_a_key(key: &[u8]) -> bool {
    !key.is_empty()
        && key.len() <= MAX_KEY_BYTES
        && !key
            .iter()
            .any(|byte| *byte <= b' ' || *byte == 0x7f)
}

/// The number `text` spells, or `None` where it spells none.
fn number<T: ::std::str::FromStr>(text: &[u8]) -> Option<T> {
    ::std::str::from_utf8(text).ok()?.parse().ok()
}

/// Where the first line of `buffered` ends — the index of its `\r\n`, or of the bare `\n` a
/// client that sent one terminated it with.
fn line_end(buffered: &[u8]) -> Option<usize> {
    let at = buffered.iter().position(|byte| *byte == b'\n')?;
    Some(match at > 0 && buffered[at.saturating_sub(1)] == b'\r' {
        true => at.saturating_sub(1),
        false => at,
    })
}

/// "CLIENT_ERROR <error>": the client sent something the protocol does not allow.
fn client_error(error: &str) -> Vec<u8> {
    format!("CLIENT_ERROR {error}\r\n").into_bytes()
}

/// "SERVER_ERROR <error>": the server could not carry the command out.
fn server_error(error: &str) -> Vec<u8> {
    format!("SERVER_ERROR {error}\r\n").into_bytes()
}

/// What a storage command of an item past the cache's `max_item_size` is refused with.
const TOO_LARGE: &str = "object too large for cache";

/// What a retrieval asking for more than one reply may carry is refused with; see
/// [`MAX_REPLY_BYTES`].
const REPLY_TOO_LARGE: &str = "output line too long";

/// The word that ends a command line a client wants no reply to.
const NOREPLY: &[u8] = b"noreply";

/// The protocol's fixed replies.
const ERROR: &[u8] = b"ERROR\r\n";
const OK: &[u8] = b"OK\r\n";
const END: &[u8] = b"END\r\n";
const STORED: &[u8] = b"STORED\r\n";
const NOT_STORED: &[u8] = b"NOT_STORED\r\n";
const EXISTS: &[u8] = b"EXISTS\r\n";
const NOT_FOUND: &[u8] = b"NOT_FOUND\r\n";
const DELETED: &[u8] = b"DELETED\r\n";
const TOUCHED: &[u8] = b"TOUCHED\r\n";

#[cfg(test)]
mod tests {
    use super::*;

    /// RULE: `config get cluster` answers the version of the cluster's node list and every
    /// node as `<host>|<address>|<port>`, in a block whose byte count is the payload's own —
    /// which is what an auto-discovery client reads the node list out of.
    #[test]
    fn the_auto_discovery_answer_lists_every_node_of_the_cluster() {
        // The rows span what the answer generalises over: how many nodes the cluster holds.
        let rows: &[(&str, usize)] = &[
            ("a single-node cluster", 1),
            ("a two-node cluster", 2),
            ("a six-node cluster", 6),
        ];
        for (case, count) in rows {
            let nodes: Vec<MemcachedNode> = (1..=*count)
                .map(|ordinal| MemcachedNode {
                    host: format!("mem.abcdef.{ordinal:04}.usw2.cache.test"),
                    address: format!("127.0.{ordinal}.7"),
                    port: 11211,
                })
                .collect();
            let facts = MemcachedFacts {
                exists: true,
                engine_version: "1.6.22".to_string(),
                limits: None,
                nodes: nodes.clone(),
                config_version: 3,
            };
            let reply = String::from_utf8(configured(&[b"get", b"cluster"], &facts))
                .expect("the answer is text");
            let (header, rest) = reply
                .split_once("\r\n")
                .unwrap_or_else(|| panic!("case {case:?}: expected a header line, got {reply:?}"));
            let payload = rest
                .strip_suffix("\r\nEND\r\n")
                .unwrap_or_else(|| panic!("case {case:?}: expected END after the block, got {rest:?}"));
            assert_eq!(
                header,
                format!("CONFIG cluster 0 {}", payload.len()),
                "case {case:?}: the header carries the payload's own byte count, got \
                 {header:?} for a payload of {} bytes",
                payload.len()
            );
            let expected = format!(
                "3\n{}\n",
                nodes
                    .iter()
                    .map(|node| format!("{}|{}|{}", node.host, node.address, node.port))
                    .collect::<Vec<String>>()
                    .join(" ")
            );
            assert_eq!(
                payload, expected,
                "case {case:?}: expected the version and every node, got {payload:?}"
            );
        }

        // Any other configuration is not one this node serves.
        let facts = MemcachedFacts {
            exists: true,
            ..MemcachedFacts::default()
        };
        assert_eq!(
            configured(&[b"get", b"slabs"], &facts),
            ERROR.to_vec(),
            "case \"a configuration this node does not serve\": expected ERROR"
        );
    }

    /// RULE: a key is at most 250 bytes and carries no space or control character, which is
    /// what the protocol's own framing allows.
    #[test]
    fn a_key_is_bounded_and_carries_no_delimiter() {
        let long = vec![b'k'; MAX_KEY_BYTES];
        let too_long = vec![b'k'; MAX_KEY_BYTES + 1];
        let rows: &[(&str, &[u8], bool)] = &[
            ("an ordinary key", b"orders:17", true),
            ("the longest key allowed", long.as_slice(), true),
            ("one byte past it", too_long.as_slice(), false),
            ("an empty key", b"", false),
            ("a key carrying a space", b"two words", false),
            ("a key carrying a newline", b"line\nbreak", false),
        ];
        for (case, key, expected) in rows {
            let answered = is_a_key(key);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected the key to be taken {expected}, got {answered}"
            );
        }
    }

    /// RULE: a command line ends at its terminator, whichever of the two a client sent.
    #[test]
    fn a_command_line_ends_at_its_terminator() {
        let rows: &[(&str, &[u8], Option<usize>)] = &[
            ("a line terminated as the protocol states", b"version\r\n", Some(7)),
            ("a bare newline", b"version\n", Some(7)),
            ("nothing terminated yet", b"versio", None),
        ];
        for (case, buffered, expected) in rows {
            let answered = line_end(buffered);
            assert_eq!(
                answered, *expected,
                "case {case:?}: expected {expected:?}, got {answered:?}"
            );
        }
    }
}
