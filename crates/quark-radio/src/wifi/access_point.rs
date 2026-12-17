//! A network of the board, with a DHCP server for the devices that join it.
//!
//! The DHCP loop follows `edge_dhcp::io::server::run` (MIT or Apache-2.0), over an `embassy-net`
//! socket that is polled instead of awaited. Every reply is broadcast: a unicast one stays in the
//! socket until the device answers ARP, which it may never do, and holds back the next ones.

use core::net::Ipv4Addr;

use edge_dhcp::{
    DhcpOption, MessageType, Options, Packet,
    server::{Server, ServerOptions},
};
use embassy_net::{
    Ipv4Cidr, Stack,
    udp::{PacketMetadata, UdpSocket},
};
use embassy_time::{Duration, Instant, with_timeout};
use esp_radio::wifi::{
    AuthenticationMethodConfig, Config, ap::AccessPointConfig, sta::StationConfig,
};
use log::warn;
use quark_core::wifi::MacAddress;
use static_cell::StaticCell;

use super::{Wifi, WifiError};

/// Address of the board on its own network.
pub const ACCESS_POINT_ADDRESS: Ipv4Addr = Ipv4Addr::new(192, 168, 4, 1);
/// Devices that can be joined at once.
pub const MAX_CLIENTS: usize = CLIENT_LIMIT as usize;
const CLIENT_LIMIT: u16 = 4;
/// Largest DHCP message handled.
const MESSAGE_BYTES: usize = 768;
/// Ports of RFC 2131.
const SERVER_PORT: u16 = 67;
const CLIENT_PORT: u16 = 68;
/// Longest wait for room to send a reply.
const SEND_TIMEOUT: Duration = Duration::from_millis(100);

pub(super) fn address() -> Ipv4Cidr {
    Ipv4Cidr::new(ACCESS_POINT_ADDRESS, 24)
}

/// An address given to a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Lease {
    /// The device.
    pub device: MacAddress,
    /// Its address.
    pub ip: Ipv4Addr,
}

/// Answers the address requests of the access point network.
pub(super) struct DhcpServer {
    socket: UdpSocket<'static>,
    server: Server<fn() -> u64, MAX_CLIENTS>,
}

fn now_seconds() -> u64 {
    Instant::now().as_secs()
}

impl DhcpServer {
    /// Called once: the socket buffers live in statics.
    pub(super) fn new(stack: Stack<'static>) -> Self {
        static RECEIVE_META: StaticCell<[PacketMetadata; 4]> = StaticCell::new();
        static SEND_META: StaticCell<[PacketMetadata; 4]> = StaticCell::new();
        static RECEIVE: StaticCell<[u8; 2 * MESSAGE_BYTES]> = StaticCell::new();
        static SEND: StaticCell<[u8; MESSAGE_BYTES]> = StaticCell::new();

        let mut socket = UdpSocket::new(
            stack,
            RECEIVE_META.init([PacketMetadata::EMPTY; 4]),
            RECEIVE.init([0; 2 * MESSAGE_BYTES]),
            SEND_META.init([PacketMetadata::EMPTY; 4]),
            SEND.init([0; MESSAGE_BYTES]),
        );
        if let Err(error) = socket.bind(SERVER_PORT) {
            warn!("ap: no DHCP server: {error:?}");
        }
        Self {
            socket,
            server: Server::new(now_seconds, ACCESS_POINT_ADDRESS),
        }
    }

    /// Answers the next waiting request. Returns the address it confirmed, if it did.
    async fn serve(&mut self) -> Option<Lease> {
        let mut received = [0; MESSAGE_BYTES];
        let mut reply_bytes = [0; MESSAGE_BYTES];
        while self.socket.may_recv() {
            let (length, _) = self.socket.recv_from(&mut received).await.ok()?;
            let Some(request) = received
                .get(..length)
                .and_then(|message| Packet::decode(message).ok())
            else {
                continue;
            };

            let server_options = ServerOptions::new(ACCESS_POINT_ADDRESS, None);
            let mut options = Options::buf();
            let Some(reply) = self
                .server
                .handle_request(&mut options, &server_options, &request)
            else {
                continue;
            };
            let confirmed = reply
                .options
                .iter()
                .any(|option| option == DhcpOption::MessageType(MessageType::Ack));
            let device = <[u8; 6]>::try_from(reply.chaddr.get(..6)?).ok()?;
            let lease = Lease {
                device: MacAddress(device),
                ip: reply.yiaddr,
            };

            let message = reply.encode(&mut reply_bytes).ok()?;
            let send = self
                .socket
                .send_to(message, (Ipv4Addr::BROADCAST, CLIENT_PORT));
            with_timeout(SEND_TIMEOUT, send).await.ok()?.ok()?;
            if confirmed {
                return Some(lease);
            }
        }
        None
    }
}

impl Wifi {
    /// Starts a WPA2 network on `channel`, ending any connection.
    ///
    /// # Errors
    ///
    /// Fails when the driver rejects the configuration.
    pub fn start_access_point(
        &mut self,
        ssid: &str,
        password: &str,
        channel: u8,
    ) -> Result<(), WifiError> {
        let authentication = AuthenticationMethodConfig::Wpa2Personal(password.try_into()?);
        let config = AccessPointConfig::default()
            .with_ssid(ssid.try_into()?)
            .with_authentication(authentication)
            .with_channel(channel)
            .with_max_connections(CLIENT_LIMIT);
        self.dhcp.server.leases.clear();
        self.controller.set_config(&Config::AccessPoint(config))?;
        Ok(())
    }

    /// Ends the network of the board and goes back to station mode.
    ///
    /// # Errors
    ///
    /// Fails when the driver does.
    pub fn stop_access_point(&mut self) -> Result<(), WifiError> {
        self.dhcp.server.leases.clear();
        self.controller
            .set_config(&Config::Station(StationConfig::default()))?;
        Ok(())
    }

    /// Answers address requests. Call often while the access point runs. Returns a lease when one
    /// was just confirmed.
    pub async fn serve_access_point(&mut self) -> Option<Lease> {
        self.dhcp.serve().await
    }

    /// Addresses given since the access point started.
    #[must_use]
    pub fn leases(&self) -> usize {
        self.dhcp.server.leases.len()
    }
}
