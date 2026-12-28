use futures_util::{SinkExt, StreamExt};
use prost::Message as _;
use std::{
    collections::HashMap,
    net::SocketAddr,
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    net::{TcpListener, TcpStream},
    sync::{Semaphore, mpsc, oneshot, watch},
};
use tokio_tungstenite::{
    WebSocketStream, accept_async, client_async,
    tungstenite::{Error as WsError, Message as WsMessage},
};
use uuid::Uuid;

use super::netlink::NetworkLinkManager;
use super::tls::{PeerIo, TLS_HANDSHAKE_BYTE, TlsContext};
use super::transport_profile::{InboundMessageProfile, MessageTrace};
use crate::device::identity::{DeviceIdentity, fingerprint_hex};
use crate::message::proto::{self, peer_message::Body};

const MAX_INBOUND_CONNECTIONS: usize = 32;
const TLS_HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a dial may take in total.
const TCP_CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// How long the first, link-bound attempt gets before the plain one is tried.
const BOUND_CONNECT_TIMEOUT: Duration = Duration::from_secs(4);
#[derive(Debug, Clone)]
pub struct ConnectedDevice {
    pub id: String,
    pub connection_id: String,
    pub addr: SocketAddr,
}

#[derive(Debug)]
pub enum TransportEvent {
    Connected(ConnectedDevice),
    Disconnected {
        device_id: String,
        connection_id: String,
    },
    ConnectFailed(String),
    /// Result of `TransportCommand::ProbeConnection`.
    ProbeFinished {
        device_id: String,
        connection_id: String,
        alive: bool,
    },
    /// A decoded PeerMessage from an identified device. Pre-transport
    /// variants are consumed by DeviceManager; Body::Clipboard is defined
    /// but not routed anywhere yet.
    PeerMessage {
        device_id: String,
        connection_id: String,
        message: proto::PeerMessage,
        /// Timing metadata, only set for FileChunk / FileChunkAck.
        profile: Option<InboundMessageProfile>,
        /// This connection runs inside an authenticated TLS session.
        tls: bool,
    },
}

#[derive(Debug)]
pub enum TransportCommand {
    Connect {
        device_id: String,
        addr: SocketAddr,
        /// Peer advertised CAPABILITY_TLS: wrap the socket in mutual TLS.
        /// `false` keeps the legacy plaintext path for older peers.
        use_tls: bool,
        reply_to: oneshot::Sender<bool>,
    },
    Disconnect {
        device_id: String,
        reply_to: oneshot::Sender<bool>,
    },
    DisconnectOnConnection {
        device_id: String,
        connection_id: String,
        reply_to: oneshot::Sender<bool>,
    },
    PromoteConnection {
        device_id: String,
        connection_id: String,
        reply_to: oneshot::Sender<bool>,
    },
    SendPeerMessage {
        device_id: String,
        message: proto::PeerMessage,
        enqueued_at: Instant,
        reply_to: oneshot::Sender<bool>,
    },
    SendPeerMessageOnConnection {
        device_id: String,
        connection_id: String,
        message: proto::PeerMessage,
        enqueued_at: Instant,
        reply_to: oneshot::Sender<bool>,
    },
    ListConnections {
        reply_to: oneshot::Sender<Vec<ConnectedDevice>>,
    },
    /// Pings one connection and reports whether anything arrived from the
    /// peer within `timeout`. Answered with `TransportEvent::ProbeFinished`.
    ProbeConnection {
        device_id: String,
        connection_id: String,
        timeout: Duration,
    },
}

enum Registration {
    Ok {
        device_id: String,
        connection_id: String,
        addr: SocketAddr,
        outbound_tx: mpsc::Sender<OutboundFrame>,
        reply_to: Option<oneshot::Sender<bool>>,
        allow_duplicate: bool,
        last_rx: watch::Receiver<Instant>,
    },
    Failed {
        device_id: String,
        reply_to: Option<oneshot::Sender<bool>>,
    },
    Closed {
        device_id: String,
        connection_id: String,
    },
}

/// A frame waiting in a connection's outbound channel, with the metadata
/// needed to profile how long it sat there.
struct OutboundFrame {
    message: WsMessage,
    enqueued_at: Instant,
    trace: Option<MessageTrace>,
}

struct Conn {
    connection_id: String,
    addr: SocketAddr,
    outbound_tx: mpsc::Sender<OutboundFrame>,
    last_rx: watch::Receiver<Instant>,
}

