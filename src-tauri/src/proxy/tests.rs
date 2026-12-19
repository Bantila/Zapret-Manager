use super::*;
use base64::prelude::*;
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    process::Stdio,
    thread,
    time::Duration,
};

pub(super) struct TestDir(PathBuf);
impl std::ops::Deref for TestDir {
    type Target = Path;
    fn deref(&self) -> &Path {
        &self.0
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
pub(super) fn test_dir() -> TestDir {
    let dir = std::env::temp_dir().join(format!(
        "zm-client-{}-{}-{}",
        std::process::id(),
        crate::now(),
        std::thread::current().name().unwrap().replace(':', "_")
    ));
    fs::create_dir(&dir).unwrap();
    TestDir(dir)
}
fn request(v: Value) -> Request {
    serde_json::from_value(v).unwrap()
}
fn listener() -> TcpListener {
    TcpListener::bind("127.0.0.1:0").unwrap()
}
fn port() -> u16 {
    listener().local_addr().unwrap().port()
}

fn rule(kind: &str, values: &str, target: &str) -> Value {
    json!({"enabled":true,"name":kind,"kind":kind,"values":values,"target":target})
}
#[test]
fn routing_catalog_and_tester() {
    let dir = test_dir();
    let mut client = Client::default();
    let state = crate::Shared::default();
    let mut route = |r: Value| client.route(&dir, &state, serde_json::from_value(r).unwrap());
    let load = route(json!({"action":"load"})).unwrap();
    assert_eq!(load["geosite"].as_array().unwrap().len(), 1570);
    assert_eq!(load["geoip"].as_array().unwrap().len(), 22);
    let book = json!({"selected":0,"profiles":[{"name":"Demo","port":port(),"tun":true,"strategy":"General","fallback":"direct",
        "rules":[rule("process","Discord.exe","zapret"),rule("exact","store.example.org","direct"),rule("domain","example.org","block"),
        rule("geosite","youtube\ndiscord\nopenai","zapret"),rule("geoip","telegram","block"),rule("ip","2001:db8::/32","block"),
        rule("geosite","category-ru\ntld-ru\nlocated-in-ru\navailable-only-in-ru","direct"),
        rule("geosite","category-ai-!cn\ncategory-ai-cn\ncategory-ai-ru","block"),
        rule("geosite","category-games\nsteam\nriot\nroblox","zapret")]}]});
    for (host, app, want) in [
        ("youtube.com", "", "zapret"),
        ("www.youtube.com", "", "zapret"),
        ("chatgpt.com", "", "zapret"),
        ("store.steampowered.com", "", "zapret"),
        ("claude.ai", "", "block"),
        ("discord.com", "", "zapret"),
        ("store.example.org", "", "direct"),
        ("test.example.org", "", "block"),
        ("notexample.org", "", "direct"),
        ("example.org", "Discord.exe", "zapret"),
        ("2001:db8::2", "", "block"),
        ("149.154.167.51", "", "block"),
    ] {
        let r=route(json!({"action":"test","book":book,"probe":{"host":host,"app":app,"network":"tcp","port":443}})).unwrap();
        assert_eq!(r["target"], want, "{host} {app}")
    }
    let rev = route(json!({"action":"save","book":book,"revision":load["revision"]})).unwrap();
    assert_eq!(
        route(json!({"action":"load"})).unwrap()["book"],
        json!(serde_json::from_value::<routes::Book>(book.clone()).unwrap())
    );
    assert!(route(json!({"action":"save","book":book,"revision":"stale"})).is_err());
    route(json!({"action":"verify","book":book,"revision":rev})).unwrap();
}

#[test]
fn routing_windows_queries() {
    let state = router::network().unwrap();
    assert!(state["adapter"].is_string() && state["conflicts"].is_array());
    eprintln!(
        "Detected {} conflicting tunnel interfaces",
        state["conflicts"].as_array().unwrap().len()
    );
    assert!(router::apps().unwrap().is_array())
}
#[test]
fn routing_reorder_and_engines() {
    let dir = test_dir();
    let data = "socks5://host:1080#first\nhy2://password@localhost:443?sni=example.org\nss://aes-128-gcm:secret@localhost:443\nhysteria://localhost:443?auth=pass";
    let src = Source::create(1, "demo", data).unwrap();
    let mut new = Source::create(
        1,
        "demo",
        &data.lines().rev().collect::<Vec<_>>().join("\n"),
    )
    .unwrap();
    new.reconcile(&src);
    assert_eq!(src.nodes[0].key, new.nodes[3].key);
    assert_eq!(src.nodes[2].key, new.nodes[1].key);
    assert!(matches!(router::preferred(&new.nodes[0]), Core::Mihomo));
    assert!(
        new.nodes[1..]
            .iter()
            .all(|n| matches!(router::preferred(n), Core::Xray))
    );
    let rules: Vec<_> = new
        .nodes
        .iter()
        .enumerate()
        .map(|(i, n)| rule("domain", &format!("site{i}.example.org"), &n.key))
        .collect();
    let profile=serde_json::from_value(json!({"name":"Mixed","tun":true,"port":port(),"strategy":"General","fallback":"direct","rules":rules})).unwrap();
    let db = Library {
        sources: vec![new],
        ..Default::default()
    };
    assert_eq!(router::verify(&dir, &profile, &db).unwrap()["cores"], 2);
}
fn probe_domain(local: u16, domain: &str, server: &TcpListener) {
    let mut client = TcpStream::connect(("127.0.0.1", local)).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    client.write_all(&[5, 1, 0]).unwrap();
    let mut hello = [0; 2];
    client.read_exact(&mut hello).unwrap();
    assert_eq!(hello, [5, 0]);
    let mut msg = vec![5, 1, 0, 3, domain.len() as u8];
    msg.extend_from_slice(domain.as_bytes());
    msg.extend_from_slice(&[1, 187]);
    client.write_all(&msg).unwrap();
    client.write_all(b"ping").unwrap();
    server.set_nonblocking(true).unwrap();
    for _ in 0..100 {
        if let Ok((mut remote, _)) = server.accept() {
            remote.set_nonblocking(false).unwrap();
            remote
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut handshake = [0; 2];
            remote.read_exact(&mut handshake).unwrap();
            assert_eq!(handshake[0], 5);
            remote
                .read_exact(&mut vec![0; handshake[1] as usize])
                .unwrap();
            remote.write_all(&[5, 0]).unwrap();
            let mut sent = vec![0; msg.len()];
            remote.read_exact(&mut sent).unwrap();
            assert_eq!(sent, msg);
            remote.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 1]).unwrap();
            return;
        }
        thread::sleep(Duration::from_millis(30))
    }
    panic!("{domain} never reached expected upstream")
}
#[test]
fn routing_real_split() {
    let dir = test_dir();
    let (a, b) = (listener(), listener());
    let src = Source::create(
        1,
        "local",
        &format!(
            "socks5://{}\nsocks5://{}",
            a.local_addr().unwrap(),
            b.local_addr().unwrap()
        ),
    )
    .unwrap();
    let local = port();
    let p=serde_json::from_value(json!({"name":"Local","port":local,"tun":false,"strategy":"General","fallback":"direct",
        "rules":[rule("exact","special.example.org",&src.nodes[0].key),rule("domain","example.org",&src.nodes[1].key),rule("geosite","youtube",&src.nodes[0].key)]})).unwrap();
    let db = Library {
        sources: vec![src],
        ..Default::default()
    };
    let session = router::launch(&dir, &p, &db).unwrap();
    probe_domain(local, "special.example.org", &a);
    probe_domain(local, "other.example.org", &b);
    probe_domain(local, "www.youtube.com", &a);
    echo(local);
    thread::sleep(Duration::from_millis(150));
    assert!(session.status()["events"].as_array().unwrap().len() >= 4);
    drop(session);
    assert!(!runtime::ready(local))
}

