use ferrous_cms_plugin_sdk::{
    PaymentChargeRequest, PaymentChargeResponse, PluginInvokeRequest, PluginInvokeResponse,
    PluginKvWrite,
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
    let merchant = setting_str(&req.settings, "merchant_label", "FERROUS-DEV-SANDBOX");
    let mode = setting_str(&req.settings, "simulate_mode", "approve");

    match (req.kind.as_str(), req.name.as_str()) {
        ("payment", "payment:charge") => {
            let charge: PaymentChargeRequest = match serde_json::from_value(req.payload) {
                Ok(c) => c,
                Err(e) => return PluginInvokeResponse::failure(format!("invalid payment payload: {e}")),
            };
            let tx_count = host_kv_get_json("tx_count")
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                .saturating_add(1);
            let tx_ref = format!("DEVTX-{merchant}-{}-{tx_count}", charge.order_number);

            if mode.eq_ignore_ascii_case("decline") {
                host_log(&format!("DEV-ONLY mock gateway DECLINED {tx_ref}"));
                let out = PaymentChargeResponse {
                    approved: false,
                    payment_status: "failed".to_string(),
                    reference: tx_ref.clone(),
                    message: "DEV-ONLY simulated payment declined by plugin setting".to_string(),
                    dev_only: true,
                };
                return PluginInvokeResponse::success(serde_json::to_value(out).unwrap_or(Value::Null));
            }

            host_log(&format!(
                "DEV-ONLY mock gateway APPROVED {tx_ref} ({} {})",
                charge.amount, charge.currency
            ));
            let out = PaymentChargeResponse {
                approved: true,
                payment_status: "paid".to_string(),
                reference: tx_ref.clone(),
                message: "DEV-ONLY simulated payment approved — NOT real money".to_string(),
                dev_only: true,
            };
            let mut res =
                PluginInvokeResponse::success(serde_json::to_value(out).unwrap_or(Value::Null));
            res.kv_writes.push(PluginKvWrite {
                key: "tx_count".to_string(),
                value: json!(tx_count),
            });
            res.kv_writes.push(PluginKvWrite {
                key: "last_tx".to_string(),
                value: json!({
                    "reference": tx_ref,
                    "orderNumber": charge.order_number,
                    "amount": charge.amount,
                    "currency": charge.currency,
                    "devOnly": true
                }),
            });
            res
        }
        ("route", "/ext/ferrous-dev-payment/status") => {
            let tx_count = host_kv_get_json("tx_count")
                .and_then(|v| v.as_i64())
                .unwrap_or(0);
            let last_tx = host_kv_get_json("last_tx").unwrap_or(Value::Null);
            let mut res = PluginInvokeResponse::success(json!({
                "plugin": "ferrous-dev-payment",
                "devOnly": true,
                "warning": "Development mock payment gateway — DO NOT USE IN PRODUCTION",
                "merchantLabel": merchant,
                "simulateMode": mode,
                "txCount": tx_count,
                "lastTx": last_tx
            }));
            res.status_code = Some(200);
            res.content_type = Some("application/json".to_string());
            res
        }
        _ => PluginInvokeResponse::failure(format!(
            "unsupported invocation kind={} name={}",
            req.kind, req.name
        )),
    }
}