pub struct Transport {
    listener: TcpListener,
    connections: HashMap<String, Conn>,
    // A duplicate inbound ConnectChallenge gets a temporary connection so the
    // device manager can see the competing request and explicitly resolve it.
    // These are never used for clipboard/file traffic until promoted.
    pending_connections: HashMap<String, (String, Conn)>,
    shutdown_rx: watch::Receiver<bool>,
    command_rx: mpsc::UnboundedReceiver<TransportCommand>,
    event_tx: mpsc::UnboundedSender<TransportEvent>,
    register_tx: mpsc::UnboundedSender<Registration>,
    register_rx: mpsc::UnboundedReceiver<Registration>,

    // how many concurrent connections
    inbound_slots: Arc<Semaphore>,
    tls: Arc<TlsContext>,
    /// Used to bind outgoing connections to the link that reaches the peer,
    /// on platforms where that is needed (Android).
    links: Option<NetworkLinkManager>,
}

impl Transport {
    /// Port policy, in one place: try the default port first so the common
    /// case stays deterministic (existing firewall rules and docs keep
    /// working); if it is unavailable, let the OS pick a free port instead of
    /// dying. The port actually bound is recorded in config so discovery and
    /// identity advertise the truth, never a stale preference.
    ///
    /// Bound synchronously (then handed to tokio) so the effective port is
    /// recorded before discovery or the device manager can read it. Must be
    /// called from inside a tokio runtime (`TcpListener::from_std`).
    fn bind_listener() -> std::io::Result<TcpListener> {
        use std::io::ErrorKind;
        let preferred = crate::device::config::get_ws_port() as u16;
        let std_listener = match std::net::TcpListener::bind(("0.0.0.0", preferred)) {
            Ok(l) => l,
            // PermissionDenied: Windows reports excluded / exclusively-held
            // ports this way instead of AddrInUse.
            Err(e) if matches!(e.kind(), ErrorKind::AddrInUse | ErrorKind::PermissionDenied) => {
                tracing::warn!(
                    "preferred WS port {preferred} unavailable ({e}); falling back to an OS-assigned port"
                );
                std::net::TcpListener::bind(("0.0.0.0", 0))?
            }
            Err(e) => return Err(e),
        };
        std_listener.set_nonblocking(true)?;
        let port = std_listener.local_addr()?.port();
        crate::device::config::record_effective_ws_port(port as u32);
        tracing::info!("WS server running on port={port} ...");
        TcpListener::from_std(std_listener)
    }

    pub fn create_transport(
        shutdown_rx: watch::Receiver<bool>,
        command_rx: mpsc::UnboundedReceiver<TransportCommand>,
        event_tx: mpsc::UnboundedSender<TransportEvent>,
        identity: &DeviceIdentity,
        links: Option<NetworkLinkManager>,
    ) -> std::io::Result<Self> {
        let tls = TlsContext::new(identity)
            .map(Arc::new)
            .map_err(|e| std::io::Error::other(format!("TLS setup failed: {e:#}")))?;
        let listener = Self::bind_listener()?;
        let (register_tx, register_rx) = mpsc::unbounded_channel();
        Ok(Self {
            listener,
            connections: HashMap::new(),
            pending_connections: HashMap::new(),
            shutdown_rx,
            command_rx,
            event_tx,
            register_tx,
            register_rx,
            inbound_slots: Arc::new(Semaphore::new(MAX_INBOUND_CONNECTIONS)),
            tls,
            links,
        })
    }

    pub async fn run(mut self) {
        loop {
            tokio::select! {
                _ = self.shutdown_rx.changed() => {
                    if *self.shutdown_rx.borrow() { break; }
                }
                Some(cmd) = self.command_rx.recv() => {
                    self.handle_command(cmd);
                }
                Some(reg) = self.register_rx.recv() => {
                    self.handle_registration(reg);
                }
                accepted = self.listener.accept() => {
                    match accepted {
                        Ok((stream, addr)) => self.spawn_inbound(stream, addr),
                        Err(e) => tracing::warn!("transport accept error: {e}"),
                    }
                }
            }
        }
        tracing::info!("transport stopped");
    }

    /// Hands an encoded frame to the connection's outbound channel and logs how
    /// long each pre-wire stage took (ACK-path profiling).
    #[allow(clippy::too_many_arguments)]
    fn queue_outbound(
        outbound_tx: mpsc::Sender<OutboundFrame>,
        device_id: String,
        connection_id: String,
        bytes: Vec<u8>,
        trace: Option<MessageTrace>,
        command_delay_us: u64,
        encode_us: u64,
        route_us: u64,
        reply_to: oneshot::Sender<bool>,
    ) {
        tokio::spawn(async move {
            let wire_bytes = bytes.len();
            let started = Instant::now();

            // Wait until the connection channel has capacity.
            let queued = match outbound_tx.reserve().await {
                Ok(permit) => {
                    permit.send(OutboundFrame {
                        message: WsMessage::binary(bytes),
                        enqueued_at: Instant::now(),
                        trace: trace.clone(),
                    });
                    true
                }
                Err(_) => false,
            };

            let outbound_enqueue_us = started.elapsed().as_micros() as u64;

            if let Some(trace) = trace {
                tracing::trace!(
                    %device_id,
                    %connection_id,
                    message_type = trace.message_type,
                    file_id = %trace.file_id,
                    confirmed_offset = trace.confirmed_offset,
                    seq = ?trace.seq,
                    payload_bytes = trace.payload_bytes,
                    wire_bytes,
                    command_delay_us,
                    encode_us,
                    route_us,
                    outbound_enqueue_us,
                    queued,
                    "transport outbound queue profile"
                );
            }

            let _ = reply_to.send(queued);
        });
    }

