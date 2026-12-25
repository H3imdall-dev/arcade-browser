//! Opening the relay's port on the home router (UPnP IGD), so other browsers can reach this one without the user
//! forwarding it by hand. Only while the relay is on and the user lets it ("Open the port on my router"), only on the
//! local network: found by SSDP (a multicast question on the LAN), then the router's own description and its
//! WANIPConnection (or WANPPPConnection) service, asked by SOAP to forward one TCP port to this computer for an hour
//! at a time (renewed while on; removed when the relay or the box is turned off; a router forgets it after the hour if
//! the browser stops). No other library: these are a few plain HTTP requests to the router.
//!
//! Only answers from private (LAN) addresses are believed, only plain http on the LAN is spoken, and every answer read
//! is bounded in size and time.

use std::io::{Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4, TcpStream, UdpSocket};
use std::time::{Duration, Instant};

/// What the mapping is called on the router's page.
const NAME: &str = "Arcade Browser relay";
/// The most bytes read of any answer.
const MOST: usize = 256 * 1024;

/// The router's port-forwarding service, as found.
#[derive(Clone, Debug, PartialEq)]
pub struct Gateway {
    /// The router's address and the control path of its service.
    pub at: SocketAddrV4,
    pub control: String,
    /// urn:schemas-upnp-org:service:WANIPConnection:1 (or :2, or WANPPPConnection:1).
    pub service: String,
    /// This computer's address on the router's network (the one the port is forwarded to).
    pub local: Ipv4Addr,
}

/// Whether an address is on a home network (the only place a router's answer is believed from).
fn lan(ip: Ipv4Addr) -> bool {
    ip.is_private() || ip.is_link_local()
}

/// This computer's address on the network that leads to the internet (no packet is sent: a UDP socket only picks its
/// route). A computer with several adapters (WSL's or a VPN's besides Wi-Fi) asks its router on this one.
fn home_ip() -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect("8.8.8.8:53").ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if lan(ip) => Some(ip),
        _ => None,
    }
}

/// The router, found on the LAN within `wait`: asked by multicast on the home network's adapter (and the default one),
/// and directly at the usual router addresses of that network (x.x.x.1 and x.x.x.254), which many routers answer too.
pub fn find(wait: Duration) -> Result<Gateway, String> {
    let home = home_ip();
    let sock = match home {
        Some(ip) => UdpSocket::bind((ip, 0)).or_else(|_| UdpSocket::bind("0.0.0.0:0")),
        None => UdpSocket::bind("0.0.0.0:0"),
    }
    .map_err(|e| format!("no UDP socket: {e}"))?;
    let _ = sock.set_read_timeout(Some(Duration::from_millis(400)));
    let _ = sock.set_multicast_ttl_v4(2);
    let mut to: Vec<SocketAddr> = vec!["239.255.255.250:1900".parse().unwrap()];
    if let Some(ip) = home {
        let o = ip.octets();
        for last in [1u8, 254] {
            if o[3] != last {
                to.push(SocketAddr::from((Ipv4Addr::new(o[0], o[1], o[2], last), 1900)));
            }
        }
    }
    for st in ["urn:schemas-upnp-org:device:InternetGatewayDevice:1", "urn:schemas-upnp-org:service:WANIPConnection:1", "urn:schemas-upnp-org:device:InternetGatewayDevice:2"] {
        let q = format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 2\r\nST: {st}\r\n\r\n");
        for t in &to {
            let _ = sock.send_to(q.as_bytes(), t);
        }
    }
    let end = Instant::now() + wait;
    let mut tried: Vec<String> = Vec::new();
    let mut why = "no router answered (UPnP may be off on it)".to_string();
    let mut buf = [0u8; 2048];
    while Instant::now() < end {
        let Ok((n, from)) = sock.recv_from(&mut buf) else { continue };
        let IpAddr::V4(fip) = from.ip() else { continue };
        if !lan(fip) {
            continue;
        }
        let Some(loc) = location(&String::from_utf8_lossy(&buf[..n])) else { continue };
        if tried.contains(&loc) {
            continue;
        }
        tried.push(loc.clone());
        match gateway_at(&loc) {
            Ok(g) => return Ok(g),
            Err(e) => why = e,
        }
    }
    Err(why)
}

