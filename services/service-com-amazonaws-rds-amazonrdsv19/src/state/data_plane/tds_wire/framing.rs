// SPDX-License-Identifier: CC0-1.0

//! The PACKETS the Tabular Data Stream protocol carries its messages in, and the stream the
//! TLS handshake of a session runs over.
//!
//! Every message of the protocol — the client's `PRELOGIN`, its `LOGIN7`, its SQL batches and
//! the server's token streams — is written as one or more packets, each carrying an 8-byte
//! header: the message type, a status whose low bit says this is the LAST packet of the
//! message, the packet's whole length in bytes (big-endian, header included), the server
//! process id, a packet number and a window byte. A message longer than one packet is read by
//! joining the payloads until the packet whose status carries that bit.
//!
//! The TLS handshake of a session runs INSIDE those packets: a client that negotiated
//! encryption in the `PRELOGIN` exchange sends each handshake flight as the payload of a
//! `PRELOGIN` packet and expects the server's flights wrapped the same way, and only once the
//! handshake is through do both ends speak TLS records on the socket itself. So the handshake
//! is run over [`HandshakeFraming`], which adds and strips that framing while
//! [`HandshakeFraming::wrapping`] is set and is the connection it wraps once the session has
//! cleared it — which is what lets the core's own upgrader
//! ([`::emulator_server::TlsUpgrader`]) run this handshake with no knowledge of this protocol.
//!
//! One thing the flag alone cannot say is when EITHER half of the handshake is through, and
//! each half ends at its own moment. A TLS 1.3 client's handshake ends when it sends its
//! `Finished`, so the very next thing it writes — its login — is a plain TLS record on the
//! socket, which arrives while the server is still finishing its own handshake; and a TLS 1.3
//! server writes its whole flight before it reads the client's, so its session ticket is
//! written after that flight and the client reads it as a plain record too. So this stream
//! reads each inbound frame as what its FIRST BYTE says it is — the packet type of this
//! protocol's pre-login message, or one of the TLS content types, which are disjoint values —
//! and once the client has gone over to plain records it neither strips nor adds the framing
//! again. The server's own side is settled the same way, with the version the handshake
//! settled on read out of the `ServerHello` the session's TLS tap records
//! ([`super::super::tls_probe`]), so a TLS 1.2 server — whose last flight comes AFTER the
//! client's and must be wrapped — keeps wrapping until the session clears the flag.

use std::pin::Pin;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};

use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf};

/// The bytes of one packet header: type, status, length, server process id, packet number and
/// window.
pub const HEADER_BYTES: usize = 8;

/// How many bytes of payload one packet carries, under the 4096-byte packet size the protocol
/// negotiates by default: the packet's own header comes out of that size.
pub const MAX_PAYLOAD_BYTES: usize = 4096 - HEADER_BYTES;

/// The smallest payload a packet of this protocol carries: the protocol's own floor on the
/// packet size a client may ask for (512) less the header.
pub const MIN_PAYLOAD_BYTES: usize = 512 - HEADER_BYTES;

/// How many bytes one MESSAGE may carry. The protocol puts no limit on how many packets a
/// message is written in; this is what this endpoint serves, so a client cannot make it
/// allocate without bound.
pub const MAX_MESSAGE_BYTES: usize = 1024 * 1024;

/// The message types this server reads and writes, from the protocol's own list.
pub mod message {
    /// A batch of SQL statements, as the client sends it.
    pub const SQL_BATCH: u8 = 0x01;
    /// A remote procedure call.
    pub const RPC: u8 = 0x03;
    /// A token stream, which is what every answer of the server is.
    pub const TABULAR_RESULT: u8 = 0x04;
    /// The client asks the server to stop what it is running.
    pub const ATTENTION: u8 = 0x06;
    /// A bulk load of rows.
    pub const BULK_LOAD: u8 = 0x07;
    /// A transaction manager request.
    pub const TRANSACTION_MANAGER: u8 = 0x0E;
    /// The login message of a TDS 7.0 or later client.
    pub const LOGIN7: u8 = 0x10;
    /// The pre-login exchange, which also carries the TLS handshake.
    pub const PRELOGIN: u8 = 0x12;
}

/// The status bit that says a packet is the LAST one of its message.
const STATUS_END_OF_MESSAGE: u8 = 0x01;

/// The server process id this server reports in the packets it writes. SQL Server reports the
/// id of the process serving the session; this endpoint serves every session in one process,
/// so it reports the one the protocol gives a server with no such id to report.
const SERVER_PROCESS_ID: u16 = 0;