    fn handle_command(&mut self, cmd: TransportCommand) {
        match cmd {
            TransportCommand::Connect {
                device_id,
                addr,
                use_tls,
                reply_to,
            } => {
                tracing::debug!(%device_id, %addr, "outbound transport connection requested");
                if self.connections.contains_key(&device_id) {
                    tracing::warn!(
                        "dial requested for {device_id} which is already registered; ignoring (state caller)"
                    );
                    let _ = reply_to.send(true);
                    return;
                }
                self.spawn_outbound(device_id, addr, use_tls, reply_to);
            }
            TransportCommand::Disconnect {
                device_id,
                reply_to,
            } => {
                // Dropping outbound_tx is what tells the connection's task
                // to stop and close the socket — see run_connection.
                let removed = self.connections.remove(&device_id).is_some();
                self.pending_connections
                    .retain(|_, (pending_device_id, _)| pending_device_id != &device_id);
                let _ = reply_to.send(removed);
            }
            TransportCommand::DisconnectOnConnection {
                device_id,
                connection_id,
                reply_to,
            } => {
                let remove_active = self
                    .connections
                    .get(&device_id)
                    .is_some_and(|conn| conn.connection_id == connection_id);
                let remove_pending = self.pending_connections.get(&connection_id).is_some_and(
                    |(pending_device_id, conn)| {
                        pending_device_id == &device_id && conn.connection_id == connection_id
                    },
                );
                let _ = if remove_active {
                    self.connections.remove(&device_id);
                    let _ = self.event_tx.send(TransportEvent::Disconnected {
                        device_id: device_id.clone(),
                        connection_id: connection_id.clone(),
                    });
                    reply_to.send(true)
                } else if remove_pending {
                    self.pending_connections.remove(&connection_id);
                    reply_to.send(true)
                } else {
                    reply_to.send(false)
                };
            }
            TransportCommand::PromoteConnection {
                device_id,
                connection_id,
                reply_to,
            } => {
                let Some((pending_device_id, pending_conn)) =
                    self.pending_connections.remove(&connection_id)
                else {
                    let _ = reply_to.send(false);
                    return;
                };
                if pending_device_id != device_id {
                    self.pending_connections
                        .insert(connection_id, (pending_device_id, pending_conn));
                    let _ = reply_to.send(false);
                    return;
                }

                // The manager explicitly chose this competing connection for
                // the handshake. Drop the former active connection without
                // emitting another disconnect event; the manager is already
                // switching its logical session to this connection.
                self.connections.remove(&device_id);
                self.connections.insert(device_id, pending_conn);
                let _ = reply_to.send(true);
            }
            TransportCommand::SendPeerMessage {
                device_id,
                message,
                enqueued_at,
                reply_to,
            } => {
                let command_delay_us = enqueued_at.elapsed().as_micros() as u64;
                let trace = MessageTrace::from_message(&message);

                // Protobuf encoding.
                let started = Instant::now();
                let mut buf = Vec::new();
                if message.encode(&mut buf).is_err() {
                    let _ = reply_to.send(false);
                    return;
                }
                let encode_us = started.elapsed().as_micros() as u64;

                // Active connection lookup.
                let started = Instant::now();
                let Some(conn) = self.connections.get(&device_id) else {
                    let _ = reply_to.send(false);
                    return;
                };
                let connection_id = conn.connection_id.clone();
                let outbound_tx = conn.outbound_tx.clone();
                let route_us = started.elapsed().as_micros() as u64;

                Self::queue_outbound(
                    outbound_tx,
                    device_id,
                    connection_id,
                    buf,
                    trace,
                    command_delay_us,
                    encode_us,
                    route_us,
                    reply_to,
                );
            }
            TransportCommand::SendPeerMessageOnConnection {
                device_id,
                connection_id,
                message,
                enqueued_at,
                reply_to,
            } => {
                let command_delay_us = enqueued_at.elapsed().as_micros() as u64;
                let trace = MessageTrace::from_message(&message);

                // Protobuf encoding.
                let started = Instant::now();
                let mut buf = Vec::new();
                if message.encode(&mut buf).is_err() {
                    let _ = reply_to.send(false);
                    return;
                }
                let encode_us = started.elapsed().as_micros() as u64;

                // Exact active or pending connection lookup.
                let started = Instant::now();
                let outbound_tx = if let Some(conn) = self.connections.get(&device_id) {
                    if conn.connection_id == connection_id {
                        Some(conn.outbound_tx.clone())
                    } else {
                        None
                    }
                } else {
                    None
                }
                .or_else(|| {
                    self.pending_connections
                        .get(&connection_id)
                        .filter(|(pending_device_id, conn)| {
                            pending_device_id == &device_id && conn.connection_id == connection_id
                        })
                        .map(|(_, conn)| conn.outbound_tx.clone())
                });
                let route_us = started.elapsed().as_micros() as u64;

                let Some(outbound_tx) = outbound_tx else {
                    let _ = reply_to.send(false);
                    return;
                };

                Self::queue_outbound(
                    outbound_tx,
                    device_id,
                    connection_id,
                    buf,
                    trace,
                    command_delay_us,
                    encode_us,
                    route_us,
                    reply_to,
                );
            }
            TransportCommand::ListConnections { reply_to } => {
                let devices = self
                    .connections
                    .iter()
                    .map(|(id, c)| ConnectedDevice {
                        id: id.clone(),
                        connection_id: c.connection_id.clone(),
                        addr: c.addr,
                    })
                    .collect();
                let _ = reply_to.send(devices);
            }
            TransportCommand::ProbeConnection {
                device_id,
                connection_id,
                timeout,
            } => {
                let Some(conn) = self
                    .connections
                    .get(&device_id)
                    .filter(|c| c.connection_id == connection_id)
                else {
                    let _ = self.event_tx.send(TransportEvent::ProbeFinished {
                        device_id,
                        connection_id,
                        alive: false,
                    });
                    return;
                };
                let outbound_tx = conn.outbound_tx.clone();
                let mut last_rx = conn.last_rx.clone();
                let event_tx = self.event_tx.clone();
                tokio::spawn(async move {
                    let sent = Instant::now();
                    let ping = OutboundFrame {
                        message: WsMessage::Ping(Vec::new().into()),
                        enqueued_at: sent,
                        trace: None,
                    };
                    // A full queue means the socket is busy; still wait for inbound.
                    let closed = matches!(
                        outbound_tx.try_send(ping),
                        Err(mpsc::error::TrySendError::Closed(_))
                    );
                    let alive = !closed
                        && matches!(
                            tokio::time::timeout(timeout, last_rx.wait_for(|t| *t > sent)).await,
                            Ok(Ok(_))
                        );
                    let _ = event_tx.send(TransportEvent::ProbeFinished {
                        device_id,
                        connection_id,
                        alive,
                    });
                });
            }
        }
    }

