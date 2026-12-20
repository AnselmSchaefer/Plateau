//! `plateau-inspect serve`: the views (`page.html`) and what they ask (`/api/…`, JSON), on
//! `127.0.0.1` alone. Each request opens the store afresh, so a `load` while it runs is seen at the
//! next one.

use std::path::Path;

use serde_json::Value;

use crate::{db, query};

const PAGE: &str = include_str!("page.html");

fn answer(db_path: &Path, url: &str) -> Result<Value, String> {
    let conn = db::open(db_path)?;
    let path = url.split('?').next().unwrap_or_default();
    let parts: Vec<&str> = path.trim_start_matches("/api/").splitn(2, '/').collect();
    let arg = parts.get(1).map(|s| percent_decoded(s)).unwrap_or_default();
    let number = || arg.parse::<i64>().map_err(|_| format!("`{arg}` is not a number"));
    match parts[0] {
        "index" => query::index(&conn),
        "architecture" => query::architecture(&conn),
        "action" => query::action_path(&conn, number()?),
        "object" => query::why(&conn, number()?),
        "graph" => query::graph_at(&conn, number()?),
        "owns" => query::owns(&conn, &arg),
        other => Err(format!("nothing at /api/{other}")),
    }
}

fn percent_decoded(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && let Some(b) = s.get(i + 1..i + 3).and_then(|h| u8::from_str_radix(h, 16).ok())
        {
            out.push(b);
            i += 3;
            continue;
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

pub fn serve(db_path: &Path, port: u16) -> Result<(), String> {
    let server = tiny_http::Server::http(("127.0.0.1", port)).map_err(|e| format!("127.0.0.1:{port}: {e}"))?;
    println!("the inspector: http://127.0.0.1:{port}/ (reading {})", db_path.display());
    let header = |k: &str, v: &str| tiny_http::Header::from_bytes(k.as_bytes(), v.as_bytes()).unwrap();
    for request in server.incoming_requests() {
        let url = request.url().to_string();
        let response = if url.starts_with("/api/") {
            match answer(db_path, &url) {
                Ok(v) => tiny_http::Response::from_string(v.to_string()).with_header(header("Content-Type", "application/json")),
                Err(e) => tiny_http::Response::from_string(serde_json::json!({ "error": e }).to_string()).with_status_code(404).with_header(header("Content-Type", "application/json")),
            }
        } else if url == "/" || url.starts_with("/?") || url.starts_with("/#") {
            tiny_http::Response::from_string(PAGE).with_header(header("Content-Type", "text/html; charset=utf-8"))
        } else {
            tiny_http::Response::from_string("not here").with_status_code(404)
        };
        let _ = request.respond(response);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_module_named_in_a_url_is_read_back() {
        assert_eq!(percent_decoded("a_crate%3A%3Aedit"), "a_crate::edit");
        assert_eq!(percent_decoded("live::falls"), "live::falls");
    }

    #[test]
    fn api_routes_dispatch_and_validate_arguments() {
        let dir = std::env::temp_dir().join(format!("plateau-inspect-serve-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let start = dir.join("start.plateau");
        let code = dir.join("code.json");
        let db_path = dir.join("serve.db");
        std::fs::write(
            &start,
            "plateau-world 10\narea Test\nseed 1\nelement 1 elements/modules/tree.wasm seed 1 pos 1 0 1 yaw 0 scale 1 size 1.7 after 0\nrel owned_by 1 @local\n",
        )
        .unwrap();
        std::fs::write(
            &code,
            r#"{"crates":[{"name":"plateau-engine","ident":"plateau_engine","folder":"engine","doc":"","uses":[]}],"modules":[{"path":"plateau_engine::edit","crate":"plateau-engine","file":"engine/src/edit.rs","doc":"Edits","layers":[],"uses":[]}],"items":[],"concepts":[],"spans":[]}"#,
        )
        .unwrap();
        db::load(&db_path, &db::Inputs { start: Some(start), code: Some(code), ..db::Inputs::default() }).unwrap();

        assert!(answer(&db_path, "/api/index").is_ok());
        assert!(answer(&db_path, "/api/architecture").is_ok());
        assert!(answer(&db_path, "/api/object/1").is_ok());
        assert!(answer(&db_path, "/api/graph/0").is_ok());
        assert!(answer(&db_path, "/api/owns/plateau_engine%3A%3Aedit").is_ok());
        assert!(answer(&db_path, "/api/owns/no_such_module").is_err());
        assert!(answer(&db_path, "/api/action/notanumber").unwrap_err().contains("not a number"));
        assert!(answer(&db_path, "/api/unknown").unwrap_err().contains("nothing at /api/unknown"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