/// One whole message a client sent: its type and the joined payloads of its packets.
#[derive(Debug, Clone)]
pub struct Message {
    pub kind: u8,
    pub payload: Vec<u8>,
}

/// Read one whole message from `conn`, joining the packets it was written in.
///
/// `None` when the client closed the connection where a message would start, which ends the
/// session and nothing else. A packet whose header is malformed, or a message longer than
/// [`MAX_MESSAGE_BYTES`], is an error: this server does not guess at a frame it cannot read.
pub async fn read_message(
    conn: &mut ::emulator_server::ListenerConn,
) -> std::io::Result<Option<Message>> {
    let mut kind = None;
    let mut payload: Vec<u8> = Vec::new();
    loop {
        let mut header = [0u8; HEADER_BYTES];
        match conn.read_exact(&mut header).await {
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::UnexpectedEof => {
                // The client closed the connection. Between messages that is how a session
                // ends; in the middle of one the message is incomplete and nothing is served
                // for it.
                return match kind {
                    None => Ok(None),
                    Some(_) => Err(error),
                };
            }
            Err(error) => return Err(error),
        }
        let length = usize::from(u16::from_be_bytes([header[2], header[3]]));
        if length < HEADER_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "a packet of this protocol is at least as long as its own header",
            ));
        }
        let body = length - HEADER_BYTES;
        if payload.len().saturating_add(body) > MAX_MESSAGE_BYTES {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                format!("this endpoint serves messages of at most {MAX_MESSAGE_BYTES} bytes"),
            ));
        }
        let at = payload.len();
        payload.resize(at + body, 0);
        conn.read_exact(&mut payload[at..]).await?;
        if kind.is_none() {
            kind = Some(header[0]);
        }
        if header[1] & STATUS_END_OF_MESSAGE != 0 {
            return Ok(Some(Message {
                kind: kind.unwrap_or(header[0]),
                payload,
            }));
        }
    }
}

/// Write `payload` as one message of type `kind`, split across as many packets as its length
/// needs, and flush it.
///
/// The packets are at most [`MAX_PAYLOAD_BYTES`] long, which is the payload of the packet size
/// the protocol starts a connection with; [`write_message_sized`] is what writes a message
/// under the size the session NEGOTIATED instead.
pub async fn write_message(
    conn: &mut ::emulator_server::ListenerConn,
    kind: u8,
    payload: &[u8],
) -> std::io::Result<()> {
    write_message_sized(conn, kind, payload, MAX_PAYLOAD_BYTES).await
}

/// [`write_message`] with the payload each packet carries bounded by `payload_bytes`: the size
/// the session's `LOGIN7` asked for, less this protocol's own header.
///
/// A client reads a message into a buffer of the size it asked for, so a server that wrote a
/// larger packet would hand it a frame it has no room for.
pub async fn write_message_sized(
    conn: &mut ::emulator_server::ListenerConn,
    kind: u8,
    payload: &[u8],
    payload_bytes: usize,
) -> std::io::Result<()> {
    conn.write_all(&framed_at(kind, payload, payload_bytes))
        .await?;
    conn.flush().await
}

/// `payload` as the packets of one message: each at most [`MAX_PAYLOAD_BYTES`] long, numbered
/// from one, with the end-of-message bit on the last of them.
///
/// An EMPTY payload is still one packet: a message of this protocol is at least its own header,
/// and the end-of-message bit has to be sent for the client to read the message as finished.
#[must_use]
pub fn framed(kind: u8, payload: &[u8]) -> Vec<u8> {
    framed_at(kind, payload, MAX_PAYLOAD_BYTES)
}

/// [`framed`] with the payload each packet carries bounded by `payload_bytes`.
#[must_use]
pub fn framed_at(kind: u8, payload: &[u8], payload_bytes: usize) -> Vec<u8> {
    let payload_bytes = payload_bytes.clamp(MIN_PAYLOAD_BYTES, MAX_PAYLOAD_BYTES);
    let mut framed = Vec::with_capacity(payload.len() + HEADER_BYTES);
    let mut chunks = payload.chunks(payload_bytes).peekable();
    let mut number: u8 = 1;
    if payload.is_empty() {
        framed.extend_from_slice(&header(kind, true, 0, number));
        return framed;
    }
    while let Some(chunk) = chunks.next() {
        let last = chunks.peek().is_none();
        framed.extend_from_slice(&header(kind, last, chunk.len(), number));
        framed.extend_from_slice(chunk);
        number = number.wrapping_add(1);
    }
    framed
}

