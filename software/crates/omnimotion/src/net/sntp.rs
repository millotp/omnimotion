//! The packets of the simple network time protocol.

pub const PACKET: usize = 48;
/// Seconds from NTP's 1900 to Unix's 1970.
const UNIX_ERA: u64 = 2_208_988_800;

/// Asks a time server. `nonce` comes back in its answer.
pub fn request(nonce: u64) -> [u8; PACKET] {
    let mut packet = [0; PACKET];
    // Version 4, client.
    packet[0] = 0x23;
    packet[40..].copy_from_slice(&nonce.to_be_bytes());
    packet
}

/// The Unix time in seconds of the answer to `request(nonce)`, or `None` for any other packet.
pub fn unix_time(packet: &[u8], nonce: u64) -> Option<u64> {
    let packet: &[u8; PACKET] = packet.get(..PACKET)?.try_into().ok()?;
    let server = packet[0] & 0x07 == 4;
    let synchronised = packet[0] >> 6 != 3 && (1..16).contains(&packet[1]);
    if !server || !synchronised || packet[24..32] != nonce.to_be_bytes() {
        return None;
    }
    let seconds = u64::from(u32::from_be_bytes([
        packet[40], packet[41], packet[42], packet[43],
    ]));
    // The count starts again in 2036: a time before 1970 is of the next era.
    Some(if seconds < UNIX_ERA {
        seconds + (1 << 32) - UNIX_ERA
    } else {
        seconds - UNIX_ERA
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn answer(seconds: u32) -> [u8; PACKET] {
        let mut packet = [0; PACKET];
        packet[0] = 0x24;
        packet[1] = 3;
        packet[24..32].copy_from_slice(&7u64.to_be_bytes());
        packet[40..44].copy_from_slice(&seconds.to_be_bytes());
        packet
    }

    #[test]
    fn reads_the_time_through_2036() {
        assert_eq!(unix_time(&answer(3_976_214_400), 7), Some(1_767_225_600));
        assert_eq!(unix_time(&answer(0), 7), Some(2_085_978_496));
    }

    #[test]
    fn refuses_what_is_not_the_answer() {
        let good = answer(3_976_214_400);
        assert_eq!(unix_time(&good, 8), None);
        assert_eq!(unix_time(&good[..47], 7), None);
        let mut lost = good;
        lost[0] = 0xE4;
        assert_eq!(unix_time(&lost, 7), None);
        assert_eq!(unix_time(&request(7), 7), None);
    }
}
