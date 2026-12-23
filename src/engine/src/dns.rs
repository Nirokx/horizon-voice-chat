//! Where a server address leads: its `_minecraft._tcp` SRV record, asked of the
//! system's DNS servers as the game does before it connects, so the voice goes
//! to the same host.
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(1);
const SRV: u16 = 33;
const IN: u16 = 1;

/// The SRV target of `host` when the port is the default one and `host` is a
/// name with a record; else the host and port as given.
pub fn redirect(host: &str, port: u16) -> (String, u16) {
    let as_given = || (host.to_owned(), port);
    let literal = host.split('%').next().is_some_and(|h| h.parse::<IpAddr>().is_ok());
    if port != 25565 || literal || host == "localhost" {
        return as_given();
    }
    let mut id = [0; 2];
    if getrandom::fill(&mut id).is_err() {
        return as_given();
    }
    let id = u16::from_be_bytes(id);
    let Some(query) = query(id, &format!("_minecraft._tcp.{host}")) else {
        return as_given();
    };
    for server in name_servers() {
        // A server that says nothing usable: ask the next one.
        if let Some(answer) = ask(server, &query).and_then(|reply| answer(id, &reply)) {
            return answer.unwrap_or_else(as_given);
        }
    }
    as_given()
}

#[cfg(unix)]
fn name_servers() -> Vec<SocketAddr> {
    std::fs::read_to_string("/etc/resolv.conf").map(|conf| resolv_conf(&conf)).unwrap_or_default()
}

#[cfg(windows)]
fn name_servers() -> Vec<SocketAddr> {
    let mut servers = Vec::new();
    for adapter in ipconfig::get_adapters().unwrap_or_default() {
        if adapter.oper_status() == ipconfig::OperStatus::IfOperStatusUp {
            // Link-local and site-local servers need a scope the list doesn't have.
            let usable = |ip: &&IpAddr| !matches!(ip, IpAddr::V6(v6) if matches!(v6.segments()[0] & 0xFFC0, 0xFE80 | 0xFEC0));
            servers.extend(adapter.dns_servers().iter().filter(usable).map(|ip| SocketAddr::new(*ip, 53)));
        }
    }
    servers
}

#[cfg(any(unix, test))]
fn resolv_conf(conf: &str) -> Vec<SocketAddr> {
    let server = |line: &str| {
        let mut words = line.split_whitespace();
        (words.next() == Some("nameserver")).then(|| words.next()?.split('%').next()?.parse::<IpAddr>().ok()).flatten()
    };
    conf.lines().filter_map(server).map(|ip| SocketAddr::new(ip, 53)).collect()
}

fn ask(server: SocketAddr, query: &[u8]) -> Option<Vec<u8>> {
    let socket = UdpSocket::bind(if server.is_ipv4() { "0.0.0.0:0" } else { "[::]:0" }).ok()?;
    socket.set_read_timeout(Some(TIMEOUT)).ok()?;
    socket.connect(server).ok()?;
    socket.send(query).ok()?;
    let mut reply = vec![0; 4096];
    let n = socket.recv(&mut reply).ok()?;
    reply.truncate(n);
    Some(reply)
}

/// One recursive question for `name`'s SRV records.
fn query(id: u16, name: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(name.len() + 18);
    for word in [id, 0x0100, 1, 0, 0, 0] {
        out.extend(word.to_be_bytes());
    }
    for label in name.trim_end_matches('.').split('.') {
        let len = u8::try_from(label.len()).ok().filter(|n| (1..=63).contains(n))?;
        out.push(len);
        out.extend(label.as_bytes());
    }
    out.push(0);
    out.extend(SRV.to_be_bytes());
    out.extend(IN.to_be_bytes());
    (out.len() <= 12 + 255 + 4).then_some(out)
}

fn u16_at(msg: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_be_bytes(msg.get(at..at + 2)?.try_into().ok()?))
}

