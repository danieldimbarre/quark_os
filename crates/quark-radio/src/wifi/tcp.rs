//! One TCP connection, outgoing or incoming: the basis of `tcp connect`, `telnet`, `tcp listen`,
//! `tcp send`, `tcp close` and the port scan of `tcp scan`.

use core::net::{Ipv4Addr, SocketAddrV4};

use embassy_net::{
    Stack,
    tcp::{AcceptError, ConnectError, TcpSocket},
};
use embassy_time::{Duration, with_timeout};
use embedded_io_async::Write;
use log::warn;
use quark_core::net::TcpFailure;
use static_cell::StaticCell;

use super::Wifi;

/// Bytes queued in each direction: a few console lines' worth.
const BUFFER_BYTES: usize = 1024;
/// Longest wait to connect, or for a client to reach a listener.
const OPEN_TIMEOUT: Duration = Duration::from_secs(60);
/// How long a read waits before giving the caller back, when nothing has arrived yet.
const POLL_TIMEOUT: Duration = Duration::from_millis(5);

pub(super) struct Tcp {
    socket: TcpSocket<'static>,
    open: bool,
}

impl Tcp {
    /// Called once: the socket buffers live in statics.
    pub(super) fn new(stack: Stack<'static>) -> Self {
        static RX: StaticCell<[u8; BUFFER_BYTES]> = StaticCell::new();
        static TX: StaticCell<[u8; BUFFER_BYTES]> = StaticCell::new();
        Self {
            socket: TcpSocket::new(
                stack,
                RX.init([0; BUFFER_BYTES]),
                TX.init([0; BUFFER_BYTES]),
            ),
            open: false,
        }
    }
}

fn connect_failure(error: ConnectError) -> TcpFailure {
    warn!("tcp: the driver says {error:?}");
    match error {
        ConnectError::NoRoute => TcpFailure::NoRoute,
        ConnectError::ConnectionReset => TcpFailure::Refused,
        ConnectError::InvalidState | ConnectError::TimedOut => TcpFailure::Timeout,
    }
}

fn accept_failure(error: AcceptError) -> TcpFailure {
    warn!("tcp: the driver says {error:?}");
    match error {
        AcceptError::InvalidPort => TcpFailure::InvalidPort,
        AcceptError::ConnectionReset => TcpFailure::Refused,
        AcceptError::InvalidState => TcpFailure::Busy,
    }
}

impl Wifi {
    /// Opens a connection to `host:port`, replacing one already open.
    ///
    /// # Errors
    ///
    /// Fails when the driver cannot connect, or nobody answers within a minute.
    pub async fn tcp_connect(&mut self, host: Ipv4Addr, port: u16) -> Result<(), TcpFailure> {
        self.tcp_close();
        let remote = SocketAddrV4::new(host, port);
        match with_timeout(OPEN_TIMEOUT, self.tcp.socket.connect(remote)).await {
            Ok(Ok(())) => {
                self.tcp.open = true;
                Ok(())
            }
            Ok(Err(error)) => Err(connect_failure(error)),
            Err(_) => {
                self.tcp.socket.abort();
                Err(TcpFailure::Timeout)
            }
        }
    }

    /// Waits up to a minute for one client to connect on `port`, replacing any connection
    /// already open.
    ///
    /// # Errors
    ///
    /// Fails when the driver refuses the port, or nobody connects in time.
    pub async fn tcp_listen(&mut self, port: u16) -> Result<(), TcpFailure> {
        self.tcp_close();
        match with_timeout(OPEN_TIMEOUT, self.tcp.socket.accept(port)).await {
            Ok(Ok(())) => {
                self.tcp.open = true;
                Ok(())
            }
            Ok(Err(error)) => Err(accept_failure(error)),
            Err(_) => {
                self.tcp.socket.abort();
                Err(TcpFailure::Timeout)
            }
        }
    }

    /// Sends bytes over the open connection.
    ///
    /// # Errors
    ///
    /// Fails without an open connection, or when the peer closed it.
    pub async fn tcp_send(&mut self, data: &[u8]) -> Result<(), TcpFailure> {
        if !self.tcp.open {
            return Err(TcpFailure::Closed);
        }
        async {
            self.tcp.socket.write_all(data).await?;
            self.tcp.socket.flush().await
        }
        .await
        .map_err(|error| {
            warn!("tcp: the driver says {error:?}");
            TcpFailure::Refused
        })
    }

    /// Takes the bytes that arrived since the last call, if any. `None` both when nothing has
    /// arrived yet and when the peer closed the connection; [`Self::tcp_is_open`] tells them apart.
    pub async fn tcp_receive<'b>(&mut self, buffer: &'b mut [u8]) -> Option<&'b [u8]> {
        if !self.tcp.open {
            return None;
        }
        match with_timeout(POLL_TIMEOUT, self.tcp.socket.read(buffer)).await {
            Ok(Ok(0)) => {
                self.tcp_close();
                None
            }
            Ok(Ok(length)) => buffer.get(..length),
            Ok(Err(error)) => {
                warn!("tcp: the driver says {error:?}");
                self.tcp_close();
                None
            }
            Err(_) => None,
        }
    }

    /// Whether a connection is open, as a client or as a server.
    #[must_use]
    pub fn tcp_is_open(&self) -> bool {
        self.tcp.open
    }

    /// Ends the connection, if there is one. Resets the one socket either way, so a later
    /// connect or listen always starts from a clean state.
    pub fn tcp_close(&mut self) {
        self.tcp.open = false;
        self.tcp.socket.abort();
    }

    /// Tries once to connect to `host:port`, for the port scanner: no retries, and the one open
    /// connection is not kept either way. `Ok` means something answered.
    ///
    /// # Errors
    ///
    /// Fails when nothing answers, which is the expected outcome for a closed port.
    pub async fn tcp_probe(
        &mut self,
        host: Ipv4Addr,
        port: u16,
        timeout: Duration,
    ) -> Result<(), TcpFailure> {
        self.tcp_close();
        let remote = SocketAddrV4::new(host, port);
        let result = with_timeout(timeout, self.tcp.socket.connect(remote)).await;
        self.tcp.socket.abort();
        match result {
            Ok(Ok(())) => Ok(()),
            Ok(Err(error)) => Err(connect_failure(error)),
            Err(_) => Err(TcpFailure::Timeout),
        }
    }
}
