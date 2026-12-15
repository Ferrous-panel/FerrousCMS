use ferrous_cms_plugin_sdk::{PluginInvokeRequest, PluginInvokeResponse, PluginKvWrite};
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
    let heading = setting_str(
        &req.settings,
        "auto_reply_heading",
        "Cảm ơn bạn đã gửi yêu cầu!",
    );
    let sla_hours = setting_str(&req.settings, "sla_hours", "24");

    match (req.kind.as_str(), req.name.as_str()) {
        ("hook", "action:contact.submitted") => {
            let prev = host_kv_get_json("lead_count")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let next = prev.saturating_add(1);
            let name = req
                .payload
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("Visitor");
            let email = req
                .payload
                .get("email")
                .and_then(Value::as_str)
                .unwrap_or("");
            let preview = format!("{heading} Xin chào {name}, chúng tôi sẽ phản hồi trong {sla_hours} giờ.");
            host_log(&format!(
                "contact-autoresponder processed lead #{next} from {email}"
            ));
            let mut res = PluginInvokeResponse::success(json!({
                "leadCount": next,
                "autoReplyPreview": preview
            }));
            res.kv_writes.push(PluginKvWrite {
                key: "lead_count".to_string(),
                value: json!(next),
            });
            res.kv_writes.push(PluginKvWrite {
                key: "last_lead_email".to_string(),
                value: json!(email),
            });
            res.kv_writes.push(PluginKvWrite {
                key: "last_auto_reply".to_string(),
                value: json!(preview),
            });
            res
        }
        ("route", "/ext/ferrous-contact-autoresponder/stats") => {
            let lead_count = host_kv_get_json("lead_count")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let last_email = host_kv_get_json("last_lead_email")
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_default();
            let last_reply = host_kv_get_json("last_auto_reply")
                .and_then(|v| v.as_str().map(String::from))
                .unwrap_or_default();
            let mut res = PluginInvokeResponse::success(json!({
                "plugin": "ferrous-contact-autoresponder",
                "leadCount": lead_count,
                "lastLeadEmail": last_email,
                "lastAutoReply": last_reply,
                "slaHours": sla_hours,
                "autoReplyHeading": heading
            }));
            res.status_code = Some(200);
            res.content_type = Some("application/json".to_string());
            res
        }
        ("block", "quick_inquiry") => {
            let prompt = req
                .payload
                .get("prompt")
                .and_then(Value::as_str)
                .unwrap_or("Cần tư vấn nhanh cho dự án của bạn?");
            let html = format!(
                "<section class=\"fc-callout\"><strong>{heading}</strong><p>{prompt} (SLA phản hồi: {sla_hours}h)</p></section>"
            );
            PluginInvokeResponse::success(json!({ "html": html }))
        }
        _ => PluginInvokeResponse::failure(format!(
            "unsupported invocation kind={} name={}",
            req.kind, req.name
        )),
    }
}