/// The reply's first SRV record; Some(None) when the name has none, and None
/// for a reply that settles nothing.
fn answer(id: u16, msg: &[u8]) -> Option<Option<(String, u16)>> {
    let flags = u16_at(msg, 2)?;
    if u16_at(msg, 0)? != id || flags & 0x8000 == 0 {
        return None;
    }
    match flags & 0xF {
        0 => {}
        // The name doesn't exist.
        3 => return Some(None),
        _ => return None,
    }
    let mut at = 12;
    for _ in 0..u16_at(msg, 4)? {
        at = name(msg, at)?.1 + 4;
    }
    for _ in 0..u16_at(msg, 6)? {
        at = name(msg, at)?.1;
        let (kind, len) = (u16_at(msg, at)?, usize::from(u16_at(msg, at + 8)?));
        at += 10;
        if kind == SRV {
            // Priority and weight, then the port and the target.
            return Some(Some((name(msg, at + 6)?.0, u16_at(msg, at + 4)?)));
        }
        at += len;
    }
    Some(None)
}

/// The name at `at`, following compression, and where the message goes on.
fn name(msg: &[u8], mut at: usize) -> Option<(String, usize)> {
    let mut out = String::new();
    let mut end = None;
    // As many steps as a name can have labels, so pointers can't loop.
    for _ in 0..128 {
        let len = usize::from(*msg.get(at)?);
        match len {
            0 => return Some((out, end.unwrap_or(at + 1))),
            1..=63 => {
                if !out.is_empty() {
                    out.push('.');
                }
                out.push_str(std::str::from_utf8(msg.get(at + 1..at + 1 + len)?).ok()?);
                at += 1 + len;
            }
            0xC0.. => {
                end.get_or_insert(at + 2);
                at = usize::from(u16_at(msg, at)? & 0x3FFF);
            }
            _ => return None,
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reply(id: u16, code: u16, records: &[(u16, &str)]) -> Vec<u8> {
        let mut msg = query(id, "_minecraft._tcp.example.net").unwrap();
        msg[2..4].copy_from_slice(&(0x8180 | code).to_be_bytes());
        msg[6..8].copy_from_slice(&(records.len() as u16).to_be_bytes());
        for (port, target) in records {
            // The owner is the question's name, by pointer.
            msg.extend([0xC0, 12]);
            msg.extend([&SRV.to_be_bytes()[..], &IN.to_be_bytes(), &[0; 4]].concat());
            // `<target>.example.net`, whose tail points into the question.
            let data = [&[0, 5, 0, 0][..], &port.to_be_bytes(), &[target.len() as u8], target.as_bytes(), &[0xC0, 28]].concat();
            msg.extend((data.len() as u16).to_be_bytes());
            msg.extend(data);
        }
        msg
    }

    #[test]
    fn the_first_record_is_where_the_server_is() {
        let msg = reply(7, 0, &[(25570, "node1"), (25571, "node2")]);
        assert_eq!(answer(7, &msg), Some(Some(("node1.example.net".into(), 25570))));
        assert_eq!(answer(8, &msg), None, "another question's reply");
        assert_eq!(answer(7, &msg[..msg.len() - 20]).flatten().map(|(_, p)| p), Some(25570));
    }

    #[test]
    fn no_record_keeps_the_address_and_a_failure_asks_on() {
        assert_eq!(answer(7, &reply(7, 0, &[])), Some(None));
        assert_eq!(answer(7, &reply(7, 3, &[])), Some(None));
        assert_eq!(answer(7, &reply(7, 2, &[])), None);
        // A name that points at itself.
        let mut looped = reply(7, 0, &[(1, "a")]);
        let owner = looped.len() - (2 + 10 + 6 + 4);
        looped[owner..owner + 2].copy_from_slice(&(0xC000 | owner as u16).to_be_bytes());
        assert_eq!(answer(7, &looped), None);
    }

    #[test]
    fn addresses_and_other_ports_are_not_looked_up() {
        assert_eq!(redirect("127.0.0.1", 25565), ("127.0.0.1".into(), 25565));
        assert_eq!(redirect("::1", 25565), ("::1".into(), 25565));
        assert_eq!(redirect("localhost", 25565), ("localhost".into(), 25565));
        assert_eq!(redirect("example.net", 25566), ("example.net".into(), 25566));
    }

    #[test]
    fn reads_the_name_servers_in_order() {
        let conf = "# nameserver 9.9.9.9\nsearch lan\nnameserver 127.0.0.53\nnameserver fe80::1%eth0\nnameservers 1.1.1.1\n";
        let want: Vec<SocketAddr> = vec!["127.0.0.53:53".parse().unwrap(), "[fe80::1]:53".parse().unwrap()];
        assert_eq!(resolv_conf(conf), want);
    }
}