#[test]
fn routing_real_process_and_missing_node() {
    let dir = test_dir();
    let upstream = listener();
    let src = Source::create(
        1,
        "demo",
        &format!("socks5://{}", upstream.local_addr().unwrap()),
    )
    .unwrap();
    let local = port();
    let exe = std::env::current_exe().unwrap();
    let mut process = rule("process", exe.to_str().unwrap(), &src.nodes[0].key);
    process["network"] = json!("tcp");
    process["ports"] = json!("443");
    let p=serde_json::from_value(json!({"name":"Local","port":local,"tun":false,"strategy":"General","fallback":"block","rules":[process]})).unwrap();
    let db = Library {
        sources: vec![src],
        ..Default::default()
    };
    let session = router::launch(&dir, &p, &db).unwrap();
    probe_domain(local, "process.example.org", &upstream);
    drop(session);
    let missing = router::verify(&dir, &p, &Library::default()).unwrap();
    assert_eq!(missing["warnings"].as_array().unwrap().len(), 1);
}
#[test]
fn routing_mihomo_bridge() {
    let dir = test_dir();
    let upstream = listener();
    let src = Source::create(
        1,
        "demo",
        &format!(
            "proxies:\n  - {{name: relay, type: socks5, server: 127.0.0.1, port: {}, udp: false}}",
            upstream.local_addr().unwrap().port()
        ),
    )
    .unwrap();
    assert!(matches!(router::preferred(&src.nodes[0]), Core::Mihomo));
    let local = port();
    let p=serde_json::from_value(json!({"name":"Local","port":local,"tun":false,"strategy":"General","fallback":src.nodes[0].key,"rules":[]})).unwrap();
    let db = Library {
        sources: vec![src],
        ..Default::default()
    };
    let _session = router::launch(&dir, &p, &db).unwrap();
    probe_domain(local, "bridge.example.org", &upstream);
}