    fn handle_registration(&mut self, reg: Registration) {
        match reg {
            Registration::Ok {
                device_id,
                connection_id,
                addr,
                outbound_tx,
                reply_to,
                allow_duplicate,
                last_rx,
            } => {
                if self.connections.contains_key(&device_id) {
                    if allow_duplicate {
                        self.pending_connections.insert(
                            connection_id.clone(),
                            (
                                device_id.clone(),
                                Conn {
                                    connection_id: connection_id.clone(),
                                    addr,
                                    outbound_tx,
                                    last_rx,
                                },
                            ),
                        );
                        if let Some(r) = reply_to {
                            let _ = r.send(true);
                        }
                        tracing::debug!(%device_id, %connection_id, "duplicate inbound connect connection retained for handshake arbitration");
                    } else {
                        drop(outbound_tx);
                        if let Some(r) = reply_to {
                            let _ = r.send(false);
                        }
                        tracing::debug!(%device_id, %connection_id, "duplicate transport connection rejected");
                    }
                    return;
                }
                self.connections.insert(
                    device_id.clone(),
                    Conn {
                        connection_id: connection_id.clone(),
                        addr,
                        outbound_tx,
                        last_rx,
                    },
                );
                if let Some(r) = reply_to {
                    let _ = r.send(true);
                }
                tracing::debug!(%device_id, %connection_id, %addr, "transport connection registered");
                let _ = self
                    .event_tx
                    .send(TransportEvent::Connected(ConnectedDevice {
                        id: device_id,
                        connection_id,
                        addr,
                    }));
            }
            Registration::Failed {
                device_id,
                reply_to,
            } => {
                if let Some(r) = reply_to {
                    let _ = r.send(false);
                }
                let _ = self.event_tx.send(TransportEvent::ConnectFailed(device_id));
            }
            Registration::Closed {
                device_id,
                connection_id,
            } => {
                if self
                    .connections
                    .get(&device_id)
                    .is_some_and(|c| c.connection_id == connection_id)
                {
                    self.connections.remove(&device_id);
                    tracing::debug!(%device_id, %connection_id, "active transport connection closed");
                    let _ = self.event_tx.send(TransportEvent::Disconnected {
                        device_id,
                        connection_id,
                    });
                } else if self.pending_connections.remove(&connection_id).is_some() {
                    tracing::debug!(%device_id, %connection_id, "pending handshake connection closed");
                }
            }
        }
    }