/// One packet header.
fn header(kind: u8, last: bool, body: usize, number: u8) -> [u8; HEADER_BYTES] {
    let length = u16::try_from(body + HEADER_BYTES).unwrap_or(u16::MAX).to_be_bytes();
    let process = SERVER_PROCESS_ID.to_be_bytes();
    [
        kind,
        if last { STATUS_END_OF_MESSAGE } else { 0 },
        length[0],
        length[1],
        process[0],
        process[1],
        number,
        0,
    ]
}

/// The stream the TLS handshake of a session runs over: the connection it wraps, with this
/// protocol's packet framing added to everything written and stripped from everything read
/// while [`Self::wrapping`] is set.
///
/// The flag is CLEARED by the session once the handshake is through, after which this is the
/// wrapped connection and nothing else — which is what the protocol asks for: the handshake
/// travels in `PRELOGIN` packets and the encrypted session that follows it travels as TLS
/// records on the socket itself.
pub struct HandshakeFraming<S> {
    inner: S,
    wrapping: Arc<AtomicBool>,
    /// The `ServerHello` this handshake settled on, as the session's own tap records it:
    /// what it says is whether the writes after the client's next flight are post-handshake
    /// (see the module docs).
    handshake: super::super::tls_probe::HandshakeRecord,
    /// Whether anything has been written yet, and whether anything has been READ since.
    wrote: bool,
    read_since_writing: bool,
    /// Whether the CLIENT has gone over to plain TLS records: its own handshake is through,
    /// so nothing it sends from here on carries this protocol's framing — and neither does
    /// anything the server sends it.
    inbound_is_plain: bool,
    /// Where the reader is in the packet it is reading.
    phase: Phase,
    /// The header bytes read so far, for a header that arrived in pieces.
    header: Vec<u8>,
    /// The framed bytes still to be written, and how far they have been written.
    outgoing: Vec<u8>,
    written: usize,
    /// How many bytes of the CALLER's buffer those framed bytes stand for, which is what a
    /// write answers with once they are out.
    framed_input: usize,
}

/// Where [`HandshakeFraming`] is in the packet it is reading.
#[derive(Debug, Clone, Copy)]
enum Phase {
    /// Reading the 8-byte header of the next packet.
    Header,
    /// Reading a packet's payload, with this many bytes of it still to come.
    Payload(usize),
}

impl<S> HandshakeFraming<S> {
    /// Wrap `inner`, framing while `wrapping` is set; `handshake` is where the session's own
    /// tap records the `ServerHello` this handshake settles on.
    pub fn new(
        inner: S,
        wrapping: Arc<AtomicBool>,
        handshake: super::super::tls_probe::HandshakeRecord,
    ) -> Self {
        Self {
            inner,
            wrapping,
            handshake,
            wrote: false,
            read_since_writing: false,
            inbound_is_plain: false,
            phase: Phase::Header,
            header: Vec::with_capacity(HEADER_BYTES),
            outgoing: Vec::new(),
            written: 0,
            framed_input: 0,
        }
    }

    /// Whether a write made NOW is still part of the server's own handshake flight, and so
    /// carried in a packet of this protocol; see the module docs.
    fn frames_writes(&self) -> bool {
        if !self.wrapping.load(Ordering::Relaxed) || self.inbound_is_plain {
            return false;
        }
        let after_the_clients_flight = self.wrote && self.read_since_writing;
        !(after_the_clients_flight && self.settled_on_tls13())
    }

    /// Whether the handshake settled on TLS 1.3, read out of the recorded `ServerHello`.
    fn settled_on_tls13(&self) -> bool {
        self.handshake
            .negotiated()
            .protocol
            .as_deref()
            .is_some_and(|protocol| protocol == TLS_1_3)
    }
}

/// The name [`super::super::tls_probe`] reports the TLS 1.3 handshake under.
const TLS_1_3: &str = "TLSv1.3";