#[test]
fn formats_and_untrusted_options() {
    let b = BASE64_URL_SAFE_NO_PAD.encode("aes-128-gcm:secret");
    let list =
        format!("ss://{b}@[::1]:8888#Home%20SS\nsocks5://u:p%40ss@host:1080\nunsupported://a");
    let (n, skipped) = import::parse(&BASE64_STANDARD.encode(list)).unwrap();
    assert_eq!((n.len(), skipped), (2, 1));
    assert_eq!(n[0].name, "Home SS");
    assert_eq!(n[0].outbound["password"], "secret");
    assert_eq!(n[1].outbound["settings"]["pass"], "p@ss");
    let yaml = "mixed-port: 7777\nexternal-controller: 0.0.0.0:9999\nproxies:\n  - {name: demo, type: socks5, server: example.org, port: 1100}\nrules: [MATCH,DIRECT]";
    let (n, _) = import::parse(yaml).unwrap();
    let config = n[0].config(2000);
    assert_eq!(config["rules"][0], "MATCH,selected");
    assert!(config["external-controller"].is_null());
    let json = r#"{"protocol":"socks","settings":{"address":"test","port":9999},"streamSettings":{"tlsSettings":{"MasterKeyLog":"file"}}}"#;
    assert!(import::parse(json).is_err());
    assert!(import::parse("vless://u@host:443?type=xhttp&extra=%7B%22downloadSettings%22%3A%7B%22sockopt%22%3A%7B%7D%7D%7D").is_err());
    assert!(import::parse("vless://u@host:443?type=quic").is_err());
    assert!(
        matches!(import::parse("hysteria://localhost:443?auth=pass&protocol=faketcp"),Err(e) if e.contains("FakeTCP"))
    );
    assert!(import::parse("vless://u@host:443?type=ws&security=reality&pbk=abc").is_err());
    let (n, _) = import::parse("hy2://user:p%40ss@[::1]:443,2000-4000/?sni=host").unwrap();
    assert_eq!(n[0].outbound["ports"], "443,2000-4000");
    assert_eq!(n[0].outbound["password"], "user:p@ss");
    let json = r#"[{"remarks":"Imported","inbounds":[{"port":8888}],"outbounds":[{"protocol":"vless","settings":{"vnext":[{"address":"server.example.org","port":443,"users":[{"id":"abc","encryption":"none"}]}]},"streamSettings":{"network":"xhttp","security":"tls","xhttpSettings":{"path":"/path","mode":"auto"}}},{"protocol":"freedom"}]}]"#;
    let (n, skipped) = import::parse(json).unwrap();
    assert_eq!(skipped, 0);
    assert_eq!(n[0].name, "Imported");
    let cfg = n[0].config(12345);
    assert_eq!(cfg["inbounds"][0]["port"], 12345);
    assert_eq!(cfg["outbounds"].as_array().unwrap().len(), 1);
    assert_eq!(
        cfg["outbounds"][0]["streamSettings"]["xhttpSettings"]["path"],
        "/path"
    );
}

