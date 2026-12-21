use crate::auth::AuthenticatedSession;
use crate::error::ApiError;
use crate::middleware::{verify_same_origin_strict, ClientIp, OptionalPeer, RequestSecure};
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::Json;
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use ferrous_cms_core::error::CoreError;
use ferrous_cms_core::ferrous_cms_mod_shop::ShopConfig;
use ferrous_cms_core::modules_repo::{
    CartSummary, CheckoutInput, CouponRecord, CreateCouponInput, OrderRecord, ProductRecord,
    SaveProductInput,
};
use ferrous_cms_core::security::{generate_token_hex, sha256_hex};
use ferrous_cms_core::webhooks::dispatch_webhook_event;
use ferrous_cms_core::AppContext;
use serde::{Deserialize, Serialize};
use serde_json::json;

const CART_COOKIE_NAME: &str = "fcms_cart";

async fn ensure_shop_module_active(ctx: &AppContext) -> Result<(), ApiError> {
    let settings = ctx.db.get_site_settings(&ctx.config.public_url).await?;
    if settings.active_modules.iter().any(|m| m == "shop") {
        Ok(())
    } else {
        Err(ApiError::from(CoreError::NotFound(
            "shop module is disabled".to_string(),
        )))
    }
}

fn resolve_or_create_cart_token(
    jar: CookieJar,
    secure: bool,
) -> Result<(CookieJar, String), ApiError> {
    let existing_hash = jar
        .get(CART_COOKIE_NAME)
        .map(|c| c.value().trim())
        .filter(|val| val.len() >= 32)
        .map(|val| sha256_hex(val.as_bytes()));
    if let Some(hash) = existing_hash {
        return Ok((jar, hash));
    }
    let raw = generate_token_hex(24)?;
    let hash = sha256_hex(raw.as_bytes());
    let mut b = Cookie::build((CART_COOKIE_NAME, raw))
        .path("/")
        .http_only(true)
        .same_site(SameSite::Lax)
        .max_age(time::Duration::days(14));
    if secure {
        b = b.secure(true);
    }
    Ok((jar.add(b.build()), hash))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductsQuery {
    pub status: Option<String>,
    pub locale: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpsertCartItemRequest {
    pub variant_id: String,
    pub quantity: i64,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ApplyCouponRequest {
    pub code: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateOrderStatusRequest {
    pub order_status: String,
    pub payment_status: String,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopOkResponse {
    pub ok: bool,
}

// ============================================================================
// Public Storefront API (/api/v1/public/shop/*)
// ============================================================================

pub async fn public_list_products(
    State(ctx): State<AppContext>,
    Query(q): Query<ProductsQuery>,
) -> Result<Json<Vec<ProductRecord>>, ApiError> {
    ensure_shop_module_active(&ctx).await?;
    let items = ctx
        .db
        .list_products(Some("active"), q.locale.as_deref())
        .await?;
    Ok(Json(items))
}

pub async fn public_get_cart(
    State(ctx): State<AppContext>,
    RequestSecure(secure_cookie): RequestSecure,
    jar: CookieJar,
) -> Result<(CookieJar, Json<CartSummary>), ApiError> {
    ensure_shop_module_active(&ctx).await?;
    let (jar, hash) = resolve_or_create_cart_token(jar, secure_cookie)?;
    let summary = ctx.db.get_hydrated_cart(&hash).await?;
    Ok((jar, Json(summary)))
}

pub async fn public_upsert_cart_item(
    State(ctx): State<AppContext>,
    OptionalPeer(peer): OptionalPeer,
    RequestSecure(secure_cookie): RequestSecure,
    headers: HeaderMap,
    jar: CookieJar,
    Json(req): Json<UpsertCartItemRequest>,
) -> Result<(CookieJar, Json<CartSummary>), ApiError> {
    ensure_shop_module_active(&ctx).await?;
    if !verify_same_origin_strict(peer, &headers, None, &ctx.config) {
        return Err(ApiError::from(CoreError::Forbidden(
            "cross-origin cart mutation rejected".to_string(),
        )));
    }
    let (jar, hash) = resolve_or_create_cart_token(jar, secure_cookie)?;
    let summary = ctx
        .db
        .upsert_cart_item(&hash, &req.variant_id, req.quantity)
        .await?;
    Ok((jar, Json(summary)))
}

pub async fn public_remove_cart_item(
    State(ctx): State<AppContext>,
    OptionalPeer(peer): OptionalPeer,
    RequestSecure(secure_cookie): RequestSecure,
    headers: HeaderMap,
    jar: CookieJar,
    Path(variant_id): Path<String>,
) -> Result<(CookieJar, Json<CartSummary>), ApiError> {
    ensure_shop_module_active(&ctx).await?;
    if !verify_same_origin_strict(peer, &headers, None, &ctx.config) {
        return Err(ApiError::from(CoreError::Forbidden(
            "cross-origin cart mutation rejected".to_string(),
        )));
    }
    let (jar, hash) = resolve_or_create_cart_token(jar, secure_cookie)?;
    let summary = ctx.db.upsert_cart_item(&hash, &variant_id, 0).await?;
    Ok((jar, Json(summary)))
}

pub async fn public_apply_coupon(
    State(ctx): State<AppContext>,
    OptionalPeer(peer): OptionalPeer,
    RequestSecure(secure_cookie): RequestSecure,
    headers: HeaderMap,
    jar: CookieJar,
    Json(req): Json<ApplyCouponRequest>,
) -> Result<(CookieJar, Json<CartSummary>), ApiError> {
    ensure_shop_module_active(&ctx).await?;
    if !verify_same_origin_strict(peer, &headers, None, &ctx.config) {
        return Err(ApiError::from(CoreError::Forbidden(
            "cross-origin cart mutation rejected".to_string(),
        )));
    }
    let (jar, hash) = resolve_or_create_cart_token(jar, secure_cookie)?;
    let summary = ctx.db.set_cart_coupon(&hash, req.code.as_deref()).await?;
    Ok((jar, Json(summary)))
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShippingQuotesRequest {
    #[serde(default)]
    pub destination_address: String,
    #[serde(default)]
    pub province: String,
    #[serde(default)]
    pub district: String,
    #[serde(default)]
    pub weight_grams: i64,
    #[serde(default)]
    pub subtotal_amount: Option<i64>,
    #[serde(default)]
    pub items_count: Option<i64>,
    #[serde(default)]
    pub locale: Option<String>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ShippingQuotesResponse {
    pub quotes: Vec<ferrous_cms_core::plugin_extensions::ShippingQuoteEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RefundOrderPaymentRequest {
    #[serde(default)]
    pub reason: String,
}

pub async fn public_shipping_quotes(
    State(ctx): State<AppContext>,
    RequestSecure(secure_cookie): RequestSecure,
    jar: CookieJar,
    Json(req): Json<ShippingQuotesRequest>,
) -> Result<(CookieJar, Json<ShippingQuotesResponse>), ApiError> {
    ensure_shop_module_active(&ctx).await?;
    let (jar, hash) = resolve_or_create_cart_token(jar, secure_cookie)?;
    let cart = ctx.db.get_hydrated_cart(&hash).await?;
    let subtotal = if cart.subtotal_amount > 0 {
        cart.subtotal_amount
    } else {
        req.subtotal_amount.unwrap_or(0).max(0)
    };
    let items_count = if !cart.items.is_empty() {
        cart.items
            .iter()
            .fold(0_i64, |acc, item| acc.saturating_add(item.quantity))
    } else {
        req.items_count.unwrap_or(1).max(1)
    };
    let locale = req.locale.as_deref().unwrap_or("vi");
    let quotes = ctx
        .quote_shipping_options(
            ferrous_cms_core::ferrous_cms_plugin_sdk::ShippingQuoteRequest {
                destination_address: req.destination_address.chars().take(400).collect(),
                province: req.province.chars().take(120).collect(),
                district: req.district.chars().take(120).collect(),
                subtotal_amount: subtotal,
                currency: cart.currency,
                items_count,
                weight_grams: req.weight_grams.clamp(0, 100_000),
            },
            locale,
        )
        .await?;
    Ok((jar, Json(ShippingQuotesResponse { quotes })))
}

#[allow(clippy::too_many_arguments)]
pub async fn public_checkout(
    State(ctx): State<AppContext>,
    OptionalPeer(peer): OptionalPeer,
    RequestSecure(secure_cookie): RequestSecure,
    headers: HeaderMap,
    ClientIp(ip): ClientIp,
    jar: CookieJar,
    Json(req): Json<CheckoutInput>,
) -> Result<(StatusCode, CookieJar, Json<OrderRecord>), ApiError> {
    ensure_shop_module_active(&ctx).await?;
    if !verify_same_origin_strict(peer, &headers, None, &ctx.config) {
        return Err(ApiError::from(CoreError::Forbidden(
            "cross-origin checkout rejected".to_string(),
        )));
    }
    let rate_key = format!("checkout:{ip}");
    ctx.public_rate_limiter.check(&rate_key)?;
    ctx.public_rate_limiter.record(&rate_key);

    let (jar, hash) = resolve_or_create_cart_token(jar, secure_cookie)?;

    // If checkout requests a plugin payment provider (`plugin:<slug>`), verify the plugin is active
    // and approved for `payment:charge` BEFORE reserving inventory.
    let plugin_payment_slug = req
        .payment_method
        .trim()
        .to_ascii_lowercase()
        .strip_prefix("plugin:")
        .map(String::from);
    if let Some(ref pslug) = plugin_payment_slug {
        let Some(p) = ctx.db.get_plugin_by_slug(pslug).await? else {
            return Err(ApiError::from(CoreError::Validation(format!(
                "payment plugin '{pslug}' is not installed"
            ))));
        };
        if p.status != "active"
            || !p
                .approved_permissions
                .hooks
                .iter()
                .any(|h| h == "payment:charge")
        {
            return Err(ApiError::from(CoreError::Forbidden(format!(
                "payment plugin '{pslug}' is not active or lacks approved payment:charge permission"
            ))));
        }
    }

    // Resolve server-side shipping quote if customer chose a plugin shipping provider.
    // Fail-open guarantee: if the shipping plugin fails or does not return a valid quote,
    // gracefully fall back to the built-in Shop default shipping fee instead of failing checkout.
    let req_province = req.shipping_province.clone();
    let req_district = req.shipping_district.clone();
    let req_address = req.shipping_address.clone();
    let requested_ship_provider = req
        .shipping_provider
        .as_deref()
        .map(|s| s.trim().to_ascii_lowercase())
        .filter(|s| !s.is_empty() && s != "builtin");
    let requested_ship_service = req
        .shipping_service
        .as_deref()
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    let shipping_override = if let Some(ref sp_slug) = requested_ship_provider {
        let cart_preview = ctx.db.get_hydrated_cart(&hash).await?;
        let items_cnt = cart_preview
            .items
            .iter()
            .fold(0_i64, |acc, it| acc.saturating_add(it.quantity));
        let quotes = ctx
            .quote_shipping_options(
                ferrous_cms_core::ferrous_cms_plugin_sdk::ShippingQuoteRequest {
                    destination_address: req_address.clone(),
                    province: req_province.clone(),
                    district: req_district.clone(),
                    subtotal_amount: cart_preview.subtotal_amount,
                    currency: cart_preview.currency,
                    items_count: items_cnt.max(1),
                    weight_grams: items_cnt.max(1).saturating_mul(500),
                },
                "vi",
            )
            .await
            .unwrap_or_default();
        let matched = quotes.into_iter().find(|q| {
            q.provider == *sp_slug
                && (requested_ship_service.is_empty() || q.service_code == requested_ship_service)
        });
        matched.map(|m| (m.provider, m.service_code, m.fee_amount))
    } else {
        None
    };

    let clear_cart_now = plugin_payment_slug.is_none();
    let mut order = ctx
        .db
        .checkout_cart_with_shipping_and_options(&hash, req, shipping_override, clear_cart_now)
        .await?;

    if let Some(ref pslug) = plugin_payment_slug {
        let charge_req = ferrous_cms_core::ferrous_cms_plugin_sdk::PaymentChargeRequest {
            order_number: order.order_number.clone(),
            amount: order.total_amount,
            currency: order.currency.clone(),
            customer_name: order.customer_name.clone(),
            customer_email: order.customer_email.clone(),
            customer_phone: order.customer_phone.clone(),
        };
        match ctx.execute_payment_plugin(pslug, charge_req, "vi").await {
            Ok(outcome) if outcome.approved => {
                order = ctx
                    .db
                    .update_order_payment_outcome(
                        &order.id,
                        &outcome.payment_status,
                        &outcome.reference,
                    )
                    .await?;
                if let Err(clear_err) = ctx.db.clear_cart(&hash).await {
                    tracing::warn!(order_id = %order.id, error = %clear_err, "failed to clear cart after approved plugin charge");
                }
            }
            Ok(outcome) => {
                // Payment declined -> cancel order, restore stock + coupon usage, keep customer's cart intact!
                if let Err(cancel_err) = ctx
                    .db
                    .update_order_status(&order.id, "cancelled", "failed")
                    .await
                {
                    tracing::error!(order_id = %order.id, error = %cancel_err, "failed to cancel declined plugin order");
                }
                return Err(ApiError::from(CoreError::Validation(format!(
                    "payment declined by plugin '{pslug}': {}",
                    outcome.message
                ))));
            }
            Err(err) => {
                // Plugin trapped/timed out -> cancel order, restore stock + coupon usage, keep customer's cart intact!
                if let Err(cancel_err) = ctx
                    .db
                    .update_order_status(&order.id, "cancelled", "failed")
                    .await
                {
                    tracing::error!(order_id = %order.id, error = %cancel_err, "failed to cancel errored plugin order");
                }
                return Err(ApiError::from(err));
            }
        }
    }

    // If checkout used a plugin shipping provider, create carrier shipment (fail-open: order persists
    // cleanly even if carrier plugin fails to issue a tracking code).
    if order.shipping_provider != "builtin" {
        let cod_amount = if order.payment_method == "cod" {
            order.total_amount
        } else {
            0
        };
        if let Ok(shipment) = ctx
            .create_plugin_shipment(
                &order.shipping_provider,
                ferrous_cms_core::ferrous_cms_plugin_sdk::ShipmentCreateRequest {
                    order_number: order.order_number.clone(),
                    service_code: order.shipping_service.clone(),
                    recipient_name: order.customer_name.clone(),
                    recipient_phone: order.customer_phone.clone(),
                    destination_address: order.shipping_address.clone(),
                    province: req_province,
                    cod_amount,
                    total_amount: order.total_amount,
                    currency: order.currency.clone(),
                },
                "vi",
            )
            .await
        {
            if !shipment.tracking_code.trim().is_empty() {
                if let Ok(updated_order) = ctx
                    .db
                    .update_order_shipping_tracking(&order.id, &shipment.tracking_code)
                    .await
                {
                    order = updated_order;
                }
            }
        }
    }

    ctx.db
        .append_audit_log(
            None,
            "customer",
            &ip,
            "order.created",
            "order",
            &order.id,
            json!({
                "orderNumber": order.order_number,
                "paymentMethod": order.payment_method,
                "paymentStatus": order.payment_status,
                "totalAmount": order.total_amount,
                "currency": order.currency
            }),
        )
        .await?;

    dispatch_webhook_event(
        ctx.clone(),
        "order.created",
        json!({
            "id": order.id,
            "orderNumber": order.order_number,
            "paymentMethod": order.payment_method,
            "paymentStatus": order.payment_status,
            "totalAmount": order.total_amount,
            "currency": order.currency
        }),
    );

    ctx.run_plugin_action_hooks(
        "action:order.created",
        json!({
            "id": order.id,
            "orderNumber": order.order_number,
            "paymentMethod": order.payment_method,
            "paymentStatus": order.payment_status,
            "totalAmount": order.total_amount,
            "currency": order.currency
        }),
        "vi",
    )
    .await;

    Ok((StatusCode::CREATED, jar, Json(order)))
}

// ============================================================================
// Admin Shop API (/api/v1/shop/*)
// ============================================================================

pub async fn admin_get_shop_config(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<ShopConfig>, ApiError> {
    auth.require_any_permission(&[
        "shop.products.manage",
        "shop.orders.manage",
        "settings.read",
    ])?;
    Ok(Json(ctx.db.get_shop_config().await?))
}

pub async fn admin_put_shop_config(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<ShopConfig>,
) -> Result<Json<ShopConfig>, ApiError> {
    auth.require_any_permission(&["shop.products.manage", "settings.write"])?;
    let saved = ctx.db.save_shop_config(req, Some(&auth.user.id)).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "shop.config_updated",
            "shop",
            "config",
            json!({ "currency": saved.currency, "cod": saved.cod_enabled, "vietqr": saved.vietqr_enabled }),
        )
        .await?;
    Ok(Json(saved))
}

pub async fn admin_list_products(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    Query(q): Query<ProductsQuery>,
) -> Result<Json<Vec<ProductRecord>>, ApiError> {
    auth.require_any_permission(&["shop.products.manage", "shop.orders.manage", "content.read"])?;
    let items = ctx
        .db
        .list_products(q.status.as_deref(), q.locale.as_deref())
        .await?;
    Ok(Json(items))
}

pub async fn admin_create_product(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<SaveProductInput>,
) -> Result<(StatusCode, Json<ProductRecord>), ApiError> {
    auth.require_permission("shop.products.manage")?;
    let saved = ctx.db.save_product(None, req).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "product.created",
            "product",
            &saved.id,
            json!({ "slug": saved.slug, "variants": saved.variants.len() }),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(saved)))
}

pub async fn admin_update_product(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    Json(req): Json<SaveProductInput>,
) -> Result<Json<ProductRecord>, ApiError> {
    auth.require_permission("shop.products.manage")?;
    let saved = ctx.db.save_product(Some(&id), req).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "product.updated",
            "product",
            &saved.id,
            json!({ "slug": saved.slug, "variants": saved.variants.len() }),
        )
        .await?;
    Ok(Json(saved))
}

pub async fn admin_delete_product(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<ShopOkResponse>, ApiError> {
    auth.require_permission("shop.products.manage")?;
    let deleted = ctx.db.delete_product(&id).await?;
    if !deleted {
        return Err(ApiError::from(CoreError::NotFound(
            "product not found".to_string(),
        )));
    }
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "product.deleted",
            "product",
            &id,
            json!({}),
        )
        .await?;
    Ok(Json(ShopOkResponse { ok: true }))
}

pub async fn admin_list_coupons(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<Vec<CouponRecord>>, ApiError> {
    auth.require_any_permission(&["shop.products.manage", "shop.orders.manage"])?;
    Ok(Json(ctx.db.list_coupons().await?))
}

pub async fn admin_create_coupon(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Json(req): Json<CreateCouponInput>,
) -> Result<(StatusCode, Json<CouponRecord>), ApiError> {
    auth.require_permission("shop.products.manage")?;
    let created = ctx.db.create_coupon(req).await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "coupon.created",
            "coupon",
            &created.id,
            json!({ "code": created.code, "value": created.discount_value }),
        )
        .await?;
    Ok((StatusCode::CREATED, Json(created)))
}

pub async fn admin_delete_coupon(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<ShopOkResponse>, ApiError> {
    auth.require_permission("shop.products.manage")?;
    let deleted = ctx.db.delete_coupon(&id).await?;
    if !deleted {
        return Err(ApiError::from(CoreError::NotFound(
            "coupon not found".to_string(),
        )));
    }
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "coupon.deleted",
            "coupon",
            &id,
            json!({}),
        )
        .await?;
    Ok(Json(ShopOkResponse { ok: true }))
}

pub async fn admin_list_orders(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
) -> Result<Json<Vec<OrderRecord>>, ApiError> {
    auth.require_any_permission(&["shop.orders.manage", "shop.products.manage"])?;
    Ok(Json(ctx.db.list_orders(100).await?))
}

pub async fn admin_update_order_status(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    Json(req): Json<UpdateOrderStatusRequest>,
) -> Result<Json<OrderRecord>, ApiError> {
    auth.require_permission("shop.orders.manage")?;
    let updated = ctx
        .db
        .update_order_status(&id, &req.order_status, &req.payment_status)
        .await?;
    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "order.status_updated",
            "order",
            &updated.id,
            json!({
                "orderNumber": updated.order_number,
                "orderStatus": updated.order_status,
                "paymentStatus": updated.payment_status
            }),
        )
        .await?;
    ctx.run_plugin_action_hooks(
        "action:order.status_changed",
        json!({
            "id": updated.id,
            "orderNumber": updated.order_number,
            "orderStatus": updated.order_status,
            "paymentStatus": updated.payment_status
        }),
        "vi",
    )
    .await;
    Ok(Json(updated))
}

pub async fn admin_verify_order_payment(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require_permission("shop.orders.manage")?;
    let order = ctx
        .db
        .get_order_by_id(&id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("order not found".to_string())))?;
    let pslug = order
        .payment_method
        .strip_prefix("plugin:")
        .ok_or_else(|| {
            ApiError::from(CoreError::Validation(
                "order does not use a plugin payment gateway".to_string(),
            ))
        })?
        .to_string();

    let verify_res = ctx
        .verify_payment_plugin(
            &pslug,
            ferrous_cms_core::ferrous_cms_plugin_sdk::PaymentVerifyRequest {
                order_number: order.order_number.clone(),
                reference: order.vietqr_reference.clone(),
                amount: order.total_amount,
                currency: order.currency.clone(),
            },
            "vi",
        )
        .await?;

    let updated = if verify_res.verified {
        let next_ref = if verify_res.reference.trim().is_empty() {
            order.vietqr_reference.clone()
        } else {
            verify_res.reference.clone()
        };
        ctx.db
            .update_order_payment_outcome(&order.id, &verify_res.payment_status, &next_ref)
            .await?
    } else {
        order
    };

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "order.payment_verified",
            "order",
            &updated.id,
            json!({
                "plugin": pslug,
                "verified": verify_res.verified,
                "paymentStatus": updated.payment_status,
                "message": verify_res.message
            }),
        )
        .await?;

    Ok(Json(json!({
        "order": updated,
        "verification": verify_res
    })))
}

pub async fn admin_refund_order_payment(
    State(ctx): State<AppContext>,
    auth: AuthenticatedSession,
    ClientIp(ip): ClientIp,
    Path(id): Path<String>,
    Json(req): Json<RefundOrderPaymentRequest>,
) -> Result<Json<serde_json::Value>, ApiError> {
    auth.require_permission("shop.orders.manage")?;
    let order = ctx
        .db
        .get_order_by_id(&id)
        .await?
        .ok_or_else(|| ApiError::from(CoreError::NotFound("order not found".to_string())))?;
    let pslug = order
        .payment_method
        .strip_prefix("plugin:")
        .ok_or_else(|| {
            ApiError::from(CoreError::Validation(
                "order does not use a plugin payment gateway".to_string(),
            ))
        })?
        .to_string();

    let refund_res = ctx
        .refund_payment_plugin(
            &pslug,
            ferrous_cms_core::ferrous_cms_plugin_sdk::PaymentRefundRequest {
                order_number: order.order_number.clone(),
                reference: order.vietqr_reference.clone(),
                amount: order.total_amount,
                currency: order.currency.clone(),
                reason: req.reason.chars().take(240).collect(),
            },
            "vi",
        )
        .await?;

    let updated = if refund_res.refunded {
        let next_ref = if refund_res.refund_reference.trim().is_empty() {
            order.vietqr_reference.clone()
        } else {
            refund_res.refund_reference.clone()
        };
        ctx.db
            .update_order_payment_outcome(&order.id, &refund_res.payment_status, &next_ref)
            .await?
    } else {
        order
    };

    ctx.db
        .append_audit_log(
            Some(&auth.user.id),
            &auth.user.username,
            &ip,
            "order.payment_refunded",
            "order",
            &updated.id,
            json!({
                "plugin": pslug,
                "refunded": refund_res.refunded,
                "paymentStatus": updated.payment_status,
                "message": refund_res.message
            }),
        )
        .await?;

    Ok(Json(json!({
        "order": updated,
        "refund": refund_res
    })))
}