    fn spawn_outbound(
        &self,
        device_id: String,
        addr: SocketAddr,
        use_tls: bool,
        reply_to: oneshot::Sender<bool>,
    ) {
        let register_tx = self.register_tx.clone();
        let event_tx = self.event_tx.clone();
        let tls = self.tls.clone();
        let links = self.links.clone();

        tokio::spawn(async move {
            let tcp_started = Instant::now();
            let stream =
                match tokio::time::timeout(TCP_CONNECT_TIMEOUT, connect_tcp(addr, links.as_ref()))
                    .await
                {
                    Ok(Ok(s)) => s,
                    Ok(Err(e)) => {
                        tracing::warn!("connect to {device_id} at {addr} failed: {e}");
                        let _ = register_tx.send(Registration::Failed {
                            device_id,
                            reply_to: Some(reply_to),
                        });
                        return;
                    }
                    Err(_) => {
                        tracing::warn!("connect to {device_id} at {addr} timed out");
                        let _ = register_tx.send(Registration::Failed {
                            device_id,
                            reply_to: Some(reply_to),
                        });
                        return;
                    }
                };
            let _ = stream.set_nodelay(true);
            tracing::debug!(%device_id, %addr, tcp_connect_us = tcp_started.elapsed().as_micros() as u64, "outbound TCP connection established");

            // Optional TLS layer between TCP and WebSocket. The expected peer is
            // `device_id` (hex sha256 of its Ed25519 key), so a relaying MITM
            // presenting its own key fails here instead of after pairing.
            let io: PeerIo = if use_tls {
                let tls_started = Instant::now();
                let handshake = tokio::time::timeout(TLS_HANDSHAKE_TIMEOUT, tls.connect(stream));
                match handshake.await {
                    Ok(Ok((io, peer_key))) => {
                        if fingerprint_hex(&peer_key) != device_id {
                            tracing::warn!(%device_id, %addr, "TLS peer key does not match expected device id; dropping connection");
                            let _ = register_tx.send(Registration::Failed {
                                device_id,
                                reply_to: Some(reply_to),
                            });
                            return;
                        }
                        tracing::debug!(%device_id, %addr, tls_handshake_us = tls_started.elapsed().as_micros() as u64, "outbound TLS established");
                        io
                    }
                    Ok(Err(e)) => {
                        tracing::warn!("TLS handshake with {device_id} failed: {e:#}");
                        let _ = register_tx.send(Registration::Failed {
                            device_id,
                            reply_to: Some(reply_to),
                        });
                        return;
                    }
                    Err(_) => {
                        tracing::warn!("TLS handshake with {device_id} timed out");
                        let _ = register_tx.send(Registration::Failed {
                            device_id,
                            reply_to: Some(reply_to),
                        });
                        return;
                    }
                }
            } else {
                Box::new(stream)
            };
            let ws_started = Instant::now();
            let ws = match client_async(format!("ws://{addr}/"), io).await {
                Ok((ws, _resp)) => ws,
                Err(e) => {
                    tracing::warn!("ws handshake with {device_id} failed: {e}");
                    let _ = register_tx.send(Registration::Failed {
                        device_id,
                        reply_to: Some(reply_to),
                    });
                    return;
                }
            };
            tracing::debug!(%device_id, %addr, websocket_handshake_us = ws_started.elapsed().as_micros() as u64, "outbound WebSocket handshake completed");
            let connection_id = Uuid::new_v4().to_string();
            let (outbound_tx, outbound_rx) = mpsc::channel(8);
            let (last_rx_tx, last_rx) = watch::channel(Instant::now());
            let _ = register_tx.send(Registration::Ok {
                device_id: device_id.clone(),
                connection_id: connection_id.clone(),
                addr,
                outbound_tx,
                reply_to: Some(reply_to),
                allow_duplicate: false,
                last_rx,
            });
            run_connection(
                ws,
                device_id,
                connection_id,
                outbound_rx,
                event_tx,
                register_tx.clone(),
                use_tls,
                last_rx_tx,
            )
            .await;
        });
    }

