use std::net::{IpAddr, Ipv4Addr, UdpSocket};

pub fn send_magic_packet(mac: &str, broadcast_ip: &str, port: u16) -> Result<(), String> {
    let mac_bytes = parse_mac(mac)?;
    let mut packet = Vec::with_capacity(102);
    packet.extend_from_slice(&[0xFF; 6]);
    for _ in 0..16 {
        packet.extend_from_slice(&mac_bytes);
    }

    let socket =
        UdpSocket::bind("0.0.0.0:0").map_err(|e| format!("Failed to bind UDP socket: {}", e))?;
    socket
        .set_broadcast(true)
        .map_err(|e| format!("Failed to enable broadcast: {}", e))?;
    socket
        .send_to(&packet, format!("{}:{}", broadcast_ip, port))
        .map_err(|e| format!("Failed to send WoL packet: {}", e))?;
    Ok(())
}

pub fn parse_mac(mac: &str) -> Result<[u8; 6], String> {
    let cleaned = mac.replace([':', '-'], "");
    if cleaned.len() != 12 {
        return Err("MAC address must be 12 hex digits".to_string());
    }
    let mut bytes = [0u8; 6];
    for i in 0..6 {
        let part = &cleaned[i * 2..i * 2 + 2];
        bytes[i] = u8::from_str_radix(part, 16)
            .map_err(|_| "MAC address contains invalid hex".to_string())?;
    }
    Ok(bytes)
}

pub fn detect_tailscale_ip() -> Option<String> {
    let interfaces = local_ip_address::list_afinet_netifas().ok()?;
    interfaces.into_iter().find_map(|(name, ip)| {
        let IpAddr::V4(v4) = ip else {
            return None;
        };
        if is_tailscale_ipv4(v4) || name.to_lowercase().contains("tailscale") {
            Some(v4.to_string())
        } else {
            None
        }
    })
}

pub fn detect_local_ip() -> Option<String> {
    local_ip_address::local_ip().ok().map(|ip| ip.to_string())
}

fn is_tailscale_ipv4(ip: Ipv4Addr) -> bool {
    let octets = ip.octets();
    octets[0] == 100 && (64..=127).contains(&octets[1])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_valid_mac_and_rejects_invalid() {
        assert_eq!(
            parse_mac("aa:bb:cc:dd:ee:ff").unwrap(),
            [0xaa, 0xbb, 0xcc, 0xdd, 0xee, 0xff]
        );
        assert!(parse_mac("not-a-mac").is_err());
    }

    #[test]
    fn detects_tailscale_cgnat_range() {
        assert!(is_tailscale_ipv4(Ipv4Addr::new(100, 100, 1, 2)));
        assert!(!is_tailscale_ipv4(Ipv4Addr::new(192, 168, 1, 2)));
    }
}