/// The LOCATION header of an SSDP answer.
fn location(answer: &str) -> Option<String> {
    if !answer.starts_with("HTTP/1.1 200") && !answer.starts_with("HTTP/1.0 200") && !answer.starts_with("NOTIFY") {
        return None;
    }
    answer.lines().find_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.trim().eq_ignore_ascii_case("location").then(|| v.trim().to_string())
    })
}

/// An http URL on the LAN: (address, path).
fn lan_url(url: &str) -> Option<(SocketAddrV4, String)> {
    let rest = url.strip_prefix("http://")?;
    let (host, path) = match rest.find('/') {
        Some(i) => (&rest[..i], rest[i..].to_string()),
        None => (rest, "/".to_string()),
    };
    let (ip, port) = match host.rsplit_once(':') {
        Some((h, p)) => (h.parse::<Ipv4Addr>().ok()?, p.parse::<u16>().ok()?),
        None => (host.parse::<Ipv4Addr>().ok()?, 80),
    };
    lan(ip).then(|| (SocketAddrV4::new(ip, port), path))
}

/// The forwarding service in a router's description at `loc`.
fn gateway_at(loc: &str) -> Result<Gateway, String> {
    let (at, path) = lan_url(loc).ok_or("the router's description isn't on the local network")?;
    let (code, body) = http(at, "GET", &path, &[], "")?;
    if code != 200 {
        return Err(format!("the router's description answered {code}"));
    }
    let (service, control) = control_of(&body).ok_or("the router has no port-forwarding service (WANIPConnection)")?;
    let (at, control) = if control.starts_with("http://") { lan_url(&control).ok_or("the router's service isn't on the local network")? } else { (at, if control.starts_with('/') { control } else { format!("/{control}") }) };
    let local = local_ip(at).ok_or("couldn't tell this computer's address on the router's network")?;
    Ok(Gateway { at, control, service, local })
}

/// The first WANIPConnection (else WANPPPConnection) service in a description: (its type, its control URL).
fn control_of(xml: &str) -> Option<(String, String)> {
    for want in ["urn:schemas-upnp-org:service:WANIPConnection:", "urn:schemas-upnp-org:service:WANPPPConnection:"] {
        let mut from = 0;
        while let Some(i) = xml[from..].find("<service>").map(|i| i + from) {
            let end = xml[i..].find("</service>").map(|e| e + i)?;
            let s = &xml[i..end];
            if let Some(t) = tag(s, "serviceType").filter(|t| t.starts_with(want)) {
                if let Some(c) = tag(s, "controlURL") {
                    return Some((t, c));
                }
            }
            from = end;
        }
    }
    None
}

fn tag(s: &str, name: &str) -> Option<String> {
    let open = format!("<{name}>");
    let i = s.find(&open)? + open.len();
    let j = s[i..].find(&format!("</{name}>"))? + i;
    Some(s[i..j].trim().to_string())
}

/// This computer's address that reaches `to` (no packet is sent: a UDP socket only picks its route).
fn local_ip(to: SocketAddrV4) -> Option<Ipv4Addr> {
    let s = UdpSocket::bind("0.0.0.0:0").ok()?;
    s.connect(to).ok()?;
    match s.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() => Some(ip),
        _ => None,
    }
}

/// One HTTP/1.1 request to the router (Connection: close): (status, body).
fn http(at: SocketAddrV4, method: &str, path: &str, headers: &[(&str, String)], body: &str) -> Result<(u16, String), String> {
    let mut s = TcpStream::connect_timeout(&SocketAddr::V4(at), Duration::from_secs(3)).map_err(|e| format!("couldn't reach the router: {e}"))?;
    let _ = s.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = s.set_write_timeout(Some(Duration::from_secs(5)));
    let mut req = format!("{method} {path} HTTP/1.1\r\nHost: {at}\r\nConnection: close\r\nUser-Agent: ArcadeBrowser UPnP/1.1\r\n");
    for (k, v) in headers {
        req.push_str(&format!("{k}: {v}\r\n"));
    }
    req.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
    s.write_all(req.as_bytes()).map_err(|e| format!("couldn't ask the router: {e}"))?;
    let mut raw = Vec::new();
    let _ = s.take(MOST as u64).read_to_end(&mut raw);
    parse_http(&raw).ok_or_else(|| "the router's answer couldn't be read".to_string())
}

