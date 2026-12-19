//! Import routes only. Never read credentials or follow a URL from a profile.
use super::router::query;
use crate::Result;
use base64::prelude::*;
use rusqlite::{Connection, OpenFlags, types::ValueRef};
use serde_json::{Value, json};
use std::{collections::BTreeMap, fs, path::Path};
pub(super) fn browse(exe: bool) -> Result<Value> {
    let filter = if exe {
        "Программы (*.exe)|*.exe"
    } else {
        "Профили Throne|*.json;*.db;*.txt"
    };
    query(&format!(
        r#"
       Add-Type -AssemblyName System.Windows.Forms
       $d=New-Object Windows.Forms.OpenFileDialog
       $d.Filter='{filter}';$d.RestoreDirectory=$true;$d.Multiselect={}
       $owner=New-Object Windows.Forms.Form
       $owner.ShowInTaskbar=$false;$owner.TopMost=$true;$owner.Opacity=0
       try{{ $owner.Show(); $names=@(); if($d.ShowDialog($owner) -eq 'OK'){{$names=@($d.FileNames)}}; ConvertTo-Json -InputObject $names -Compress }}
       finally{{$owner.Dispose();$d.Dispose()}}"#,
        if exe { "$true" } else { "$false" }
    ))
}
fn database(path: &Path) -> rusqlite::Result<Vec<Value>> {
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )?;
    db.execute_batch("PRAGMA query_only=ON; PRAGMA trusted_schema=OFF; BEGIN;")?;
    let mut profiles = db.prepare(
        "SELECT id,name,default_outbound_id,is_raw FROM route_profiles ORDER BY id LIMIT 128",
    )?;
    let mut rules = db.prepare(
        "SELECT * FROM route_rules WHERE route_profile_id=?1 ORDER BY rule_order LIMIT 301",
    )?;
    let cols: Vec<String> = rules
        .column_names()
        .into_iter()
        .map(str::to_string)
        .collect();
    let mut result = vec![];
    let mut cursor = profiles.query([])?;
    while let Some(p) = cursor.next()? {
        let id: i64 = p.get(0)?;
        let mut r = rules.query([id])?;
        let mut rows = vec![];
        while let Some(row) = r.next()? {
            let mut obj = json!({});
            for (i, key) in cols.iter().enumerate() {
                let k = key.strip_suffix("_json").unwrap_or(key);
                obj[k] = match row.get_ref(i)? {
                    ValueRef::Integer(n) => json!(n),
                    ValueRef::Text(s) if key.ends_with("_json") => {
                        serde_json::from_slice(s).unwrap_or(Value::Null)
                    }
                    ValueRef::Text(s) => json!(String::from_utf8_lossy(s)),
                    _ => Value::Null,
                };
            }
            rows.push(obj);
        }
        result.push(json!({"name":p.get::<_,String>(1)?,"id":id,"default_outbound":p.get::<_,i64>(2)?,"is_raw":p.get::<_,i64>(3)?,"rules":rows}));
    }
    Ok(result)
}
fn parse(input: &str) -> Result<Vec<Value>> {
    if input.len() > 4 * 1024 * 1024 {
        return Err("Профиль больше 4 МиБ".into());
    }
    let mut s = input.trim().trim_start_matches('\u{feff}');
    let decoded;
    if let Some(text) = s.strip_prefix("throne://route/") {
        decoded = BASE64_URL_SAFE_NO_PAD
            .decode(
                text.split(['?', '#'])
                    .next()
                    .unwrap_or("")
                    .trim_end_matches('='),
            )
            .map_err(|_| "Неверная ссылка Throne")?;
        s = std::str::from_utf8(&decoded).map_err(|_| "Неверная кодировка")?;
    }
    let v: Value =
        serde_json::from_str(s).map_err(|_| "Нужен JSON профиля или ссылка throne://route/…")?;
    Ok(if v.is_array() {
        if v[0]["rules"].is_array() {
            v.as_array().unwrap().clone()
        } else {
            vec![json!({"rules":v,"default_outbound":"direct"})]
        }
    } else if v["route"]["rules"].is_array() {
        vec![v["route"].clone()]
    } else if v["rules"].is_array() {
        vec![v]
    } else {
        return Err("Нет правил маршрутизации".into());
    })
}
fn items(v: &Value) -> Vec<String> {
    let arr = v
        .as_array()
        .map(Vec::as_slice)
        .unwrap_or(std::slice::from_ref(v));
    arr.iter()
        .filter_map(|x| match x {
            Value::Number(n) => Some(n.to_string()),
            Value::String(s) if !s.is_empty() => Some(s.clone()),
            _ => None,
        })
        .collect()
}
fn flag(v: &Value) -> bool {
    v == true || v == 1
}
fn present(v: &Value) -> bool {
    !v.is_null() && v != false && v != 0 && v != "" && !v.as_array().is_some_and(Vec::is_empty)
}
fn target(v: &Value) -> String {
    let s = items(v).first().cloned().unwrap_or_else(|| "proxy".into());
    match s.as_str() {
        "-2" | "direct" => "direct".into(),
        "-3" | "reject" | "block" => "block".into(),
        "-1" | "proxy" => "proxy".into(),
        _ => format!("Узел {}", s.chars().take(64).collect::<String>()),
    }
}
fn tags(s: &str) -> Option<Vec<(&'static str, String)>> {
    let s = s.to_ascii_lowercase();
    let tag = |kind, code: &str| (kind, code.to_string());
    Some(match s.as_str() {
        "geosite-ru" => vec![tag("geosite", "tld-ru"), tag("geosite", "located-in-ru")],
        "geosite-ru-available-only-inside" => vec![tag("geosite", "available-only-in-ru")],
        "geosite-ru-blocked" => vec![tag("geosite", "ru-ru-blocked")],
        "geoip-ru-blocked" => vec![tag("geoip", "ru-ru-blocked")],
        "https://github.com/savely-krasovsky/antizapret-sing-box/releases/latest/download/antizapret.srs"
        | "antizapret" => vec![
            tag("geosite", "anti-antizapret"),
            tag("geoip", "anti-antizapret"),
        ],
        "https://github.com/1andrevich/re-filter-lists/releases/latest/download/ruleset-domain-refilter_domains.srs"
        | "refilter_domains" => vec![tag("geosite", "refilter-refilter")],
        "https://github.com/1andrevich/re-filter-lists/releases/latest/download/ruleset-ip-refilter_ipsum.srs"
        | "refilter_ipsum" => vec![tag("geoip", "refilter-refilter")],
        _ => {
            let s = s.trim_end_matches(".srs");
            if let Some(code) = s
                .strip_prefix("geosite-")
                .or_else(|| s.strip_prefix("geosite:"))
            {
                vec![tag("geosite", code)]
            } else {
                let code = s
                    .strip_prefix("geoip-")
                    .or_else(|| s.strip_prefix("geoip:"))?;
                vec![tag("geoip", code)]
            }
        }
    })
}
fn convert(r: &Value, index: usize) -> Result<Vec<Value>> {
    let action = r["action"]
        .as_str()
        .or_else(|| r["actionType"].as_str())
        .unwrap_or("route");
    if action != "route" && action != "reject" {
        return Err(format!("действие {action}"));
    }
    for key in [
        "ip_version",
        "invert",
        "source_ip_cidr",
        "source_ip_is_private",
        "source_port",
        "source_port_range",
        "inbound",
        "protocol",
        "domain_keyword",
        "domain_regex",
        "process_path_regex",
        "package_name",
        "wifi_ssid",
        "wifi_bssid",
        "override_address",
        "override_port",
        "rules",
        "tls_fragment",
        "tls_record_fragment",
        "network_type",
        "network_is_expensive",
        "user",
        "user_id",
        "rule_set_ip_cidr_match_source",
        "clash_mode",
        "auth_user",
        "tls_spoof",
        "strategy",
    ] {
        if present(&r[key]) {
            return Err(format!("условие {key}"));
        }
    }
    let out = if action == "reject" {
        "block".to_owned()
    } else {
        target(
            ["outbound", "outboundID", "outbound_id"]
                .iter()
                .map(|k| &r[*k])
                .find(|v| !v.is_null())
                .unwrap_or(&Value::Null),
        )
    };
    let mut grouped: BTreeMap<&str, Vec<String>> = BTreeMap::new();
    for (k, key) in [
        ("domain", "exact"),
        ("domain_suffix", "domain"),
        ("ip_cidr", "ip"),
    ] {
        let values = items(&r[k]);
        if !values.is_empty() {
            grouped.insert(
                key,
                values
                    .into_iter()
                    .map(|v| v.trim_start_matches('.').to_string())
                    .collect(),
            );
        }
    }
    if flag(&r["ip_is_private"]) {
        grouped.entry("geoip").or_default().push("private".into())
    }
    for s in items(&r["rule_set"]) {
        for (k, tag) in tags(&s).ok_or("неизвестный внешний набор")? {
            grouped.entry(k).or_default().push(tag)
        }
    }
    let mut apps = items(&r["process_name"]);
    apps.extend(items(&r["process_path"]));
    if grouped.is_empty() && !apps.is_empty() {
        grouped.insert("process", std::mem::take(&mut apps));
    }
    if grouped.is_empty() {
        return Err("нет поддерживаемого условия".into());
    }
    if apps.is_empty() {
        apps.push(String::new())
    }
    let ports = items(&r["port"])
        .into_iter()
        .chain(items(&r["port_range"]))
        .map(|s| s.replace(':', "-"))
        .collect::<Vec<_>>()
        .join(",");
    let network = match items(&r["network"]).join(",").to_lowercase().as_str() {
        "" | "tcp,udp" | "udp,tcp" => "",
        "tcp" => "tcp",
        "udp" => "udp",
        _ => return Err("неизвестная сеть".into()),
    };
    let name = r["name"]
        .as_str()
        .filter(|s| !s.trim().is_empty())
        .map(|s| s.chars().take(60).collect::<String>())
        .unwrap_or_else(|| format!("Throne №{index}"));
    let mut rows = vec![];
    if apps.len() * grouped.len() > 300 {
        return Err("слишком много условий".into());
    }
    for (kind, vals) in grouped {
        for app in &apps {
            rows.push(json!({"name":name,"kind":kind,"values":vals.join("\n"),"network":network,"ports":ports,"app":app,
             "target":out,"enabled":!flag(&r["disabled"])}));
        }
    }
    Ok(rows)
}
fn preview(v: Value) -> Result<Value> {
    let mut rules = vec![];
    let mut warnings = vec![];
    if flag(&v["is_raw"]) {
        warnings.push("Профиль с произвольным JSON недоступен".to_string())
    } else {
        for (i, r) in v["rules"]
            .as_array()
            .ok_or("Нет правил")?
            .iter()
            .enumerate()
        {
            if i >= 300 {
                return Err("Слишком много правил в профиле".into());
            }
            match convert(r, i + 1) {
                Ok(mut a) => rules.append(&mut a),
                Err(e) => warnings.push(format!("№{} — {e}", i + 1)),
            }
            if rules.len() > 300 {
                return Err("После преобразования больше 300 правил".into());
            }
        }
    }
    let fallback = target(if v["default_outbound"].is_null() {
        &v["final"]
    } else {
        &v["default_outbound"]
    });
    Ok(
        json!({"id":v["id"],"name":v["name"].as_str().unwrap_or("Throne").chars().take(60).collect::<String>(),"rules":rules,"warnings":warnings,"fallback":fallback}),
    )
}
pub(super) fn profiles(action: &str, input: &str) -> Result<Value> {
    let records = if action == "throne_text" {
        parse(input)?
    } else {
        let path = if action == "throne" {
            let paths = query(
                r#"$paths=@(Get-Process -Name Throne -ErrorAction SilentlyContinue | Where-Object {$_.Path} | ForEach-Object {Join-Path (Split-Path -Parent $_.Path) 'config\throne.db'});$paths+=@(Join-Path $env:APPDATA 'Throne\throne.db');$paths+=@(Join-Path $env:APPDATA 'Throne\config\throne.db');ConvertTo-Json -Compress -InputObject $paths"#,
            )?;
            items(&paths)
                .into_iter()
                .find(|p| Path::new(p).is_file())
                .ok_or("Не нашёл Throne. Выберите config\\throne.db или JSON вручную.")?
        } else {
            let Some(path) = items(&browse(false)?).into_iter().next() else {
                return Ok(Value::Null);
            };
            path
        };
        let path = Path::new(&path);
        if path
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("db"))
        {
            database(path).map_err(
                |_| "Не удалось прочитать таблицы маршрутов Throne. Используйте экспорт профиля.",
            )?
        } else {
            if fs::metadata(path).map_err(|e| e.to_string())?.len() > 4 * 1024 * 1024 {
                return Err("Файл больше 4 МиБ".into());
            }
            parse(&fs::read_to_string(path).map_err(|e| e.to_string())?)?
        }
    };
    if records.is_empty() || records.len() > 128 {
        return Err("Нужно от 1 до 128 профилей".into());
    }
    Ok(Value::Array(
        records
            .into_iter()
            .map(preview)
            .collect::<Result<Vec<_>>>()?,
    ))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn share() {
        let v = json!({"name":"t","default_outbound":"direct","rules":[{"action":"hijack-dns"},{"action":"route","outbound":"proxy","rule_set":["geoip-ru","geosite-category-ru"]},{"domain_suffix":["example.org"],"process_name":["game.exe"],"port_range":["80:443"],"outboundID":-2},{"domain":["demo.org"],"action":"reject"},{"invert":true,"ip_is_private":true}]});
        let encoded = BASE64_URL_SAFE_NO_PAD.encode(v.to_string());
        let p = profiles("throne_text", &format!("throne://route/{encoded}")).unwrap();
        let r = &p[0]["rules"];
        assert_eq!(r.as_array().unwrap().len(), 4);
        assert_eq!(r[0]["target"], "proxy");
        assert_eq!(r[2]["app"], "game.exe");
        assert_eq!(r[2]["ports"], "80-443");
        assert_eq!(r[3]["target"], "block");
        assert_eq!(p[0]["warnings"].as_array().unwrap().len(), 2);
    }
    #[test]
    #[ignore = "read-only import from installed Throne"]
    fn installed_throne() {
        let p = profiles("throne", "").unwrap();
        let mut count = 0;
        for v in p.as_array().unwrap() {
            count += v["rules"].as_array().unwrap().len()
        }
        eprintln!("{} profiles, {count} routes", p.as_array().unwrap().len());
        assert!(count > 0)
    }
}