    fn spawn_inbound(&self, stream: TcpStream, addr: SocketAddr) {
        let register_tx = self.register_tx.clone();
        let event_tx = self.event_tx.clone();

        let Ok(permit) = self.inbound_slots.clone().try_acquire_owned() else {
            tracing::warn!("inbound connection limit reached; rejecting {addr}");
            return;
        };

        let _ = stream.set_nodelay(true);
        let tls = self.tls.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let handshake_started = Instant::now();

            // One port serves both: a TLS ClientHello starts with 0x16, a
            // legacy WebSocket upgrade starts with ASCII "GET".
            let mut first = [0u8; 1];
            let is_tls =
                match tokio::time::timeout(TLS_HANDSHAKE_TIMEOUT, stream.peek(&mut first)).await {
                    Ok(Ok(1)) => first[0] == TLS_HANDSHAKE_BYTE,
                    _ => {
                        tracing::warn!("inbound connection from {addr} sent nothing in time");
                        return;
                    }
                };
            let (io, tls_peer_key): (PeerIo, Option<[u8; 32]>) = if is_tls {
                match tokio::time::timeout(TLS_HANDSHAKE_TIMEOUT, tls.accept(stream)).await {
                    Ok(Ok((io, key))) => (io, Some(key)),
                    Ok(Err(e)) => {
                        tracing::warn!("inbound TLS handshake failed from {addr}: {e:#}");
                        return;
                    }
                    Err(_) => {
                        tracing::warn!("inbound TLS handshake timed out from {addr}");
                        return;
                    }
                }
            } else if cfg!(debug_assertions) {
                // Debug only: tests/emulator has no TLS.
                (Box::new(stream), None)
            } else {
                tracing::warn!("plaintext connection from {addr} refused; TLS is required");
                return;
            };

            let mut ws = match tokio::time::timeout(Duration::from_secs(10), accept_async(io)).await
            {
                Ok(Ok(ws)) => ws,

                Ok(Err(e)) => {
                    tracing::warn!("inbound handshake failed from {addr}: {e}");
                    return;
                }

                Err(_) => {
                    tracing::warn!("inbound handshake timed out from {addr}");
                    return;
                }
            };
            tracing::trace!(%addr, websocket_handshake_us = handshake_started.elapsed().as_micros() as u64, "inbound WebSocket handshake completed");

            // First frame must self-identify — a fresh PairRequest (carries
            // a public key + fingerprint) or a ConnectChallenge (carries the
            // initiator's already-trusted fingerprint). Anything else on a
            // brand-new connection is a protocol violation.
            let first_bytes = match tokio::time::timeout(Duration::from_secs(10), ws.next()).await {
                Ok(Some(Ok(WsMessage::Binary(bytes)))) => bytes,
                _ => {
                    tracing::warn!(
                        "inbound connection from {addr} did not identify itself in time"
                    );
                    return;
                }
            };
            let message = match proto::PeerMessage::decode(first_bytes.as_ref()) {
                Ok(m) => m,
                Err(e) => {
                    tracing::warn!(
                        "inbound connection from {addr} sent an undecodable first frame: {e}"
                    );
                    return;
                }
            };
            let allow_duplicate = matches!(
                message.body,
                Some(Body::ConnectChallenge(_) | Body::PairRequest(_))
            );
            let device_id = match &message.body {
                Some(Body::PairRequest(req)) => hex::encode(&req.fingerprint),
                Some(Body::ConnectChallenge(c)) => hex::encode(&c.initiator_fingerprint),
                _ => {
                    tracing::warn!("inbound connection from {addr} sent unexpected first message");
                    return;
                }
            };

            // Bind the TLS identity to the identity claimed in the first frame.
            // The claimed fingerprint is sha256(public key), so the key that
            // authenticated the TLS session must hash to it (and, for a fresh
            // pairing, must be the very key the request carries).
            if let Some(tls_key) = tls_peer_key {
                let key_matches = match &message.body {
                    Some(Body::PairRequest(req)) => req.public_key.as_slice() == tls_key.as_slice(),
                    _ => true,
                };
                if !key_matches || fingerprint_hex(&tls_key) != device_id {
                    tracing::warn!(%device_id, %addr, "TLS peer key does not match claimed device identity; dropping connection");
                    return;
                }
            }
            tracing::debug!(%device_id, %addr, tls = tls_peer_key.is_some(), "inbound peer identified itself");

            let connection_id = Uuid::new_v4().to_string();
            let (outbound_tx, outbound_rx) = mpsc::channel(8);
            let (last_rx_tx, last_rx) = watch::channel(Instant::now());
            let (accepted_tx, accepted_rx) = oneshot::channel();
            if register_tx
                .send(Registration::Ok {
                    device_id: device_id.clone(),
                    connection_id: connection_id.clone(),
                    addr,
                    outbound_tx,
                    reply_to: Some(accepted_tx),
                    allow_duplicate,
                    last_rx,
                })
                .is_err()
            {
                return;
            }

            // Do not feed the first handshake frame to DeviceManager unless
            // transport actually accepted this connection. Otherwise a
            // rejected duplicate could still mutate the connection session.
            if !accepted_rx.await.unwrap_or(false) {
                return;
            }

            let _ = event_tx.send(TransportEvent::PeerMessage {
                device_id: device_id.clone(),
                connection_id: connection_id.clone(),
                message,
                profile: None,
                tls: tls_peer_key.is_some(),
            });

            run_connection(
                ws,
                device_id,
                connection_id,
                outbound_rx,
                event_tx,
                register_tx.clone(),
                tls_peer_key.is_some(),
                last_rx_tx,
            )
            .await;
        });
    }
}