#[test]
fn subscription_refresh_keeps_last_good_and_secrets_private() {
    let dir = test_dir();
    let server = listener();
    let url = format!("http://{}/private-token", server.local_addr().unwrap());
    let task = thread::spawn(move || {
        for body in [
            "socks5://user:test-pass@127.0.0.1:8888#First",
            "invalid",
            "socks5://host:9999#Second",
        ] {
            let (mut socket, _) = server.accept().unwrap();
            let mut req = [0; 4096];
            let n = socket.read(&mut req).unwrap();
            assert!(String::from_utf8_lossy(&req[..n]).starts_with("GET /private-token "));
            write!(socket,"HTTP/1.1 200 OK\r\nprofile-title: base64:SG9tZQ==\r\nSubscription-Userinfo: upload=3; download=7; total=100; expire=2000000000\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",body.len()).unwrap();
        }
    });
    let mut client = Client::default();
    let result = client
        .run(&dir, request(json!({"action":"add","input":url})))
        .unwrap();
    let first = &result["sources"][0];
    assert_eq!(first["usage"]["used"], 10);
    assert_eq!(first["usage"]["total"], 100);
    assert_eq!(first["usage"]["expire"], 2000000000);
    assert_eq!(first["name"], "Home");
    for secret in ["test-pass", "private-token"] {
        assert!(!result.to_string().contains(secret));
        assert!(
            !String::from_utf8_lossy(&fs::read(dir.join("proxy-v1.dat")).unwrap()).contains(secret)
        )
    }
    let update = || request(json!({"action":"update","id":1,"updated":first["updated"]}));
    let second = client.run(&dir, update()).unwrap();
    assert!(second["sources"][0]["error"].is_string());
    assert_eq!(second["sources"][0]["nodes"][0]["name"], "First");
    let third = client.run(&dir, update()).unwrap();
    assert_eq!(third["sources"][0]["nodes"][0]["name"], "Second");
    assert!(third["sources"][0]["error"].is_null());
    let updated = third["sources"][0]["updated"].clone();
    client
        .run(
            &dir,
            request(json!({"action":"auto","id":1,"updated":updated})),
        )
        .unwrap();
    let mut restarted = Client::default();
    let restored = restarted
        .run(&dir, request(json!({"action":"list"})))
        .unwrap();
    assert_eq!(restored["sources"][0]["auto"], true);
    let empty = restarted
        .run(
            &dir,
            request(json!({"action":"remove","id":1,"updated":updated})),
        )
        .unwrap();
    assert_eq!(empty["sources"], json!([]));
    task.join().unwrap()
}

