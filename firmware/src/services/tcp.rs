//! `tcp connect`, `telnet`, `tcp listen`, `tcp send`, `tcp close`, `tcp status` and `tcp scan`.

use core::{fmt, fmt::Write as _, net::Ipv4Addr};

use embassy_time::{Duration, Instant};
use log::{info, warn};
use quark_bsp::Serial;
use quark_core::{
    net::{TcpFailure, parse_ports},
    telnet,
    text::Escaped,
};

use super::{Failure, Services};

/// A connection stops by itself after this long, whether or not it is used.
const TIME_LIMIT: Duration = Duration::from_secs(10 * 60);
/// Longest wait on each port of a scan.
const SCAN_TIMEOUT: Duration = Duration::from_millis(300);
/// Bytes read from the connection between two looks at the serial port.
const READ_BYTES: usize = 128;

/// The one TCP connection the console can have open.
#[derive(Default)]
pub struct Tcp {
    run: Option<Run>,
}

struct Run {
    peer: Peer,
    /// `Some` once the connection speaks Telnet: carries its negotiation state.
    telnet: Option<telnet::Filter>,
    stops_at: Instant,
    sent: u32,
    received: u32,
}

#[derive(Clone, Copy)]
enum Peer {
    Host(Ipv4Addr, u16),
    Listener(u16),
}

impl fmt::Display for Peer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Host(host, port) => write!(f, "{host}:{port}"),
            Self::Listener(port) => write!(f, "a client of port {port}"),
        }
    }
}

impl Services {
    pub(super) async fn tcp_connect(
        &mut self,
        host: Ipv4Addr,
        port: u16,
        telnet: bool,
    ) -> Result<(), Failure> {
        self.wifi()?.tcp_connect(host, port).await?;
        self.tcp.run = Some(Run::new(Peer::Host(host, port), telnet));
        info!("tcp: connected to {host}:{port}");
        Ok(())
    }

    pub(super) async fn tcp_listen(&mut self, port: u16) -> Result<(), Failure> {
        self.wifi()?.tcp_listen(port).await?;
        self.tcp.run = Some(Run::new(Peer::Listener(port), false));
        info!("tcp: a client reached port {port}");
        Ok(())
    }

    pub(super) fn close_tcp(&mut self) -> Result<(), Failure> {
        if self.tcp.run.take().is_some() {
            self.wifi()?.tcp_close();
        }
        Ok(())
    }

    pub(super) async fn send_tcp(&mut self, text: &str) -> Result<(), Failure> {
        if self.tcp.run.is_none() {
            return Err(TcpFailure::Closed.into());
        }
        self.wifi()?.tcp_send(text.as_bytes()).await?;
        if let Some(run) = &mut self.tcp.run {
            run.sent = run.sent.saturating_add(len(text.len()));
        }
        Ok(())
    }

    pub(super) fn describe_tcp(&self, serial: &mut Serial) {
        let Some(run) = &self.tcp.run else {
            _ = writeln!(serial, "state: off");
            return;
        };
        let left = run.stops_at.saturating_duration_since(Instant::now());
        _ = writeln!(
            serial,
            "state: open, stops in {} min",
            left.as_secs().div_ceil(60)
        );
        _ = writeln!(serial, "peer: {}", run.peer);
        _ = writeln!(serial, "telnet: {}", run.telnet.is_some());
        _ = writeln!(serial, "sent: {} byte(s)", run.sent);
        _ = writeln!(serial, "received: {} byte(s)", run.received);
    }

    /// Lists the open ports of `host`. Refuses while a connection is open: they share one socket.
    pub(super) async fn scan_tcp(
        &mut self,
        host: Ipv4Addr,
        ports: &str,
        serial: &mut Serial,
    ) -> Result<(), Failure> {
        if self.tcp.run.is_some() {
            return Err(TcpFailure::Busy.into());
        }
        let ports = parse_ports(ports)?;
        let wifi = self.wifi()?;
        let started = Instant::now();
        let mut open: heapless::Vec<u16, { quark_core::net::MAX_SCAN_PORTS }> =
            heapless::Vec::new();
        for &port in &ports {
            if wifi.tcp_probe(host, port, SCAN_TIMEOUT).await.is_ok() {
                // The list is bounded by the same cap as `ports`, so it never overflows.
                _ = open.push(port);
            }
        }
        _ = writeln!(
            serial,
            "{} open port(s) of {} in {} ms",
            open.len(),
            ports.len(),
            started.elapsed().as_millis()
        );
        for port in open {
            _ = writeln!(serial, "  {port}");
        }
        Ok(())
    }

    pub(super) async fn tick_tcp(&mut self) {
        let Some(run) = &self.tcp.run else { return };
        if Instant::now() >= run.stops_at {
            info!("tcp: time limit reached");
            if let Err(failure) = self.close_tcp() {
                warn!("tcp: {failure}");
            }
            return;
        }

        let Some(wifi) = self.wifi.as_mut() else {
            return;
        };
        let mut buffer = [0; READ_BYTES];
        let length = match wifi.tcp_receive(&mut buffer).await {
            Some(data) => data.len(),
            None => {
                if !wifi.tcp_is_open() {
                    info!("tcp: the peer closed the connection");
                    self.tcp.run = None;
                }
                return;
            }
        };
        let Some(data) = buffer.get(..length) else {
            return;
        };

        let Some(run) = &mut self.tcp.run else {
            return;
        };
        run.received = run.received.saturating_add(len(length));
        let Some(filter) = &mut run.telnet else {
            info!("tcp: {}", Escaped(data));
            return;
        };

        let mut text: heapless::Vec<u8, READ_BYTES> = heapless::Vec::new();
        let mut reply: heapless::Vec<u8, { 3 * READ_BYTES }> = heapless::Vec::new();
        for &byte in data {
            let step = filter.feed(byte);
            if let Some(byte) = step.data {
                _ = text.push(byte);
            }
            if let Some(bytes) = step.reply {
                _ = reply.extend_from_slice(&bytes);
            }
        }
        if !text.is_empty() {
            info!("tcp: {}", Escaped(&text));
        }
        if reply.is_empty() {
            return;
        }
        if let Some(wifi) = self.wifi.as_mut()
            && let Err(error) = wifi.tcp_send(&reply).await
        {
            warn!("tcp: {error}");
        }
    }
}

impl Run {
    fn new(peer: Peer, telnet: bool) -> Self {
        Self {
            peer,
            telnet: telnet.then(telnet::Filter::default),
            stops_at: Instant::now() + TIME_LIMIT,
            sent: 0,
            received: 0,
        }
    }
}

/// A byte count that fits a `u32`, which every count here does.
fn len(bytes: usize) -> u32 {
    u32::try_from(bytes).unwrap_or(u32::MAX)
}
