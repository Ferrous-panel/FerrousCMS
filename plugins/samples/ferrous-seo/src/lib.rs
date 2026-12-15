use ferrous_cms_plugin_sdk::{
    PluginInvokeRequest, PluginInvokeResponse, PluginKvWrite, SeoMetaPayload, SeoMetaTag,
};
use serde_json::{json, Value};

#[link(wasm_import_module = "ferrous_host")]
extern "C" {
    fn kv_get(key_ptr: i32, key_len: i32, out_ptr: i32, out_cap: i32) -> i32;
    fn log(level: i32, msg_ptr: i32, msg_len: i32);
}

fn host_log(msg: &str) {
    unsafe {
        log(1, msg.as_ptr() as i32, msg.len() as i32);
    }
}

fn host_kv_get_json(key: &str) -> Option<Value> {
    let mut buf = vec![0u8; 16 * 1024];
    let written = unsafe {
        kv_get(
            key.as_ptr() as i32,
            key.len() as i32,
            buf.as_mut_ptr() as i32,
            buf.len() as i32,
        )
    };
    if written <= 0 {
        return None;
    }
    let slice = buf.get(..(written as usize))?;
    serde_json::from_slice(slice).ok()
}

#[no_mangle]
pub extern "C" fn fcms_alloc(len: i32) -> i32 {
    if len <= 0 {
        return 0;
    }
    let mut buf = Vec::<u8>::with_capacity(len as usize);
    let ptr = buf.as_mut_ptr();
    std::mem::forget(buf);
    ptr as i32
}

#[no_mangle]
pub extern "C" fn fcms_invoke(req_ptr: i32, req_len: i32) -> i64 {
    let input_bytes = if req_ptr == 0 || req_len <= 0 {
        &[][..]
    } else {
        unsafe { std::slice::from_raw_parts(req_ptr as *const u8, req_len as usize) }
    };

    let response = match serde_json::from_slice::<PluginInvokeRequest>(input_bytes) {
        Ok(req) => handle_request(req),
        Err(err) => PluginInvokeResponse::failure(format!("invalid request JSON: {err}")),
    };

    let mut out = serde_json::to_vec(&response)
        .unwrap_or_else(|_| br#"{"ok":false,"error":"serialization failed"}"#.to_vec());
    let ptr = out.as_mut_ptr() as u64;
    let len = out.len() as u64;
    std::mem::forget(out);
    ((ptr << 32) | (len & 0xFFFF_FFFF)) as i64
}

fn setting_str<'a>(settings: &'a Value, key: &str, fallback: &'a str) -> &'a str {
    settings
        .get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(fallback)
}

fn handle_request(req: PluginInvokeRequest) -> PluginInvokeResponse {
    let suffix = setting_str(&req.settings, "title_suffix", " | FerrousCMS");
    let robots = setting_str(&req.settings, "default_robots", "index, follow");
    let org_name = setting_str(&req.settings, "org_name", "FerrousCMS Editorial");

    match (req.kind.as_str(), req.name.as_str()) {
        ("hook", "filter:seo.meta") => {
            let mut meta: SeoMetaPayload = match serde_json::from_value(req.payload) {
                Ok(m) => m,
                Err(e) => return PluginInvokeResponse::failure(format!("invalid seo payload: {e}")),
            };
            if !suffix.is_empty() && !meta.title.ends_with(suffix) {
                if !meta.title.ends_with(' ') && !suffix.starts_with(' ') {
                    meta.title.push(' ');
                }
                meta.title.push_str(suffix);
            }
            if meta.description.trim().is_empty() {
                meta.description = format!("{} — {}", meta.title, req.context.site_title);
            }
            if meta.robots.trim().is_empty() {
                meta.robots = robots.to_string();
            }
            meta.extra_meta.push(SeoMetaTag {
                name: "x-ferrous-seo".to_string(),
                content: "ferrous-seo/1.0.0".to_string(),
            });
            meta.json_ld = Some(json!({
                "@context": "https://schema.org",
                "@type": "WebPage",
                "name": meta.title,
                "description": meta.description,
                "url": meta.canonical_url,
                "publisher": {
                    "@type": "Organization",
                    "name": org_name
                }
            }));
            PluginInvokeResponse::success(serde_json::to_value(meta).unwrap_or(Value::Null))
        }
        ("hook", "action:entry.published") => {
            let prev_count = host_kv_get_json("published_count")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let next_count = prev_count.saturating_add(1);
            let slug = req
                .payload
                .get("slug")
                .and_then(Value::as_str)
                .unwrap_or("unknown");
            host_log(&format!(
                "ferrous-seo recorded published entry '{slug}' (total={next_count})"
            ));
            let mut res = PluginInvokeResponse::success(json!({
                "recorded": true,
                "publishedCount": next_count,
                "slug": slug
            }));
            res.kv_writes.push(PluginKvWrite {
                key: "published_count".to_string(),
                value: json!(next_count),
            });
            res.kv_writes.push(PluginKvWrite {
                key: "last_published_slug".to_string(),
                value: json!(slug),
            });
            res
        }
        ("route", "/ext/ferrous-seo/audit") => {
            let count = host_kv_get_json("published_count")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let last_slug = host_kv_get_json("last_published_slug")
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_default();
            let mut res = PluginInvokeResponse::success(json!({
                "plugin": "ferrous-seo",
                "version": "1.0.0",
                "titleSuffix": suffix,
                "defaultRobots": robots,
                "orgName": org_name,
                "publishedEntriesTracked": count,
                "lastPublishedSlug": last_slug
            }));
            res.status_code = Some(200);
            res.content_type = Some("application/json".to_string());
            res
        }
        ("block", "seo_summary") => {
            let note = req
                .payload
                .get("note")
                .and_then(Value::as_str)
                .unwrap_or("SEO Optimizer active");
            let html = format!(
                "<aside class=\"fc-callout\"><strong>SEO Summary ({org_name})</strong><p>{note} — Robots: <code>{robots}</code></p></aside>"
            );
            PluginInvokeResponse::success(json!({ "html": html }))
        }
        _ => PluginInvokeResponse::failure(format!(
            "unsupported invocation kind={} name={}",
            req.kind, req.name
        )),
    }
}