const ID: &str = "5be6ea12-9476-4f4e-8029-10763fc68d38";
#[test]
fn native_configurations() {
    let dir = test_dir();
    let mut cases=vec![
        "socks5://127.0.0.1:1080","socks://dTpw@host:1080?security=tls&sni=host",
        "ss://aes-128-gcm:secret@localhost:443",
        "ss://2022-blake3-aes-128-gcm:MTIzNDU2Nzg5MDEyMzQ1Ng%3D%3D@localhost:443",
        "ss://chacha20-ietf-poly1305:secret@localhost:443",
        "ss://aes-128-gcm:secret@localhost:443/?plugin=obfs-local%3Bobfs%3Dhttp%3Bobfs-host%3Dtest.com",
        "ss://aes-128-gcm:secret@localhost:443/?plugin=v2ray-plugin%3Btls%3Bhost%3Dtest.com",
        "ss://aes-128-gcm:secret@localhost:443?type=ws",
        "hysteria://localhost:443?auth=pass&protocol=udp&upmbps=10&downmbps=50",
        "hysteria://localhost:443?auth=pass&protocol=wechat-video",
        "vless://5be6ea12-9476-4f4e-8029-10763fc68d38@localhost:443?type=xhttp&mode=auto",
        "hy2://pass@localhost:443,2000-3000/?obfs=salamander&obfs-password=abc",
        "hysteria2://user:pass@localhost:443/?sni=test.com",
        "hysteria2+realm://token@localhost:443/test?auth=pass&stun=localhost:3478",
        "hy2://pass@localhost:443/?obfs=gecko&obfs-password=test",
    ].into_iter().map(str::to_owned).collect::<Vec<_>>();
    for opts in [
        "tcp",
        "raw&security=tls",
        "tcp&headerType=http&host=example.org",
        "ws&path=/ws",
        "grpc&serviceName=test&mode=multi",
        "httpupgrade&path=/up",
        "kcp&seed=test&headerType=wechat",
        "h2&security=tls",
        "http&host=localhost",
        "hysteria&security=tls&auth=test",
        "xdrive&security=tls&encryption=mlkem768x25519plus.native.0rtt.L_SsAUux6WCcOIXdd3XXxlxzCN0u3Hf6_gmISrlQ_C4&extra=%7B%22service%22:%22google-drive%22,%22secrets%22:%5B%22a%22,%22b%22,%22c%22%5D%7D",
        "xhttp&mode=packet-up&path=/x&extra=%7B%22noGRPCHeader%22:true%7D",
        "xhttp&mode=stream-one&security=tls&alpn=h3",
        "xhttp&mode=stream-up&security=reality&pbk=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAE&sid=aa&sni=test.com&fp=chrome",
        "tcp&security=reality&pbk=AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAE&sid=aa&sni=test.com&flow=xtls-rprx-vision",
    ] {
        cases.push(format!("vless://{ID}@localhost:443?type={opts}"))
    }
    eprintln!("Checking {} native configs", cases.len());
    let mut failed = 0;
    for line in cases {
        let (nodes, _) = import::parse(&line).unwrap_or_else(|e| panic!("{line} {e}"));
        let n = &nodes[0];
        let mut cmd = n.core.command(&dir).unwrap();
        let mut child = cmd
            .arg(match n.core {
                Core::Xray => "-test",
                Core::Mihomo => "-t",
            })
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        serde_json::to_writer(child.stdin.take().unwrap(), &n.config(10808)).unwrap();
        let result = child.wait_with_output().unwrap();
        if !result.status.success() {
            failed += 1;
            eprintln!(
                "{line}\n{} {}",
                String::from_utf8_lossy(&result.stdout),
                String::from_utf8_lossy(&result.stderr)
            )
        }
    }
    assert_eq!(failed, 0)
}

pub(super) fn echo(proxy: u16) {
    let target = listener();
    let [hi, lo] = target.local_addr().unwrap().port().to_be_bytes();
    let mut client = TcpStream::connect(("127.0.0.1", proxy)).unwrap();
    client
        .set_read_timeout(Some(Duration::from_secs(8)))
        .unwrap();
    client.write_all(&[5, 1, 0]).unwrap();
    let mut reply = [0; 2];
    client.read_exact(&mut reply).unwrap();
    assert_eq!(reply, [5, 0]);
    client
        .write_all(&[5, 1, 0, 1, 127, 0, 0, 1, hi, lo])
        .unwrap();
    let mut result = [0; 10];
    client.read_exact(&mut result).unwrap();
    assert_eq!(result[1], 0);
    client.write_all(b"ping").unwrap();
    target.set_nonblocking(true).unwrap();
    let mut data = [0; 4];
    for _ in 0..200 {
        if let Ok((mut stream, _)) = target.accept() {
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            stream.read_exact(&mut data).unwrap();
            assert_eq!(&data, b"ping");
            stream.write_all(b"pong").unwrap();
            client.read_exact(&mut data).unwrap();
            assert_eq!(&data, b"pong");
            return;
        }
        thread::sleep(Duration::from_millis(25))
    }
    panic!("Target connection timed out")
}

