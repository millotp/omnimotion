//! The time of day, from the internet.

use embassy_net::udp::{PacketMetadata, UdpSocket};
use embassy_net::{IpAddress, Stack};
use embassy_time::{with_timeout, Duration};
use esp_hal::rng::Rng;
use omnimotion::net::sntp::{request, unix_time, PACKET};

/// time.cloudflare.com and time.google.com, whose addresses do not change, so that no name has to be looked up.
const SERVERS: [IpAddress; 2] = [
    IpAddress::v4(162, 159, 200, 1),
    IpAddress::v4(216, 239, 35, 0),
];
const PORT: u16 = 123;
const TIMEOUT: Duration = Duration::from_secs(3);

/// Seconds since 1970, or `None` if no server answered. Uses one of the stack's sockets while it runs.
pub async fn unix_now(stack: Stack<'_>) -> Option<u64> {
    let mut rx_meta = [PacketMetadata::EMPTY; 2];
    let mut tx_meta = [PacketMetadata::EMPTY; 1];
    let mut rx = [0; 2 * PACKET];
    let mut tx = [0; PACKET];
    let mut socket = UdpSocket::new(stack, &mut rx_meta, &mut rx, &mut tx_meta, &mut tx);
    socket.bind(0).ok()?;
    for server in SERVERS {
        let rng = Rng::new();
        let nonce = u64::from(rng.random()) << 32 | u64::from(rng.random());
        if socket
            .send_to(&request(nonce), (server, PORT))
            .await
            .is_err()
        {
            continue;
        }
        let answer = async {
            let mut packet = [0; PACKET];
            loop {
                if let Ok((length, _)) = socket.recv_from(&mut packet).await {
                    if let Some(time) = unix_time(&packet[..length], nonce) {
                        return time;
                    }
                }
            }
        };
        if let Ok(time) = with_timeout(TIMEOUT, answer).await {
            return Some(time);
        }
    }
    None
}