/// A raw HTTP answer: (status, body), chunked bodies joined.
fn parse_http(raw: &[u8]) -> Option<(u16, String)> {
    let text = String::from_utf8_lossy(raw);
    let (head, body) = text.split_once("\r\n\r\n")?;
    let code: u16 = head.split_whitespace().nth(1)?.parse().ok()?;
    let chunked = head.lines().any(|l| l.split_once(':').is_some_and(|(k, v)| k.trim().eq_ignore_ascii_case("transfer-encoding") && v.to_ascii_lowercase().contains("chunked")));
    if !chunked {
        return Some((code, body.to_string()));
    }
    let (mut out, mut rest) = (String::new(), body);
    while let Some((size, after)) = rest.split_once("\r\n") {
        let n = usize::from_str_radix(size.trim().split(';').next().unwrap_or(""), 16).ok()?;
        if n == 0 || after.len() < n {
            break;
        }
        out.push_str(&after[..n]);
        rest = after[n..].strip_prefix("\r\n").unwrap_or(&after[n..]);
    }
    Some((code, out))
}

/// The SOAP body of one action of `service`.
fn soap_body(service: &str, action: &str, args: &[(&str, String)]) -> String {
    let a: String = args.iter().map(|(k, v)| format!("<{k}>{v}</{k}>")).collect();
    format!("<?xml version=\"1.0\"?><s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:{action} xmlns:u=\"{service}\">{a}</u:{action}></s:Body></s:Envelope>")
}

fn soap(g: &Gateway, action: &str, args: &[(&str, String)]) -> Result<String, String> {
    let body = soap_body(&g.service, action, args);
    let headers = [("Content-Type", "text/xml; charset=\"utf-8\"".to_string()), ("SOAPAction", format!("\"{}#{}\"", g.service, action))];
    let (code, out) = http(g.at, "POST", &g.control, &headers, &body)?;
    if code == 200 {
        return Ok(out);
    }
    Err(match (tag(&out, "errorCode"), tag(&out, "errorDescription")) {
        (Some(c), Some(d)) => format!("the router refused ({c}: {d})"),
        (Some(c), None) => format!("the router refused ({c})"),
        _ => format!("the router answered {code}"),
    })
}

/// Forward TCP `port` on the router to this computer's `port`, for `lease` seconds.
pub fn add(g: &Gateway, port: u16, lease: u32) -> Result<(), String> {
    let args = |lease: u32| {
        vec![
            ("NewRemoteHost", String::new()),
            ("NewExternalPort", port.to_string()),
            ("NewProtocol", "TCP".to_string()),
            ("NewInternalPort", port.to_string()),
            ("NewInternalClient", g.local.to_string()),
            ("NewEnabled", "1".to_string()),
            ("NewPortMappingDescription", NAME.to_string()),
            ("NewLeaseDuration", lease.to_string()),
        ]
    };
    match soap(g, "AddPortMapping", &args(lease)) {
        Ok(_) => Ok(()),
        // 725 OnlyPermanentLeasesSupported: an older router takes no lease; it's removed when the relay is turned off.
        Err(e) if e.contains("725") => soap(g, "AddPortMapping", &args(0)).map(|_| ()),
        Err(e) => Err(e),
    }
}

/// Remove the forward of TCP `port`.
pub fn remove(g: &Gateway, port: u16) -> Result<(), String> {
    soap(g, "DeletePortMapping", &[("NewRemoteHost", String::new()), ("NewExternalPort", port.to_string()), ("NewProtocol", "TCP".to_string())]).map(|_| ())
}

/// The router's own internet address (not shown to the user: whether it's a public one tells whether forwarding can
/// help at all; behind a provider's shared address nothing can).
pub fn external(g: &Gateway) -> Result<Ipv4Addr, String> {
    let out = soap(g, "GetExternalIPAddress", &[])?;
    tag(&out, "NewExternalIPAddress").and_then(|a| a.parse().ok()).ok_or_else(|| "the router didn't say its address".to_string())
}