#[test]
fn loopback_forwarding() {
    let dir = test_dir();
    let mut client = Client::default();
    for (proto, settings, auth, net) in [
        (
            "socks",
            json!({"auth":"password","accounts":[{"user":"u","pass":"secret"}]}),
            "u:secret",
            "tcp",
        ),
        (
            "shadowsocks",
            json!({"method":"aes-128-gcm","password":"secret"}),
            "aes-128-gcm:secret",
            "tcp",
        ),
        (
            "vless",
            json!({"decryption":"none","clients":[{"id":ID}]}),
            ID,
            "tcp",
        ),
        (
            "vless",
            json!({"decryption":"none","clients":[{"id":ID}]}),
            ID,
            "xhttp",
        ),
        (
            "vless",
            json!({"decryption":"none","clients":[{"id":ID}]}),
            ID,
            "ws",
        ),
        (
            "vless",
            json!({"decryption":"none","clients":[{"id":ID}]}),
            ID,
            "grpc",
        ),
        (
            "vless",
            json!({"decryption":"none","clients":[{"id":ID}]}),
            ID,
            "httpupgrade",
        ),
        (
            "vless",
            json!({"decryption":"none","clients":[{"id":ID}]}),
            ID,
            "kcp",
        ),
        (
            "hysteria",
            json!({"version":2,"clients":[{"auth":"test-pass"}]}),
            "test-pass",
            "hysteria",
        ),
    ] {
        let server_port = port();
        let scheme = match proto {
            "shadowsocks" => "ss",
            "socks" => "socks5",
            "hysteria" => "hy2",
            _ => "vless",
        };
        let mut url = format!("{scheme}://{auth}@127.0.0.1:{server_port}");
        if net == "xhttp" {
            url += "?type=xhttp&mode=packet-up&path=/demo"
        }
        if matches!(net, "ws" | "grpc" | "httpupgrade" | "kcp") {
            url += &format!("?type={net}")
        }
        let mut stream = json!({"network":net});
        if net == "xhttp" {
            stream["xhttpSettings"] = json!({"path":"/demo"})
        }
        if net == "kcp" {
            stream["finalmask"] = json!({"udp":[{"type":"mkcp-legacy","settings":{}}]})
        }
        if net == "hysteria" {
            let xray = Core::Xray.command(&dir).unwrap();
            let cert = std::process::Command::new(xray.get_program())
                .args(["tls", "cert", "-domain=localhost", "-json"])
                .output()
                .unwrap();
            let cert: Value = serde_json::from_slice(&cert.stdout).unwrap();
            stream = json!({"network":"hysteria","hysteriaSettings":{"version":2},"security":"tls","tlsSettings":{"alpn":["h3"],"certificates":[cert]}});
            url += "?sni=localhost&insecure=1"
        }
        let mut server = Core::Xray.command(&dir).unwrap().spawn().unwrap();
        let job = crate::engine::bind(&server).unwrap();
        let cfg = json!({"inbounds":[{"listen":"127.0.0.1","port":server_port,"protocol":proto,"settings":settings,"streamSettings":stream}],"outbounds":[{"protocol":"freedom","settings":{"finalRules":[{"action":"allow","ip":["127.0.0.1"]},{"action":"block"}]}}]});
        serde_json::to_writer(server.stdin.take().unwrap(), &cfg).unwrap();
        let res = client
            .run(&dir, request(json!({"action":"add","input":url})))
            .unwrap();
        let src = res["sources"].as_array().unwrap().last().unwrap();
        let local = port();
        let start = || {
            request(json!({"action":"start","id":src["id"],"updated":src["updated"],"port":local}))
        };
        let busy = TcpListener::bind(("127.0.0.1", local)).unwrap();
        assert!(client.run(&dir, start()).is_err());
        drop(busy);
        client.run(&dir, start()).unwrap();
        eprintln!("Testing {proto}/{net}");
        echo(local);
        client.run(&dir, request(json!({"action":"stop"}))).unwrap();
        assert!(!runtime::ready(local));
        drop(job);
        server.wait().unwrap();
    }
}
