use super::*;
use ipnet::Ipv4Net;
use std::net::Ipv4Addr;
use tokio::net::UdpSocket;
fn addresses() -> impl Iterator<Item = if_addrs::Ifv4Addr> {
    if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter(|i| i.is_oper_up())
        .filter_map(|i| match i.addr {
            if_addrs::IfAddr::V4(a) if !a.ip.is_loopback() && !a.ip.is_unspecified() => Some(a),
            _ => None,
        })
}
pub fn interfaces() -> Vec<String> {
    std::iter::once("127.0.0.1".into())
        .chain(addresses().map(|a| a.ip.to_string()))
        .collect()
}
pub async fn discover(s: Arc<Session>) {
    let mut nets = vec![];
    for a in addresses() {
        if !(1..=30).contains(&a.prefixlen) {
            continue;
        }
        if let Some(url) = s
            .urls
            .iter()
            .find(|u| u.starts_with(&format!("http://{}:", a.ip)))
        {
            if let Ok(net) = Ipv4Net::new(a.ip, a.prefixlen) {
                nets.push((net, url.clone()))
            }
        }
    }
    if nets.is_empty() {
        return;
    }
    let Ok(sock) = UdpSocket::bind(("0.0.0.0", 47853)).await else {
        return;
    };
    let name = hostname::get()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut tick = tokio::time::interval(Duration::from_secs(4));
    let mut buf = [0; 1024];
    loop {
        tokio::select! {
            _ = tick.tick() => {
                for (net,url) in &nets {
                    if let Ok(out)=UdpSocket::bind((net.addr(),0)).await {
                        let _=out.set_broadcast(true);
                        let beacon=json!({"Name":name,"ID":s.id,"URL":url});
                        let _=out.send_to(beacon.to_string().as_bytes(),(net.broadcast(),47853)).await;
                    }
                }
            },
            result = sock.recv_from(&mut buf) => {
                let Ok((n,from)) = result else { break };
                let std::net::IpAddr::V4(ip) = from.ip() else { continue };
                if nets.iter().any(|(net,_)|net.contains(&ip)) {
                    accept(&s,ip,&buf[..n]);
                }
            }
        }
    }
}
fn accept(s: &Session, ip: Ipv4Addr, b: &[u8]) -> Option<()> {
    let v: Value = serde_json::from_slice(b).ok()?;
    let id = v["ID"].as_str()?;
    let name = v["Name"].as_str()?;
    let url = v["URL"].as_str()?;
    if id.len() != 32
        || id == s.id
        || name.len() > 255
        || url
            .strip_prefix(&format!("http://{ip}:"))?
            .parse::<u16>()
            .ok()?
            == 0
    {
        return None;
    }
    let mut st = s.state();
    st.peers
        .retain(|_, (t, _)| t.elapsed() < Duration::from_secs(12));
    if st.peers.len() < 64 {
        st.peers.insert(
            id.into(),
            (Instant::now(), json!({"Name":name,"ID":id,"URL":url})),
        );
    }
    Some(())
}