/// Whether the router's own internet address is a public one (false: the provider shares one address between homes,
/// "carrier-grade NAT", and no forwarding at home can let others in).
pub fn public(ip: Ipv4Addr) -> bool {
    let o = ip.octets();
    !(ip.is_private() || ip.is_loopback() || ip.is_link_local() || ip.is_unspecified() || (o[0] == 100 && (64..128).contains(&o[1])))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_ssdp_answer_gives_its_location() {
        let a = "HTTP/1.1 200 OK\r\nCACHE-CONTROL: max-age=120\r\nST: urn:schemas-upnp-org:device:InternetGatewayDevice:1\r\nLocation: http://192.168.1.1:5000/rootDesc.xml\r\n\r\n";
        assert_eq!(location(a).as_deref(), Some("http://192.168.1.1:5000/rootDesc.xml"));
        assert_eq!(location("M-SEARCH * HTTP/1.1\r\nLOCATION: http://x/\r\n\r\n"), None);
    }

    #[test]
    fn only_lan_urls_are_spoken_to() {
        assert_eq!(lan_url("http://192.168.1.1:5000/rootDesc.xml"), Some((SocketAddrV4::new(Ipv4Addr::new(192, 168, 1, 1), 5000), "/rootDesc.xml".into())));
        assert_eq!(lan_url("http://10.0.0.138/"), Some((SocketAddrV4::new(Ipv4Addr::new(10, 0, 0, 138), 80), "/".into())));
        assert_eq!(lan_url("http://8.8.8.8:80/x"), None, "not a home address");
        assert_eq!(lan_url("https://192.168.1.1/x"), None);
        assert_eq!(lan_url("http://router.local/x"), None, "names aren't looked up");
    }

    #[test]
    fn a_description_gives_its_forwarding_service() {
        let xml = r#"<root><device><serviceList>
          <service><serviceType>urn:schemas-upnp-org:service:Layer3Forwarding:1</serviceType><controlURL>/ctl/L3F</controlURL></service>
          </serviceList><deviceList><device><deviceList><device><serviceList>
          <service><serviceType>urn:schemas-upnp-org:service:WANPPPConnection:1</serviceType><controlURL>/ctl/PPP</controlURL></service>
          <service><serviceType>urn:schemas-upnp-org:service:WANIPConnection:2</serviceType><controlURL>/ctl/IPConn</controlURL></service>
          </serviceList></device></deviceList></device></deviceList></device></root>"#;
        assert_eq!(control_of(xml), Some(("urn:schemas-upnp-org:service:WANIPConnection:2".into(), "/ctl/IPConn".into())));
        let ppp = r#"<service><serviceType>urn:schemas-upnp-org:service:WANPPPConnection:1</serviceType><controlURL>/ctl/PPP</controlURL></service>"#;
        assert_eq!(control_of(ppp), Some(("urn:schemas-upnp-org:service:WANPPPConnection:1".into(), "/ctl/PPP".into())));
        assert_eq!(control_of("<root></root>"), None);
    }

    #[test]
    fn answers_are_read_plain_or_chunked() {
        assert_eq!(parse_http(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\nok"), Some((200, "ok".into())));
        assert_eq!(parse_http(b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n4\r\n<a>x\r\n5\r\n</a>!\r\n0\r\n\r\n"), Some((200, "<a>x</a>!".into())));
        assert_eq!(parse_http(b"garbage"), None);
    }

    #[test]
    fn a_soap_action_names_its_service() {
        let b = soap_body("urn:schemas-upnp-org:service:WANIPConnection:1", "DeletePortMapping", &[("NewExternalPort", "8471".into()), ("NewProtocol", "TCP".into())]);
        assert!(b.contains(r#"<u:DeletePortMapping xmlns:u="urn:schemas-upnp-org:service:WANIPConnection:1"><NewExternalPort>8471</NewExternalPort><NewProtocol>TCP</NewProtocol></u:DeletePortMapping>"#), "{b}");
        let refused = "<s:Fault><detail><UPnPError><errorCode>718</errorCode><errorDescription>ConflictInMappingEntry</errorDescription></UPnPError></detail></s:Fault>";
        assert_eq!(tag(refused, "errorCode").as_deref(), Some("718"));
    }

    #[test]
    fn a_shared_provider_address_isnt_public() {
        assert!(public(Ipv4Addr::new(81, 2, 3, 4)));
        assert!(!public(Ipv4Addr::new(100, 72, 1, 1)), "carrier-grade NAT");
        assert!(!public(Ipv4Addr::new(192, 168, 0, 2)));
        assert!(!public(Ipv4Addr::new(0, 0, 0, 0)));
    }
}
