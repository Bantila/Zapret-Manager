use super::{Core, Node};
use crate::Result;
use base64::prelude::*;
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use std::collections::HashMap;
use url::Url;

pub(super) fn b64(s: &str) -> Option<String> {
    let s = s.trim_end_matches('=');
    let bytes = BASE64_STANDARD_NO_PAD
        .decode(s)
        .or_else(|_| BASE64_URL_SAFE_NO_PAD.decode(s))
        .ok()?;
    String::from_utf8(bytes).ok()
}
fn decode(s: &str) -> String {
    percent_decode_str(s).decode_utf8_lossy().into_owned()
}
pub(super) fn label(s: &str) -> String {
    s.trim()
        .chars()
        .filter(|c| !c.is_control() && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
        .take(96)
        .collect()
}
fn string(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
fn arr(s: &str) -> Vec<&str> {
    s.split(',')
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .collect()
}
fn number(v: &Value) -> Option<u16> {
    v.as_u64()
        .and_then(|n| n.try_into().ok())
        .or_else(|| string(v).parse().ok())
        .filter(|n| *n != 0)
}

// Never pass an entire subscription configuration to a core, even for JSON imports.
fn restricted(v: &Value) -> bool {
    match v {
        Value::Array(a) => a.iter().any(restricted),
        Value::Object(o) => o.iter().any(|(key, x)| {
            let k = key.to_ascii_lowercase();
            matches!(
                k.as_str(),
                "masterkeylog"
                    | "certificates"
                    | "certificate"
                    | "certificatefile"
                    | "keyfile"
                    | "private-key"
                    | "sockopt"
                    | "echsockopt"
                    | "dialerproxy"
                    | "dialer-proxy"
                    | "proxysettings"
                    | "masquerade"
                    | "file"
                    | "interface-name"
                    | "routing-mark"
                    | "sendthrough"
                    | "reverse"
            ) || (k == "allowinsecure" && x != false)
                || (k == "service" && string(x).eq_ignore_ascii_case("local"))
                || restricted(x)
        }),
        _ => false,
    }
}
fn network(s: &str) -> Option<&str> {
    Some(match s {
        "" | "tcp" | "raw" => "tcp",
        "websocket" | "ws" => "ws",
        "xhttp" | "splithttp" => "xhttp",
        "kcp" | "mkcp" => "kcp",
        "grpc" | "httpupgrade" | "hysteria" | "xdrive" => s,
        _ => return None,
    })
}
fn xray(v: &Value, name: &str) -> Option<Node> {
    let protocol = match string(&v["protocol"]) {
        "vless" => "VLESS",
        "socks" => "SOCKS5",
        "shadowsocks" => "Shadowsocks",
        "hysteria" => "Hysteria 2",
        _ => return None,
    };
    let settings = &v["settings"];
    let remote = if settings["address"].is_string() {
        settings
    } else if protocol == "VLESS" {
        &settings["vnext"][0]
    } else {
        &settings["servers"][0]
    };
    let host = remote["address"].as_str()?;
    let port = number(&remote["port"])?;
    if protocol == "VLESS"
        && string(&remote["id"]).is_empty()
        && string(&remote["users"][0]["id"]).is_empty()
    {
        return None;
    }
    let mut outbound = json!({"protocol":v["protocol"],"settings":settings});
    let stream = &v["streamSettings"];
    if stream.is_object() {
        outbound["streamSettings"] = stream.clone()
    }
    let net = network(
        stream["method"]
            .as_str()
            .unwrap_or(string(&stream["network"])),
    )?;
    let security = string(&stream["security"]);
    if !matches!(security, "" | "none" | "tls" | "reality")
        || (security == "reality" && !matches!(net, "tcp" | "grpc" | "xhttp"))
        || (net == "hysteria" && security != "tls")
    {
        return None;
    }
    if net == "xdrive" {
        let account = if remote["id"].is_string() {
            remote
        } else {
            &remote["users"][0]
        };
        if protocol != "VLESS"
            || matches!(string(&account["encryption"]), "" | "none")
            || !string(&account["flow"]).is_empty()
        {
            return None;
        }
        outbound["mux"] = json!({"enabled":true});
    }
    let mut transport = net.to_uppercase();
    if matches!(security, "tls" | "reality") {
        transport += &format!(" · {}", security.to_uppercase())
    }
    if net == "xhttp"
        && let Some(mode) = stream["xhttpSettings"]["mode"].as_str()
    {
        transport += &format!(" · {mode}")
    }
    Node::new(Core::Xray, name, protocol, host, port, &transport, outbound)
}
impl Node {
    fn new(
        core: Core,
        name: &str,
        protocol: &str,
        host: &str,
        port: u16,
        transport: &str,
        outbound: Value,
    ) -> Option<Self> {
        if host.is_empty()
            || host.len() > 255
            || host.contains(['@', '/', '\\', '?', '#'])
            || host.chars().any(|c| c.is_control() || c.is_whitespace())
            || restricted(&outbound)
        {
            return None;
        }
        let mut name = label(name);
        if name.is_empty() {
            name = host.to_owned()
        }
        Some(Self {
            key: uuid::Uuid::new_v4().to_string(),
            core,
            name,
            protocol: protocol.into(),
            host: host.to_owned(),
            port,
            transport: label(transport),
            outbound,
        })
    }
}
fn clash(v: &Value) -> Option<Node> {
    let kind = string(&v["type"]);
    let protocol = match kind {
        "vless" => "VLESS",
        "ss" => "Shadowsocks",
        "socks5" => "SOCKS5",
        "hysteria" => "Hysteria",
        "hysteria2" => "Hysteria 2",
        _ => return None,
    };
    let host = v["server"].as_str()?;
    let port = number(&v["port"])?;
    let mut out = json!({"name":"selected","type":kind,"server":host,"port":port});
    let mut transport = match kind {
        "vless" => {
            if string(&v["uuid"]).is_empty() {
                return None;
            }
            match string(&v["network"]) {
                "" | "tcp" => "TCP".into(),
                n @ ("http" | "h2" | "grpc" | "ws" | "xhttp") => n.to_uppercase(),
                _ => return None,
            }
        }
        "ss" => {
            if string(&v["cipher"]).is_empty() || v["password"].is_null() {
                return None;
            }
            match string(&v["plugin"]) {
                "" => "TCP / UDP".into(),
                p @ ("obfs" | "v2ray-plugin" | "gost-plugin" | "shadow-tls" | "restls"
                | "kcptun" | "jls") => p.into(),
                _ => return None,
            }
        }
        "hysteria2" => {
            if string(&v["password"]).is_empty() {
                return None;
            }
            if v["realm-opts"]["enable"] == true {
                if !string(&v["realm-opts"]["server-url"]).starts_with("https://") {
                    return None;
                }
                "QUIC · Realm".to_owned()
            } else {
                "QUIC".to_owned()
            }
        }
        "hysteria" => match string(&v["protocol"]) {
            "" | "udp" => "UDP".into(),
            "wechat-video" => "wechat-video".into(),
            _ => return None,
        },
        _ => "TCP / UDP".into(),
    };
    for key in [
        "udp",
        "tls",
        "username",
        "password",
        "cipher",
        "plugin",
        "plugin-opts",
        "udp-over-tcp",
        "udp-over-tcp-version",
        "smux",
        "network",
        "uuid",
        "encryption",
        "flow",
        "packet-encoding",
        "http-opts",
        "h2-opts",
        "ws-opts",
        "grpc-opts",
        "xhttp-opts",
        "reality-opts",
        "servername",
        "client-fingerprint",
        "fingerprint",
        "sni",
        "skip-cert-verify",
        "alpn",
        "ech-opts",
        "ports",
        "hop-interval",
        "auth",
        "auth-str",
        "obfs",
        "obfs-password",
        "obfs-min-packet-size",
        "obfs-max-packet-size",
        "protocol",
        "up",
        "down",
        "recv-window-conn",
        "recv-window",
        "disable-mtu-discovery",
        "fast-open",
        "tfo",
        "mptcp",
        "realm-opts",
        "bbr-profile",
        "udp-mtu",
        "handshake-timeout",
        "cwnd",
        "initial-stream-receive-window",
        "max-stream-receive-window",
        "initial-connection-receive-window",
        "max-connection-receive-window",
        "name-cert-verify",
        "shadow-tls-opts",
        "restls-opts",
        "jls-opts",
        "xudp",
        "packet-addr",
    ] {
        if !v[key].is_null() {
            out[key] = v[key].clone()
        }
    }
    if v["reality-opts"].is_object() {
        transport += " · REALITY"
    } else if v["tls"] == true {
        transport += " · TLS"
    }
    if !matches!(v["skip-cert-verify"], Value::Null | Value::Bool(false))
        || v["realm-opts"]["skip-cert-verify"] == true
        || v["plugin-opts"]["skip-cert-verify"] == true
    {
        transport += " · без проверки TLS"
    }
    Node::new(
        Core::Mihomo,
        string(&v["name"]),
        protocol,
        host,
        port,
        &transport,
        out,
    )
}

type Query = HashMap<String, String>;
fn stream(q: &Query) -> Option<Value> {
    let get = |key: &str| q.get(key).map_or("", String::as_str);
    let net = network(get("type"))?;
    let sec = get("security");
    let host = get("host");
    let path = get("path");
    let mut v = json!({"network":net,"security":sec});
    let fp = get("fp");
    if sec == "tls" {
        if matches!(get("allowInsecure"), "1" | "true") {
            return None;
        }
        let mut tls = json!({"serverName":get("sni"),"fingerprint":fp});
        if !get("alpn").is_empty() {
            tls["alpn"] = json!(arr(get("alpn")))
        }
        for (src, dst) in [
            ("pcs", "pinnedPeerCertSha256"),
            ("vcn", "verifyPeerCertByName"),
            ("ech", "echConfigList"),
        ] {
            if let Some(s) = q.get(src) {
                tls[dst] = json!(s)
            }
        }
        v["tlsSettings"] = tls;
    } else if sec == "reality" {
        if get("pbk").is_empty() {
            return None;
        }
        v["realitySettings"] = json!({"serverName":get("sni"),"fingerprint":if fp.is_empty(){"chrome"}else{fp},
            "password":get("pbk"),"shortId":get("sid"),"spiderX":get("spx"),"mldsa65Verify":get("pqv")})
    }
    let hdr = get("headerType");
    match net {
        "tcp" if hdr == "http" => {
            let mut request = json!({"path":if path.is_empty(){vec!["/"]}else{arr(path)}});
            if !host.is_empty() {
                request["headers"] = json!({"Host":arr(host)})
            }
            v["tcpSettings"] = json!({"header":{"type":"http","request":request}})
        }
        "tcp" if !matches!(hdr, "" | "none") => return None,
        "ws" | "httpupgrade" => v[format!("{net}Settings")] = json!({"host":host,"path":path}),
        "grpc" => {
            v["grpcSettings"] = json!({"serviceName":get("serviceName"),"authority":get("authority"),"multiMode":get("mode")=="multi"})
        }
        "xhttp" => {
            let mode = match get("mode") {
                "" => "auto",
                m @ ("auto" | "stream-one" | "stream-up" | "packet-up") => m,
                _ => return None,
            };
            let mut x = json!({"host":host,"path":path,"mode":mode});
            if !get("extra").is_empty() {
                let extra: Value = serde_json::from_str(get("extra")).ok()?;
                extra.as_object()?;
                x["extra"] = extra
            }
            v["xhttpSettings"] = x
        }
        "kcp" => {
            let mut masks = vec![];
            if !matches!(hdr, "" | "none") {
                masks.push(json!({"type":"mkcp-legacy","settings":{"header":hdr}}))
            }
            masks.push(json!({"type":"mkcp-legacy","settings":{"value":get("seed")}}));
            v["finalmask"] = json!({"udp":masks});
            v["kcpSettings"] = json!({})
        }
        "hysteria" => v["hysteriaSettings"] = json!({"version":2,"auth":get("auth")}),
        "xdrive" => v["xdriveSettings"] = serde_json::from_str(get("extra")).ok()?,
        _ => {}
    }
    if let Some(mask) = q.get("fm") {
        v["finalmask"] = serde_json::from_str(mask).ok()?
    }
    Some(v)
}
fn plugin(raw: &str, v: &mut Value) -> Option<()> {
    let mut parts = raw.split(';');
    let kind = match parts.next()? {
        "obfs-local" | "simple-obfs" => "obfs",
        p => p,
    };
    let mut options = json!({});
    if kind == "v2ray-plugin" {
        options["mode"] = json!("websocket")
    }
    for item in parts.filter(|x| !x.is_empty()) {
        let (key, value) = item.split_once('=').unwrap_or((item, "true"));
        let key = match key {
            "obfs" => "mode",
            "obfs-host" => "host",
            other => other,
        };
        options[key] = match value {
            "true" => json!(true),
            "false" => json!(false),
            _ => json!(value),
        };
    }
    v["plugin"] = json!(kind);
    v["plugin-opts"] = options;
    Some(())
}
fn split(s: &str, delim: char) -> (&str, &str) {
    s.split_once(delim).unwrap_or((s, ""))
}
fn uri(line: &str) -> Option<Node> {
    let (kind, rest) = line.split_once("://")?;
    let kind = kind.to_ascii_lowercase();
    let kind = kind.as_str();
    let (rest, tag) = split(rest, '#');
    let name = decode(&tag.replace('+', " "));
    let (authority, query) = split(rest, '?');
    let q: Query = url::form_urlencoded::parse(query.as_bytes())
        .into_owned()
        .collect();
    let get = |key: &str| q.get(key).map_or("", String::as_str);
    let legacy;
    let authority = if !authority.contains('@')
        && matches!(kind, "ss" | "socks" | "socks5" | "socks5h")
        && !authority.contains(':')
    {
        legacy = b64(authority)?;
        &legacy
    } else {
        authority
    };
    let (user, endpoint) = authority.rsplit_once('@').unwrap_or(("", authority));
    let auth = decode(user);
    let (endpoint, realm_id) = split(endpoint, '/');
    let realm = matches!(kind, "hysteria2+realm" | "hy2+realm");
    let hy = realm || matches!(kind, "hy2" | "hysteria2" | "hysteria");
    let mut ports = get("mport");
    let endpoint = if hy
        && let Some((server, p)) = endpoint.rsplit_once(':')
        && p.contains([',', '-'])
    {
        ports = p;
        format!("{server}:{}", p.split([',', '-']).next()?)
    } else {
        endpoint.to_owned()
    };
    let url = Url::parse(&format!("proxy://{endpoint}")).ok()?;
    let host = url.host_str()?.trim_matches(['[', ']']);
    let port = url.port().or(if hy { Some(443) } else { None })?;
    if port == 0 {
        return None;
    }
    let mut v = json!({"name":name,"server":host,"port":port,"udp":true});
    if hy {
        let v2 = kind != "hysteria";
        if !ports.is_empty() {
            v["ports"] = json!(ports)
        }
        v["type"] = json!(if v2 { "hysteria2" } else { "hysteria" });
        v["sni"] = json!(q.get("sni").map_or(get("peer"), String::as_str));
        v["skip-cert-verify"] = json!(matches!(get("insecure"), "true" | "1"));
        if !get("alpn").is_empty() {
            v["alpn"] = json!(arr(get("alpn")))
        }
        if !get("pinSHA256").is_empty() {
            v["fingerprint"] = json!(get("pinSHA256"))
        }
        if v2 {
            v["password"] = json!(if realm || auth.is_empty() {
                get("auth")
            } else {
                &auth
            });
            if realm {
                if auth.is_empty() || realm_id.is_empty() || !ports.is_empty() {
                    return None;
                }
                let stun: Vec<_> = url::form_urlencoded::parse(query.as_bytes())
                    .filter(|(k, _)| k == "stun")
                    .map(|(_, v)| v.into_owned())
                    .collect();
                v["realm-opts"] = json!({"enable":true,"server-url":format!("https://{endpoint}"),"token":auth,"realm-id":decode(realm_id),"stun-servers":stun});
            }
            for key in [
                "obfs",
                "obfs-password",
                "up",
                "down",
                "hop-interval",
                "obfs-min-packet-size",
                "obfs-max-packet-size",
            ] {
                if let Some(x) = q.get(key) {
                    v[key] = json!(x)
                }
            }
        } else {
            v["auth-str"] = json!(q.get("auth").unwrap_or(&auth));
            v["protocol"] = json!(get("protocol"));
            v["obfs"] = json!(q.get("obfsParam").map_or(get("obfs"), String::as_str));
            for (key, short) in [("up", "upmbps"), ("down", "downmbps")] {
                v[key] = json!(q.get(short).or(q.get(key)).map_or("100", String::as_str))
            }
        }
        return clash(&v);
    }
    let mut settings = json!({"address":host,"port":port});
    let proto = match kind {
        "vless" => {
            if matches!(get("type"), "h2" | "http") {
                let net = get("type");
                v["type"] = json!("vless");
                v["uuid"] = json!(auth);
                v["network"] = json!(net);
                v["tls"] = json!(get("security") == "tls");
                if !matches!(get("security"), "" | "none" | "tls") {
                    return None;
                }
                v["servername"] = json!(get("sni"));
                v["flow"] = json!(get("flow"));
                v["client-fingerprint"] = json!(get("fp"));
                v["encryption"] = json!(get("encryption"));
                if !get("alpn").is_empty() {
                    v["alpn"] = json!(arr(get("alpn")))
                }
                let path = if get("path").is_empty() {
                    "/"
                } else {
                    get("path")
                };
                v[format!("{net}-opts")] = if net == "h2" {
                    json!({"host":arr(get("host")),"path":path})
                } else {
                    json!({"headers":{"Host":arr(get("host"))},"path":[path]})
                };
                return clash(&v);
            }
            settings["id"] = json!(auth);
            settings["flow"] = json!(get("flow"));
            settings["encryption"] = json!(q.get("encryption").map_or("none", String::as_str));
            "vless"
        }
        "socks5" | "socks" | "socks5h" | "ss" => {
            let auth = if !auth.is_empty() && !auth.contains(':') {
                b64(&auth)?
            } else {
                auth
            };
            let (user, pass) = split(&auth, ':');
            if kind == "ss" {
                if user.is_empty() || pass.is_empty() {
                    return None;
                }
                if matches!(get("type"), "" | "tcp" | "raw")
                    && matches!(get("security"), "" | "none")
                    && !q.contains_key("headerType")
                {
                    v["type"] = json!("ss");
                    v["cipher"] = json!(user);
                    v["password"] = json!(pass);
                    if !get("plugin").is_empty() {
                        plugin(get("plugin"), &mut v)?
                    }
                    return clash(&v);
                }
                if !get("plugin").is_empty() {
                    return None;
                }
                settings["method"] = json!(user);
                settings["password"] = json!(pass);
                "shadowsocks"
            } else {
                settings["user"] = json!(user);
                settings["pass"] = json!(pass);
                "socks"
            }
        }
        _ => return None,
    };
    xray(
        &json!({"protocol":proto,"settings":settings,"streamSettings":stream(&q)?}),
        &name,
    )
}

fn objects(v: &Value, out: &mut Vec<Option<Node>>) {
    if let Some(list) = v.as_array() {
        for item in list {
            objects(item, out)
        }
    } else if let Some(list) = v["proxies"].as_array() {
        out.extend(list.iter().map(clash))
    } else if let Some(list) = v["outbounds"].as_array() {
        for item in list {
            if matches!(string(&item["protocol"]), "freedom" | "blackhole" | "dns") {
                continue;
            }
            let name = v["remarks"].as_str().unwrap_or(string(&item["tag"]));
            out.push(xray(item, name))
        }
    } else if v["protocol"].is_string() && v["settings"].is_object() {
        out.push(xray(v, string(&v["tag"])))
    } else {
        out.push(clash(v))
    }
}
pub(super) fn parse(text: &str) -> Result<(Vec<Node>, usize)> {
    let text = text.trim_start_matches('\u{feff}').trim();
    let decoded;
    let text = if !text.contains(':') && !text.starts_with(['[', '{']) {
        decoded = b64(&text.split_whitespace().collect::<String>())
            .ok_or("Не удалось прочитать Base64")?;
        decoded.trim_start_matches('\u{feff}').trim()
    } else {
        text
    };
    let mut out = vec![];
    if text.starts_with(['[', '{']) || text.lines().any(|l| l.trim_start().starts_with("proxies:"))
    {
        let value: Value = serde_json::from_str(text)
            .or_else(|_| serde_yaml_ng::from_str(text))
            .map_err(|_| "Некорректный JSON или YAML")?;
        objects(&value, &mut out)
    } else {
        for line in text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty() && !l.starts_with('#'))
        {
            if out.len() >= 10000 {
                return Err("В списке больше 10 000 строк".into());
            }
            out.push(uri(line));
        }
    }
    let count = out.len();
    let nodes: Vec<_> = out.into_iter().flatten().collect();
    if nodes.is_empty() {
        if text.contains("faketcp") {
            return Err(
                "Hysteria FakeTCP недоступен в Windows. Используйте UDP или WeChat Video.".into(),
            );
        }
        if text.contains("type=quic") {
            return Err("Устаревший транспорт QUIC удалён из Xray. Запросите у провайдера профиль XHTTP с HTTP/3.".into());
        }
        return Err("Нет подходящих серверов. Проверьте формат, протокол и транспорт.".into());
    }
    if nodes.len() > 3000 {
        return Err("Слишком много серверов в одном источнике (максимум 3000)".into());
    }
    let skipped = count - nodes.len();
    Ok((nodes, skipped))
}