/// Opens the TCP connection to a peer.
///
/// On platforms that need it (Android), the socket is first bound to the link
/// that reaches the peer. Without that, the system sends it over the default
/// network (the router's Wi-Fi, a VPN or mobile data), which cannot reach a
/// peer on a network this device joined for itself: the peer could connect to
/// us, but we could never connect to the peer.
///
/// Binding is best effort. If the bound attempt fails, one plain attempt is
/// made, so a link that cannot be bound never makes things worse than before.
async fn connect_tcp(
    addr: SocketAddr,
    links: Option<&NetworkLinkManager>,
) -> std::io::Result<TcpStream> {
    if let Some(links) = links
        && links.requires_socket_binding()
        && addr.is_ipv4()
    {
        match connect_bound(addr, links).await {
            Ok(Some(stream)) => return Ok(stream),
            Ok(None) => {}
            Err(error) => {
                tracing::debug!(%addr, %error, "link-bound connect failed; trying the default route");
            }
        }
    }
    TcpStream::connect(addr).await
}

/// One attempt through the link that reaches `addr`. `Ok(None)` means no link
/// needed binding, so the caller should connect normally.
async fn connect_bound(
    addr: SocketAddr,
    links: &NetworkLinkManager,
) -> std::io::Result<Option<TcpStream>> {
    use socket2::{Domain, Protocol, SockAddr, Socket, Type};

    let socket = Socket::new(Domain::IPV4, Type::STREAM, Some(Protocol::TCP))?;
    match links.bind_socket_to_peer(&socket, addr.ip()).await {
        Ok(true) => tracing::debug!(%addr, "outgoing connection bound to the peer's link"),
        Ok(false) => return Ok(None),
        Err(error) => {
            return Err(std::io::Error::other(format!(
                "could not bind to the peer's link: {error}"
            )));
        }
    }
    // A blocking connect with a deadline keeps this independent of how the
    // platform reports an in-progress connect on a non-blocking socket.
    let std_stream = tokio::task::spawn_blocking(move || {
        socket.connect_timeout(&SockAddr::from(addr), BOUND_CONNECT_TIMEOUT)?;
        socket.set_nonblocking(true)?;
        Ok::<_, std::io::Error>(std::net::TcpStream::from(socket))
    })
    .await
    .map_err(std::io::Error::other)??;
    Ok(Some(TcpStream::from_std(std_stream)?))
}

const PING_INTERVAL: Duration = Duration::from_secs(15);
const PEER_IDLE_TIMEOUT: Duration = Duration::from_secs(45); // 3 missed pings
const WS_SEND_TIMEOUT: Duration = Duration::from_secs(30);
const WS_CLOSE_TIMEOUT: Duration = Duration::from_secs(2);