impl<S: AsyncWrite + Unpin> HandshakeFraming<S> {
    /// Write out whatever framed bytes are still buffered.
    fn drain(&mut self, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        while self.written < self.outgoing.len() {
            let wrote = ::std::task::ready!(
                Pin::new(&mut self.inner).poll_write(cx, &self.outgoing[self.written..])
            )?;
            if wrote == 0 {
                return Poll::Ready(Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "the connection took none of the handshake",
                )));
            }
            self.written += wrote;
        }
        self.outgoing.clear();
        self.written = 0;
        Poll::Ready(Ok(()))
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for HandshakeFraming<S> {
    fn poll_read(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        let me = self.get_mut();
        // The bytes of a PLAIN record this stream has already read while it was still looking
        // for a packet header are handed over FIRST, as many as the caller's buffer takes, and
        // the rest wait for its next read: nothing is ever copied past the room the caller has
        // ([`ReadBuf::put_slice`] is a panic on a buffer too small for what it is given).
        if me.inbound_is_plain && !me.header.is_empty() {
            let taken = me.header.len().min(buf.remaining());
            if taken == 0 {
                return Poll::Ready(Ok(()));
            }
            buf.put_slice(&me.header[..taken]);
            me.header.drain(..taken);
            return Poll::Ready(Ok(()));
        }
        if !me.wrapping.load(Ordering::Relaxed) || me.inbound_is_plain {
            return Pin::new(&mut me.inner).poll_read(cx, buf);
        }
        let mut scratch = [0u8; MAX_PAYLOAD_BYTES];
        loop {
            match me.phase {
                Phase::Header => {
                    let want = (HEADER_BYTES - me.header.len())
                        .min(buf.remaining())
                        .min(scratch.len());
                    if want == 0 {
                        // No room to hand anything over, which is what the caller reads as a
                        // poll that produced nothing.
                        return Poll::Ready(Ok(()));
                    }
                    let mut reading = ReadBuf::new(&mut scratch[..want]);
                    ::std::task::ready!(Pin::new(&mut me.inner).poll_read(cx, &mut reading))?;
                    let read = reading.filled();
                    if read.is_empty() {
                        // The peer closed the connection where a packet would start.
                        return Poll::Ready(Ok(()));
                    }
                    me.header.extend_from_slice(read);
                    // WHAT this frame is, as its first byte says: a packet of this protocol
                    // carrying a handshake flight, or a plain TLS record — the client's own
                    // handshake is through and it is speaking TLS on the socket itself. The
                    // two sets of values are disjoint, so the byte decides it.
                    if me.header.first().is_some_and(|kind| *kind != message::PRELOGIN) {
                        me.inbound_is_plain = true;
                        me.read_since_writing = true;
                        let taken = me.header.len().min(buf.remaining());
                        buf.put_slice(&me.header[..taken]);
                        me.header.drain(..taken);
                        return Poll::Ready(Ok(()));
                    }
                    if me.header.len() < HEADER_BYTES {
                        continue;
                    }
                    let length = usize::from(u16::from_be_bytes([me.header[2], me.header[3]]));
                    me.header.clear();
                    match length.checked_sub(HEADER_BYTES) {
                        Some(0) | None => me.phase = Phase::Header,
                        Some(body) => me.phase = Phase::Payload(body),
                    }
                }
                Phase::Payload(remaining) => {
                    let want = remaining.min(buf.remaining()).min(scratch.len());
                    if want == 0 {
                        return Poll::Ready(Ok(()));
                    }
                    let mut reading = ReadBuf::new(&mut scratch[..want]);
                    ::std::task::ready!(Pin::new(&mut me.inner).poll_read(cx, &mut reading))?;
                    let read = reading.filled();
                    if read.is_empty() {
                        return Poll::Ready(Ok(()));
                    }
                    buf.put_slice(read);
                    me.read_since_writing = true;
                    me.phase = match remaining - read.len() {
                        0 => Phase::Header,
                        left => Phase::Payload(left),
                    };
                    return Poll::Ready(Ok(()));
                }
            }
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for HandshakeFraming<S> {
    fn poll_write(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        let me = self.get_mut();
        if !me.frames_writes() {
            let written = ::std::task::ready!(Pin::new(&mut me.inner).poll_write(cx, buf))?;
            if written > 0 {
                me.wrote = true;
                me.read_since_writing = false;
            }
            return Poll::Ready(Ok(written));
        }
        if me.outgoing.is_empty() {
            me.outgoing = framed(message::PRELOGIN, buf);
            me.written = 0;
            me.framed_input = buf.len();
        }
        ::std::task::ready!(me.drain(cx))?;
        me.wrote = true;
        me.read_since_writing = false;
        Poll::Ready(Ok(std::mem::take(&mut me.framed_input)))
    }

    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let me = self.get_mut();
        if !me.outgoing.is_empty() {
            ::std::task::ready!(me.drain(cx))?;
        }
        Pin::new(&mut me.inner).poll_flush(cx)
    }

    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        let me = self.get_mut();
        Pin::new(&mut me.inner).poll_shutdown(cx)
    }
}