/// Drives one connection for its lifetime. No split — select! holds `&mut ws`
/// across both its send and receive branches directly.
async fn run_connection(
    mut ws: WebSocketStream<PeerIo>,
    device_id: String,
    connection_id: String,
    mut outbound_rx: mpsc::Receiver<OutboundFrame>,
    event_tx: mpsc::UnboundedSender<TransportEvent>,
    register_tx: mpsc::UnboundedSender<Registration>,
    tls: bool,
    last_rx_tx: watch::Sender<Instant>,
) {
    tracing::debug!(%device_id, %connection_id, "transport connection task started");
    let mut ping_interval = tokio::time::interval(PING_INTERVAL);
    let mut last_rx = Instant::now();
    last_rx_tx.send_replace(last_rx);
    // ACK-path profiling: when the last FileChunk finished `ws.send`, and when
    // the last FileChunk frame arrived from the peer.
    let mut last_big_send_done: Option<Instant> = None;
    let mut last_big_rx: Option<Instant> = None;
    loop {
        tokio::select! {
            _ = ping_interval.tick() => {
                if last_rx.elapsed() > PEER_IDLE_TIMEOUT {
                    tracing::warn!(%device_id, %connection_id, idle_secs = last_rx.elapsed().as_secs(), "peer unresponsive; closing connection");
                    break;
                }
                tracing::trace!(%device_id, %connection_id, "sending transport ping");
                match tokio::time::timeout(WS_SEND_TIMEOUT, ws.send(WsMessage::Ping(Vec::new().into()))).await {
                    Ok(Ok(())) => {}
                    Ok(Err(error)) => {
                        tracing::debug!(%device_id, %connection_id, %error, "transport ping failed; closing connection");
                        break;
                    }
                    Err(_) => {
                        tracing::warn!(%device_id, %connection_id, "transport ping timed out; closing connection");
                        break;
                    }
                }
            }
            outbound = outbound_rx.recv() => {
                match outbound {
                    Some(frame) => {
                        let OutboundFrame {
                            message,
                            enqueued_at,
                            trace,
                        } = frame;

                        // Time spent waiting inside the connection channel.
                        let outbound_wait_us = enqueued_at.elapsed().as_micros() as u64;

                        // Actual WebSocket send duration (local; not remote delivery).
                        let started = Instant::now();
                       let send_result = tokio::time::timeout(WS_SEND_TIMEOUT, ws.send(message))
                            .await
                            .unwrap_or_else(|_| Err(WsError::Io(std::io::ErrorKind::TimedOut.into())));
                        let success = send_result.is_ok();
                        let done = Instant::now();
                        let ws_send_us = done.duration_since(started).as_micros() as u64;

                        match trace.as_ref().map(|t| t.message_type) {
                            Some("FileChunk") => last_big_send_done = Some(done),
                            Some("FileChunkAck") => {
                                if let Some(rx_at) = last_big_rx.take() {
                                    tracing::trace!(
                                        %device_id,
                                        rx_to_ack_sent_us = done.duration_since(rx_at).as_micros() as u64,
                                        "transport ack leave profile"
                                    );
                                }
                            }
                            _ => {}
                        }

                        if let Some(trace) = trace {
                            tracing::trace!(
                                %device_id,
                                %connection_id,
                                message_type = trace.message_type,
                                file_id = %trace.file_id,
                                confirmed_offset = trace.confirmed_offset,
                                seq = ?trace.seq,
                                payload_bytes = trace.payload_bytes,
                                outbound_wait_us,
                                ws_send_us,
                                success,
                                "transport websocket send profile"
                            );
                        }

                        if let Err(error) = send_result {
                            tracing::warn!(%device_id, %connection_id, %error, "transport WebSocket send failed; closing connection");
                            break;
                        }
                    }
                    None => break, // Disconnect dropped the sender
                }
            }
            incoming = ws.next() => {
                last_rx = Instant::now();
                if let Some(Ok(m)) = &incoming
                    && !m.is_close()
                {
                    last_rx_tx.send_replace(last_rx);
                }
                match incoming {
                    Some(Ok(WsMessage::Binary(bytes))) => {
                        // Frame fully read from the socket: this is its arrival time.
                        let started = Instant::now();

                        match proto::PeerMessage::decode(bytes.as_ref()) {
                            Ok(message) => {
                                let decode_us = started.elapsed().as_micros() as u64;
                                tracing::trace!(%device_id, wire_bytes = bytes.len(), decode_us, "transport frame decoded");

                                let profile = MessageTrace::from_message(&message).map(|trace| {
                                    InboundMessageProfile {
                                        trace,
                                        decode_us,
                                        event_enqueued_at: Instant::now(),
                                    }
                                });

                                match profile.as_ref().map(|p| p.trace.message_type) {
                                    Some("FileChunk") => last_big_rx = Some(started),
                                    Some("FileChunkAck") => {
                                        if let Some(sent_at) = last_big_send_done.take() {
                                            tracing::trace!(
                                                %device_id,
                                                send_done_to_ack_us = started.duration_since(sent_at).as_micros() as u64,
                                                "transport ack arrive profile"
                                            );
                                        }
                                    }
                                    _ => {}
                                }

                                let _ = event_tx.send(TransportEvent::PeerMessage {
                                    device_id: device_id.clone(),
                                    connection_id: connection_id.clone(),
                                    message,
                                    profile,
                                    tls,
                                });
                            }
                            Err(e) => tracing::warn!("undecodable frame from {device_id}: {e}"),
                        }
                    }
                    Some(Ok(WsMessage::Close(_))) | None => break,
                    Some(Ok(_)) => continue,
                    Some(Err(e)) => { tracing::warn!("read error from {device_id}: {e}"); break; }
                }
            }
        }
    }
    let _ = tokio::time::timeout(WS_CLOSE_TIMEOUT, ws.close(None)).await;
    tracing::debug!(%device_id, %connection_id, "transport connection task stopped");
    let _ = register_tx.send(Registration::Closed {
        device_id: device_id.clone(),
        connection_id: connection_id.clone(),
    });
}
