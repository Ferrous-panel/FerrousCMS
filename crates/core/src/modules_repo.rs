use crate::cms_models::{
    sanitize_blocks_and_extract_text, validate_slug, ContentBlock, EntryRecord,
};
use crate::db::DbPool;
use crate::error::CoreError;
use crate::models::validate_locale_code;
use crate::repo::new_id;
use chrono::{DateTime, Duration, Utc};
use ferrous_cms_mod_company::{CleanContactLead, VALID_LEAD_STATUSES};
use ferrous_cms_mod_portfolio::{
    validate_safe_external_url, PortfolioGalleryItem, PortfolioMetric,
};
use ferrous_cms_mod_shop::{
    build_vietqr_emvco_payload, calculate_order_totals, render_vietqr_svg, CouponRule,
    DiscountType, OrderTotals, PricedLineInput, ShopConfig,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::Row;
use std::collections::BTreeMap;

fn parse_dt(raw: &str) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(raw)
        .map(|d| d.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

fn parse_opt_dt(raw: Option<String>) -> Option<DateTime<Utc>> {
    raw.and_then(|s| {
        DateTime::parse_from_rfc3339(&s)
            .ok()
            .map(|d| d.with_timezone(&Utc))
    })
}

// ============================================================================
// News Models
// ============================================================================

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PublicAuthorProfile {
    pub id: String,
    pub username: String,
    pub display_name: String,
    pub bio: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NewsEntryCard {
    #[serde(flatten)]
    pub entry: EntryRecord,
    pub author_username: String,
    pub author_display_name: String,
}

// ============================================================================
// Shop Models
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductVariantRecord {
    pub id: String,
    pub product_id: String,
    pub sku: String,
    pub title: String,
    pub attributes: BTreeMap<String, String>,
    pub price_amount: i64,
    pub compare_at_amount: Option<i64>,
    pub stock_qty: i64,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProductRecord {
    pub id: String,
    pub slug: String,
    pub locale: String,
    pub title: String,
    pub summary: String,
    pub blocks: Vec<ContentBlock>,
    pub status: String,
    pub featured_image_url: String,
    pub gallery_urls: Vec<String>,
    pub is_featured: bool,
    pub variants: Vec<ProductVariantRecord>,
    pub min_price: i64,
    pub total_stock: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveVariantInput {
    pub id: Option<String>,
    pub sku: String,
    pub title: String,
    #[serde(default)]
    pub attributes: BTreeMap<String, String>,
    pub price_amount: i64,
    pub compare_at_amount: Option<i64>,
    pub stock_qty: i64,
    #[serde(default = "default_true")]
    pub is_active: bool,
}

const fn default_true() -> bool {
    true
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SaveProductInput {
    pub slug: String,
    #[serde(default = "default_vi")]
    pub locale: String,
    pub title: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub blocks: Vec<ContentBlock>,
    #[serde(default = "default_active")]
    pub status: String,
    #[serde(default)]
    pub featured_image_url: String,
    #[serde(default)]
    pub gallery_urls: Vec<String>,
    #[serde(default)]
    pub is_featured: bool,
    pub variants: Vec<SaveVariantInput>,
}

fn default_vi() -> String {
    "vi".to_string()
}

fn default_active() -> String {
    "active".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CouponRecord {
    pub id: String,
    pub code: String,
    pub discount_type: DiscountType,
    pub discount_value: i64,
    pub min_order_amount: i64,
    pub max_discount_amount: Option<i64>,
    pub usage_limit: Option<i64>,
    pub used_count: i64,
    pub expires_at: Option<DateTime<Utc>>,
    pub is_active: bool,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateCouponInput {
    pub code: String,
    pub discount_type: DiscountType,
    pub discount_value: i64,
    #[serde(default)]
    pub min_order_amount: i64,
    pub max_discount_amount: Option<i64>,
    pub usage_limit: Option<i64>,
    pub expires_at: Option<DateTime<Utc>>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StoredCartItem {
    pub variant_id: String,
    pub quantity: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct HydratedCartItem {
    pub product_id: String,
    pub product_slug: String,
    pub product_title: String,
    pub variant_id: String,
    pub variant_title: String,
    pub sku: String,
    pub unit_price: i64,
    pub quantity: i64,
    pub line_total: i64,
    pub available_stock: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CartSummary {
    pub items: Vec<HydratedCartItem>,
    pub coupon_code: Option<String>,
    pub coupon_error: Option<String>,
    pub currency: String,
    pub subtotal_amount: i64,
    pub discount_amount: i64,
    pub shipping_amount: i64,
    pub total_amount: i64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CheckoutInput {
    pub customer_name: String,
    #[serde(default)]
    pub customer_email: String,
    pub customer_phone: String,
    pub shipping_address: String,
    #[serde(default)]
    pub shipping_province: String,
    #[serde(default)]
    pub shipping_district: String,
    #[serde(default)]
    pub shipping_provider: Option<String>,
    #[serde(default)]
    pub shipping_service: Option<String>,
    #[serde(default)]
    pub note: String,
    pub payment_method: String,
    pub coupon_code: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderItemRecord {
    pub id: String,
    pub order_id: String,
    pub product_id: String,
    pub variant_id: String,
    pub sku: String,
    pub product_title: String,
    pub variant_title: String,
    pub unit_price: i64,
    pub quantity: i64,
    pub line_total: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderRecord {
    pub id: String,
    pub order_number: String,
    pub customer_name: String,
    pub customer_email: String,
    pub customer_phone: String,
    pub shipping_address: String,
    pub shipping_provider: String,
    pub shipping_service: String,
    pub shipping_tracking_code: String,
    pub note: String,
    pub payment_method: String,
    pub payment_status: String,
    pub order_status: String,
    pub currency: String,
    pub subtotal_amount: i64,
    pub discount_amount: i64,
    pub shipping_amount: i64,
    pub total_amount: i64,
    pub coupon_code: Option<String>,
    pub vietqr_payload: String,
    pub vietqr_reference: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vietqr_svg: Option<String>,
    pub items: Vec<OrderItemRecord>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

// ============================================================================
// Company & Portfolio Models
// ============================================================================

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ContactLeadRecord {
    pub id: String,
    pub name: String,
    pub email: String,
    pub phone: String,
    pub company: String,
    pub subject: String,
    pub message: String,
    pub source_page: String,
    pub status: String,
    pub ip_addr: String,
    pub created_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PortfolioProjectRecord {
    pub id: String,
    pub slug: String,
    pub locale: String,
    pub title: String,
    pub client_name: String,
    pub project_year: String,
    pub role_summary: String,
    pub summary: String,
    pub cover_image_url: String,
    pub gallery: Vec<PortfolioGalleryItem>,
    pub tags: Vec<String>,
    pub metrics: Vec<PortfolioMetric>,
    pub blocks: Vec<ContentBlock>,
    pub live_url: String,
    pub status: String,
    pub is_featured: bool,
    pub sort_order: i64,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavePortfolioProjectInput {
    pub slug: String,
    #[serde(default = "default_vi")]
    pub locale: String,
    pub title: String,
    #[serde(default)]
    pub client_name: String,
    #[serde(default)]
    pub project_year: String,
    #[serde(default)]
    pub role_summary: String,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub cover_image_url: String,
    #[serde(default)]
    pub gallery: Vec<PortfolioGalleryItem>,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub metrics: Vec<PortfolioMetric>,
    #[serde(default)]
    pub blocks: Vec<ContentBlock>,
    #[serde(default)]
    pub live_url: String,
    #[serde(default = "default_published")]
    pub status: String,
    #[serde(default)]
    pub is_featured: bool,
    #[serde(default)]
    pub sort_order: i64,
}

fn default_published() -> String {
    "published".to_string()
}

fn validate_sku(raw: &str) -> Result<String, CoreError> {
    let s = raw.trim().to_ascii_uppercase();
    if s.is_empty()
        || s.len() > 64
        || !s
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
    {
        return Err(CoreError::Validation(
            "SKU must be 1..=64 chars of [A-Z0-9_-]".to_string(),
        ));
    }
    Ok(s)
}

fn validate_coupon_code(raw: &str) -> Result<String, CoreError> {
    let s = raw.trim().to_ascii_uppercase();
    if s.len() < 2
        || s.len() > 32
        || !s
            .chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
    {
        return Err(CoreError::Validation(
            "coupon code must be 2..=32 chars of [A-Z0-9_-]".to_string(),
        ));
    }
    Ok(s)
}

impl DbPool {
    // ========================================================================
    // News Queries (Featured, Term filter, Author profile, Search)
    // ========================================================================

    pub async fn get_public_author_profile(
        &self,
        username: &str,
    ) -> Result<Option<PublicAuthorProfile>, CoreError> {
        let clean = username.trim().to_ascii_lowercase();
        let row: Option<(String, String, String, String)> = match self {
            Self::Sqlite(pool) => {
                sqlx::query_as(
                    "SELECT id, username, display_name, bio FROM users WHERE username = ?1 AND is_active = 1 LIMIT 1",
                )
                .bind(&clean)
                .fetch_optional(pool)
                .await?
            }
            Self::Postgres(pool) => {
                sqlx::query_as(
                    "SELECT id, username, display_name, bio FROM users WHERE username = $1 AND is_active = TRUE LIMIT 1",
                )
                .bind(&clean)
                .fetch_optional(pool)
                .await?
            }
        };
        Ok(
            row.map(|(id, username, display_name, bio)| PublicAuthorProfile {
                id,
                username,
                display_name,
                bio,
            }),
        )
    }

    pub async fn list_news_cards(
        &self,
        locale: Option<&str>,
        term_slug: Option<&str>,
        author_username: Option<&str>,
        search_q: Option<&str>,
        featured_only: bool,
        limit: i64,
    ) -> Result<Vec<NewsEntryCard>, CoreError> {
        let (entries, _) = self
            .list_entries(Some("post"), locale, Some("published"), search_q, limit, 0)
            .await?;

        // Build optional term ID filter if a category/tag slug was supplied
        let filter_term_ids: Option<Vec<String>> =
            if let Some(ts) = term_slug.filter(|s| !s.trim().is_empty()) {
                let all_terms = self.list_terms(None, locale).await?;
                let matched: Vec<String> = all_terms
                    .into_iter()
                    .filter(|t| t.slug == ts.trim().to_ascii_lowercase())
                    .map(|t| t.id)
                    .collect();
                Some(matched)
            } else {
                None
            };

        let author_filter_id: Option<String> =
            if let Some(au) = author_username.filter(|s| !s.trim().is_empty()) {
                self.get_public_author_profile(au)
                    .await?
                    .map(|p| p.id)
                    .or_else(|| Some("__nonexistent__".to_string()))
            } else {
                None
            };

        let users = self.list_users().await.unwrap_or_default();
        let mut out = Vec::new();
        for e in entries {
            if featured_only && !e.is_featured {
                continue;
            }
            if let Some(ref aid) = author_filter_id {
                if e.author_id.as_deref() != Some(aid.as_str()) {
                    continue;
                }
            }
            if let Some(ref tids) = filter_term_ids {
                if !e.term_ids.iter().any(|t| tids.contains(t)) {
                    continue;
                }
            }
            let (au, adn) = e
                .author_id
                .as_deref()
                .and_then(|aid| users.iter().find(|u| u.id == aid))
                .map(|u| (u.username.clone(), u.display_name.clone()))
                .unwrap_or_else(|| ("editorial".to_string(), "Editorial Desk".to_string()));
            out.push(NewsEntryCard {
                entry: e,
                author_username: au,
                author_display_name: adn,
            });
        }
        Ok(out)
    }

    // ========================================================================
    // Shop Config
    // ========================================================================

    pub async fn get_shop_config(&self) -> Result<ShopConfig, CoreError> {
        if let Some(val) = self.get_setting_raw("shop.config").await? {
            if let Ok(cfg) = serde_json::from_value::<ShopConfig>(val) {
                return Ok(cfg);
            }
        }
        Ok(ShopConfig::default())
    }

    pub async fn save_shop_config(
        &self,
        incoming: ShopConfig,
        actor_id: Option<&str>,
    ) -> Result<ShopConfig, CoreError> {
        if incoming.default_shipping_fee < 0 || incoming.free_shipping_threshold < 0 {
            return Err(CoreError::Validation(
                "shipping fees and thresholds must be >= 0".to_string(),
            ));
        }
        let bin = incoming.bank_bin.trim().to_string();
        if incoming.vietqr_enabled
            && !bin.is_empty()
            && (bin.len() != 6 || !bin.chars().all(|c| c.is_ascii_digit()))
        {
            return Err(CoreError::Validation(
                "VietQR bankBin must be a 6-digit NAPAS BIN (e.g. 970422)".to_string(),
            ));
        }
        let clean = ShopConfig {
            currency: if incoming.currency.trim().is_empty() {
                "VND".to_string()
            } else {
                incoming
                    .currency
                    .trim()
                    .to_ascii_uppercase()
                    .chars()
                    .take(6)
                    .collect()
            },
            default_shipping_fee: incoming.default_shipping_fee,
            free_shipping_threshold: incoming.free_shipping_threshold,
            cod_enabled: incoming.cod_enabled,
            vietqr_enabled: incoming.vietqr_enabled,
            bank_bin: bin,
            bank_account: incoming.bank_account.trim().chars().take(32).collect(),
            bank_account_name: incoming.bank_account_name.trim().chars().take(80).collect(),
            bank_name: incoming.bank_name.trim().chars().take(80).collect(),
        };
        let val = serde_json::to_value(&clean)
            .map_err(|e| CoreError::Internal(format!("serialize shop config: {e}")))?;
        self.upsert_setting("shop.config", &val, actor_id).await?;
        Ok(clean)
    }

    // ========================================================================
    // Shop Products & Variants
    // ========================================================================

    pub async fn list_products(
        &self,
        status: Option<&str>,
        locale: Option<&str>,
    ) -> Result<Vec<ProductRecord>, CoreError> {
        let mut products = match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, locale, title, summary, blocks_json, status,
                            featured_image_url, gallery_urls_json, is_featured, created_at, updated_at
                     FROM products
                     WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR locale = ?2)
                     ORDER BY is_featured DESC, updated_at DESC",
                )
                .bind(status)
                .bind(locale)
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_sqlite_product).collect::<Vec<_>>()
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, locale, title, summary, blocks_json, status,
                            featured_image_url, gallery_urls_json, is_featured, created_at, updated_at
                     FROM products
                     WHERE ($1::TEXT IS NULL OR status = $1) AND ($2::TEXT IS NULL OR locale = $2)
                     ORDER BY is_featured DESC, updated_at DESC",
                )
                .bind(status)
                .bind(locale)
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_pg_product).collect::<Vec<_>>()
            }
        };

        for p in &mut products {
            let variants = self.list_product_variants(&p.id).await?;
            p.min_price = variants
                .iter()
                .filter(|v| v.is_active)
                .map(|v| v.price_amount)
                .min()
                .unwrap_or(0);
            p.total_stock = variants
                .iter()
                .filter(|v| v.is_active)
                .fold(0_i64, |acc, v| acc.saturating_add(v.stock_qty));
            p.variants = variants;
        }
        Ok(products)
    }

    pub async fn get_product_by_id(&self, id: &str) -> Result<Option<ProductRecord>, CoreError> {
        let base = match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT id, slug, locale, title, summary, blocks_json, status,
                            featured_image_url, gallery_urls_json, is_featured, created_at, updated_at
                     FROM products WHERE id = ?1 LIMIT 1",
                )
                .bind(id)
                .fetch_optional(pool)
                .await?;
                row.map(|r| decode_sqlite_product(&r))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, slug, locale, title, summary, blocks_json, status,
                            featured_image_url, gallery_urls_json, is_featured, created_at, updated_at
                     FROM products WHERE id = $1 LIMIT 1",
                )
                .bind(id)
                .fetch_optional(pool)
                .await?;
                row.map(|r| decode_pg_product(&r))
            }
        };
        let Some(mut p) = base else {
            return Ok(None);
        };
        let variants = self.list_product_variants(&p.id).await?;
        p.min_price = variants
            .iter()
            .filter(|v| v.is_active)
            .map(|v| v.price_amount)
            .min()
            .unwrap_or(0);
        p.total_stock = variants
            .iter()
            .filter(|v| v.is_active)
            .fold(0_i64, |acc, v| acc.saturating_add(v.stock_qty));
        p.variants = variants;
        Ok(Some(p))
    }

    pub async fn get_active_product_by_slug(
        &self,
        slug: &str,
    ) -> Result<Option<ProductRecord>, CoreError> {
        let id_opt: Option<(String,)> = match self {
            Self::Sqlite(pool) => {
                sqlx::query_as(
                    "SELECT id FROM products WHERE slug = ?1 AND status = 'active' LIMIT 1",
                )
                .bind(slug)
                .fetch_optional(pool)
                .await?
            }
            Self::Postgres(pool) => {
                sqlx::query_as(
                    "SELECT id FROM products WHERE slug = $1 AND status = 'active' LIMIT 1",
                )
                .bind(slug)
                .fetch_optional(pool)
                .await?
            }
        };
        match id_opt {
            Some((id,)) => self.get_product_by_id(&id).await,
            None => Ok(None),
        }
    }

    async fn list_product_variants(
        &self,
        product_id: &str,
    ) -> Result<Vec<ProductVariantRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, product_id, sku, title, attributes_json, price_amount,
                            compare_at_amount, stock_qty, is_active, created_at, updated_at
                     FROM product_variants WHERE product_id = ?1 ORDER BY price_amount ASC, sku ASC",
                )
                .bind(product_id)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_variant).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, product_id, sku, title, attributes_json, price_amount,
                            compare_at_amount, stock_qty, is_active, created_at, updated_at
                     FROM product_variants WHERE product_id = $1 ORDER BY price_amount ASC, sku ASC",
                )
                .bind(product_id)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_variant).collect())
            }
        }
    }

    pub async fn save_product(
        &self,
        existing_id: Option<&str>,
        input: SaveProductInput,
    ) -> Result<ProductRecord, CoreError> {
        let slug = validate_slug(&input.slug, "product")?;
        let locale = validate_locale_code(&input.locale)?;
        let title = input.title.trim();
        if title.is_empty() || title.len() > 200 || title.chars().any(char::is_control) {
            return Err(CoreError::Validation(
                "product title must be 1..=200 printable characters".to_string(),
            ));
        }
        let status = input.status.trim().to_ascii_lowercase();
        if !matches!(status.as_str(), "draft" | "active" | "archived") {
            return Err(CoreError::Validation(
                "product status must be draft, active, or archived".to_string(),
            ));
        }
        if input.variants.is_empty() || input.variants.len() > 50 {
            return Err(CoreError::Validation(
                "product must define between 1 and 50 variants".to_string(),
            ));
        }
        let mut clean_variants = Vec::with_capacity(input.variants.len());
        for v in &input.variants {
            let sku = validate_sku(&v.sku)?;
            let vtitle = v.title.trim();
            if vtitle.is_empty() || vtitle.len() > 120 {
                return Err(CoreError::Validation(
                    "variant title must be 1..=120 characters".to_string(),
                ));
            }
            if v.price_amount < 0 || v.stock_qty < 0 {
                return Err(CoreError::Validation(
                    "variant priceAmount and stockQty must be >= 0".to_string(),
                ));
            }
            if let Some(cmp) = v.compare_at_amount {
                if cmp < 0 {
                    return Err(CoreError::Validation(
                        "compareAtAmount cannot be negative".to_string(),
                    ));
                }
            }
            clean_variants.push((
                v.id.clone()
                    .filter(|s| !s.trim().is_empty())
                    .unwrap_or_else(new_id),
                sku,
                vtitle.to_string(),
                v.attributes.clone(),
                v.price_amount,
                v.compare_at_amount,
                v.stock_qty,
                v.is_active,
            ));
        }
        let (clean_blocks, _) = sanitize_blocks_and_extract_text(&input.blocks)?;
        let blocks_val = serde_json::to_value(&clean_blocks)
            .map_err(|e| CoreError::Internal(format!("serialize blocks: {e}")))?;
        let gallery_val = serde_json::to_value(&input.gallery_urls)
            .map_err(|e| CoreError::Internal(format!("serialize gallery: {e}")))?;
        let summary: String = input.summary.trim().chars().take(500).collect();
        let feat_img =
            validate_safe_external_url(&input.featured_image_url).map_err(CoreError::Validation)?;
        let now = Utc::now();
        let prod_id = existing_id.map(ToString::to_string).unwrap_or_else(new_id);

        match self {
            Self::Sqlite(pool) => {
                let mut tx = pool.begin().await?;
                let now_str = now.to_rfc3339();
                if existing_id.is_some() {
                    let aff = sqlx::query(
                        "UPDATE products SET slug = ?1, locale = ?2, title = ?3, summary = ?4,
                                blocks_json = ?5, status = ?6, featured_image_url = ?7,
                                gallery_urls_json = ?8, is_featured = ?9, updated_at = ?10
                         WHERE id = ?11",
                    )
                    .bind(&slug)
                    .bind(&locale)
                    .bind(title)
                    .bind(&summary)
                    .bind(blocks_val.to_string())
                    .bind(&status)
                    .bind(&feat_img)
                    .bind(gallery_val.to_string())
                    .bind(if input.is_featured { 1_i64 } else { 0_i64 })
                    .bind(&now_str)
                    .bind(&prod_id)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
                    if aff == 0 {
                        return Err(CoreError::NotFound("product not found".to_string()));
                    }
                    sqlx::query("DELETE FROM product_variants WHERE product_id = ?1")
                        .bind(&prod_id)
                        .execute(&mut *tx)
                        .await?;
                } else {
                    sqlx::query(
                        "INSERT INTO products (
                            id, slug, locale, title, summary, blocks_json, status,
                            featured_image_url, gallery_urls_json, is_featured, created_at, updated_at
                        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?11)",
                    )
                    .bind(&prod_id)
                    .bind(&slug)
                    .bind(&locale)
                    .bind(title)
                    .bind(&summary)
                    .bind(blocks_val.to_string())
                    .bind(&status)
                    .bind(&feat_img)
                    .bind(gallery_val.to_string())
                    .bind(if input.is_featured { 1_i64 } else { 0_i64 })
                    .bind(&now_str)
                    .execute(&mut *tx)
                    .await?;
                }

                for (vid, sku, vtitle, attrs, price, cmp_price, stock, active) in clean_variants {
                    let attrs_val = serde_json::to_value(&attrs)
                        .map_err(|e| CoreError::Internal(format!("serialize attrs: {e}")))?;
                    sqlx::query(
                        "INSERT INTO product_variants (
                            id, product_id, sku, title, attributes_json, price_amount,
                            compare_at_amount, stock_qty, is_active, created_at, updated_at
                        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?10)",
                    )
                    .bind(&vid)
                    .bind(&prod_id)
                    .bind(&sku)
                    .bind(&vtitle)
                    .bind(attrs_val.to_string())
                    .bind(price)
                    .bind(cmp_price)
                    .bind(stock)
                    .bind(if active { 1_i64 } else { 0_i64 })
                    .bind(&now_str)
                    .execute(&mut *tx)
                    .await?;
                }
                tx.commit().await?;
            }
            Self::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                if existing_id.is_some() {
                    let aff = sqlx::query(
                        "UPDATE products SET slug = $1, locale = $2, title = $3, summary = $4,
                                blocks_json = $5, status = $6, featured_image_url = $7,
                                gallery_urls_json = $8, is_featured = $9, updated_at = $10
                         WHERE id = $11",
                    )
                    .bind(&slug)
                    .bind(&locale)
                    .bind(title)
                    .bind(&summary)
                    .bind(&blocks_val)
                    .bind(&status)
                    .bind(&feat_img)
                    .bind(&gallery_val)
                    .bind(input.is_featured)
                    .bind(now)
                    .bind(&prod_id)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
                    if aff == 0 {
                        return Err(CoreError::NotFound("product not found".to_string()));
                    }
                    sqlx::query("DELETE FROM product_variants WHERE product_id = $1")
                        .bind(&prod_id)
                        .execute(&mut *tx)
                        .await?;
                } else {
                    sqlx::query(
                        "INSERT INTO products (
                            id, slug, locale, title, summary, blocks_json, status,
                            featured_image_url, gallery_urls_json, is_featured, created_at, updated_at
                        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $11)",
                    )
                    .bind(&prod_id)
                    .bind(&slug)
                    .bind(&locale)
                    .bind(title)
                    .bind(&summary)
                    .bind(&blocks_val)
                    .bind(&status)
                    .bind(&feat_img)
                    .bind(&gallery_val)
                    .bind(input.is_featured)
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
                }

                for (vid, sku, vtitle, attrs, price, cmp_price, stock, active) in clean_variants {
                    let attrs_val = serde_json::to_value(&attrs)
                        .map_err(|e| CoreError::Internal(format!("serialize attrs: {e}")))?;
                    sqlx::query(
                        "INSERT INTO product_variants (
                            id, product_id, sku, title, attributes_json, price_amount,
                            compare_at_amount, stock_qty, is_active, created_at, updated_at
                        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10)",
                    )
                    .bind(&vid)
                    .bind(&prod_id)
                    .bind(&sku)
                    .bind(&vtitle)
                    .bind(&attrs_val)
                    .bind(price)
                    .bind(cmp_price)
                    .bind(stock)
                    .bind(active)
                    .bind(now)
                    .execute(&mut *tx)
                    .await?;
                }
                tx.commit().await?;
            }
        }

        self.get_product_by_id(&prod_id)
            .await?
            .ok_or_else(|| CoreError::Internal("saved product missing".into()))
    }

    pub async fn delete_product(&self, id: &str) -> Result<bool, CoreError> {
        let aff = match self {
            Self::Sqlite(pool) => sqlx::query("DELETE FROM products WHERE id = ?1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("DELETE FROM products WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(aff > 0)
    }

    // ========================================================================
    // Coupons
    // ========================================================================

    pub async fn list_coupons(&self) -> Result<Vec<CouponRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, code, discount_type, discount_value, min_order_amount,
                            max_discount_amount, usage_limit, used_count, expires_at, is_active, created_at
                     FROM coupons ORDER BY created_at DESC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_coupon).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, code, discount_type, discount_value, min_order_amount,
                            max_discount_amount, usage_limit, used_count, expires_at, is_active, created_at
                     FROM coupons ORDER BY created_at DESC",
                )
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_coupon).collect())
            }
        }
    }

    pub async fn get_coupon_by_code(&self, code: &str) -> Result<Option<CouponRecord>, CoreError> {
        let clean = code.trim().to_ascii_uppercase();
        match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT id, code, discount_type, discount_value, min_order_amount,
                            max_discount_amount, usage_limit, used_count, expires_at, is_active, created_at
                     FROM coupons WHERE code = ?1 LIMIT 1",
                )
                .bind(&clean)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_sqlite_coupon(&r)))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, code, discount_type, discount_value, min_order_amount,
                            max_discount_amount, usage_limit, used_count, expires_at, is_active, created_at
                     FROM coupons WHERE code = $1 LIMIT 1",
                )
                .bind(&clean)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_pg_coupon(&r)))
            }
        }
    }

    pub async fn create_coupon(&self, input: CreateCouponInput) -> Result<CouponRecord, CoreError> {
        let code = validate_coupon_code(&input.code)?;
        if input.discount_value <= 0 {
            return Err(CoreError::Validation(
                "discountValue must be > 0".to_string(),
            ));
        }
        if input.discount_type == DiscountType::Percent && input.discount_value > 100 {
            return Err(CoreError::Validation(
                "percent coupon cannot exceed 100%".to_string(),
            ));
        }
        if input.min_order_amount < 0 {
            return Err(CoreError::Validation(
                "minOrderAmount cannot be negative".to_string(),
            ));
        }
        let id = new_id();
        let now = Utc::now();
        let dt_str = match input.discount_type {
            DiscountType::Fixed => "fixed",
            DiscountType::Percent => "percent",
        };

        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO coupons (
                        id, code, discount_type, discount_value, min_order_amount,
                        max_discount_amount, usage_limit, used_count, expires_at, is_active, created_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 0, ?8, 1, ?9)",
                )
                .bind(&id)
                .bind(&code)
                .bind(dt_str)
                .bind(input.discount_value)
                .bind(input.min_order_amount)
                .bind(input.max_discount_amount)
                .bind(input.usage_limit)
                .bind(input.expires_at.map(|t| t.to_rfc3339()))
                .bind(now.to_rfc3339())
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO coupons (
                        id, code, discount_type, discount_value, min_order_amount,
                        max_discount_amount, usage_limit, used_count, expires_at, is_active, created_at
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, 0, $8, TRUE, $9)",
                )
                .bind(&id)
                .bind(&code)
                .bind(dt_str)
                .bind(input.discount_value)
                .bind(input.min_order_amount)
                .bind(input.max_discount_amount)
                .bind(input.usage_limit)
                .bind(input.expires_at)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }
        Ok(CouponRecord {
            id,
            code,
            discount_type: input.discount_type,
            discount_value: input.discount_value,
            min_order_amount: input.min_order_amount,
            max_discount_amount: input.max_discount_amount,
            usage_limit: input.usage_limit,
            used_count: 0,
            expires_at: input.expires_at,
            is_active: true,
            created_at: now,
        })
    }

    pub async fn delete_coupon(&self, id: &str) -> Result<bool, CoreError> {
        let aff = match self {
            Self::Sqlite(pool) => sqlx::query("DELETE FROM coupons WHERE id = ?1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("DELETE FROM coupons WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(aff > 0)
    }

    // ========================================================================
    // Server-Side Cart & Atomic Checkout (Strict `i64` Integer Math + VietQR)
    // ========================================================================

    async fn read_raw_cart(
        &self,
        token_hash: &str,
    ) -> Result<(Vec<StoredCartItem>, Option<String>), CoreError> {
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                let row: Option<(String, Option<String>)> = sqlx::query_as(
                    "SELECT items_json, coupon_code FROM carts WHERE token_hash = ?1 AND expires_at > ?2 LIMIT 1",
                )
                .bind(token_hash)
                .bind(now.to_rfc3339())
                .fetch_optional(pool)
                .await?;
                match row {
                    Some((raw, coupon)) => {
                        Ok((serde_json::from_str(&raw).unwrap_or_default(), coupon))
                    }
                    None => Ok((Vec::new(), None)),
                }
            }
            Self::Postgres(pool) => {
                let row: Option<(Value, Option<String>)> = sqlx::query_as(
                    "SELECT items_json, coupon_code FROM carts WHERE token_hash = $1 AND expires_at > $2 LIMIT 1",
                )
                .bind(token_hash)
                .bind(now)
                .fetch_optional(pool)
                .await?;
                match row {
                    Some((val, coupon)) => {
                        Ok((serde_json::from_value(val).unwrap_or_default(), coupon))
                    }
                    None => Ok((Vec::new(), None)),
                }
            }
        }
    }

    async fn write_raw_cart(
        &self,
        token_hash: &str,
        items: &[StoredCartItem],
        coupon_code: Option<&str>,
    ) -> Result<(), CoreError> {
        let now = Utc::now();
        let expires_at = now + Duration::days(14);
        let id = new_id();
        let items_val = serde_json::to_value(items)
            .map_err(|e| CoreError::Internal(format!("serialize cart: {e}")))?;
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO carts (id, token_hash, coupon_code, items_json, updated_at, expires_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(token_hash) DO UPDATE SET
                        coupon_code = excluded.coupon_code,
                        items_json = excluded.items_json,
                        updated_at = excluded.updated_at,
                        expires_at = excluded.expires_at",
                )
                .bind(&id)
                .bind(token_hash)
                .bind(coupon_code)
                .bind(items_val.to_string())
                .bind(now.to_rfc3339())
                .bind(expires_at.to_rfc3339())
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO carts (id, token_hash, coupon_code, items_json, updated_at, expires_at)
                     VALUES ($1, $2, $3, $4, $5, $6)
                     ON CONFLICT (token_hash) DO UPDATE SET
                        coupon_code = EXCLUDED.coupon_code,
                        items_json = EXCLUDED.items_json,
                        updated_at = EXCLUDED.updated_at,
                        expires_at = EXCLUDED.expires_at",
                )
                .bind(&id)
                .bind(token_hash)
                .bind(coupon_code)
                .bind(&items_val)
                .bind(now)
                .bind(expires_at)
                .execute(pool)
                .await?;
            }
        }
        Ok(())
    }

    pub async fn get_hydrated_cart(&self, token_hash: &str) -> Result<CartSummary, CoreError> {
        let cfg = self.get_shop_config().await?;
        let (stored_items, coupon_code) = self.read_raw_cart(token_hash).await?;
        let mut hydrated = Vec::new();
        let mut priced_lines = Vec::new();

        for si in stored_items {
            if si.quantity <= 0 {
                continue;
            }
            if let Some((prod_id, prod_slug, prod_title, var)) = self
                .lookup_active_variant_with_product(&si.variant_id)
                .await?
            {
                let qty = si.quantity.min(var.stock_qty).max(0);
                if qty == 0 {
                    continue;
                }
                let line_total = var
                    .price_amount
                    .checked_mul(qty)
                    .ok_or_else(|| CoreError::Validation("line total overflow".to_string()))?;
                priced_lines.push(PricedLineInput {
                    unit_price: var.price_amount,
                    quantity: qty,
                });
                hydrated.push(HydratedCartItem {
                    product_id: prod_id,
                    product_slug: prod_slug,
                    product_title: prod_title,
                    variant_id: var.id,
                    variant_title: var.title,
                    sku: var.sku,
                    unit_price: var.price_amount,
                    quantity: qty,
                    line_total,
                    available_stock: var.stock_qty,
                });
            }
        }

        if priced_lines.is_empty() {
            return Ok(CartSummary {
                items: Vec::new(),
                coupon_code,
                coupon_error: None,
                currency: cfg.currency,
                subtotal_amount: 0,
                discount_amount: 0,
                shipping_amount: 0,
                total_amount: 0,
            });
        }

        let mut coupon_error = None;
        let coupon_rule = if let Some(ref code) = coupon_code {
            match self.validate_live_coupon(code).await {
                Ok(rule) => Some(rule),
                Err(e) => {
                    coupon_error = Some(e.to_string());
                    None
                }
            }
        } else {
            None
        };

        let totals = match calculate_order_totals(
            &priced_lines,
            coupon_rule.as_ref(),
            cfg.default_shipping_fee,
            cfg.free_shipping_threshold,
        ) {
            Ok(t) => t,
            Err(err) => {
                coupon_error = Some(err.to_string());
                calculate_order_totals(
                    &priced_lines,
                    None,
                    cfg.default_shipping_fee,
                    cfg.free_shipping_threshold,
                )
                .map_err(|e| CoreError::Validation(e.to_string()))?
            }
        };

        Ok(CartSummary {
            items: hydrated,
            coupon_code,
            coupon_error,
            currency: cfg.currency,
            subtotal_amount: totals.subtotal_amount,
            discount_amount: totals.discount_amount,
            shipping_amount: totals.shipping_amount,
            total_amount: totals.total_amount,
        })
    }

    pub async fn upsert_cart_item(
        &self,
        token_hash: &str,
        variant_id: &str,
        quantity: i64,
    ) -> Result<CartSummary, CoreError> {
        if !(0..=100).contains(&quantity) {
            return Err(CoreError::Validation(
                "cart item quantity must be between 0 and 100".to_string(),
            ));
        }
        let Some((_, _, _, var)) = self.lookup_active_variant_with_product(variant_id).await?
        else {
            return Err(CoreError::NotFound("product variant not found".to_string()));
        };
        if quantity > var.stock_qty {
            return Err(CoreError::Conflict(format!(
                "requested quantity {quantity} exceeds available stock ({})",
                var.stock_qty
            )));
        }

        let (mut items, coupon_code) = self.read_raw_cart(token_hash).await?;
        items.retain(|i| i.variant_id != variant_id);
        if quantity > 0 {
            items.push(StoredCartItem {
                variant_id: variant_id.to_string(),
                quantity,
            });
        }
        self.write_raw_cart(token_hash, &items, coupon_code.as_deref())
            .await?;
        self.get_hydrated_cart(token_hash).await
    }

    pub async fn set_cart_coupon(
        &self,
        token_hash: &str,
        coupon_code: Option<&str>,
    ) -> Result<CartSummary, CoreError> {
        let (items, _) = self.read_raw_cart(token_hash).await?;
        let clean = match coupon_code.map(str::trim).filter(|s| !s.is_empty()) {
            Some(c) => {
                let norm = validate_coupon_code(c)?;
                let _ = self.validate_live_coupon(&norm).await?;
                Some(norm)
            }
            None => None,
        };
        self.write_raw_cart(token_hash, &items, clean.as_deref())
            .await?;
        self.get_hydrated_cart(token_hash).await
    }

    async fn validate_live_coupon(&self, code: &str) -> Result<CouponRule, CoreError> {
        let c = self
            .get_coupon_by_code(code)
            .await?
            .ok_or_else(|| CoreError::Validation(format!("coupon '{code}' does not exist")))?;
        if !c.is_active {
            return Err(CoreError::Validation("coupon is inactive".to_string()));
        }
        if let Some(exp) = c.expires_at {
            if Utc::now() > exp {
                return Err(CoreError::Validation("coupon has expired".to_string()));
            }
        }
        if let Some(lim) = c.usage_limit {
            if c.used_count >= lim {
                return Err(CoreError::Validation(
                    "coupon usage limit reached".to_string(),
                ));
            }
        }
        Ok(CouponRule {
            code: c.code,
            discount_type: c.discount_type,
            discount_value: c.discount_value,
            min_order_amount: c.min_order_amount,
            max_discount_amount: c.max_discount_amount,
        })
    }

    async fn lookup_active_variant_with_product(
        &self,
        variant_id: &str,
    ) -> Result<Option<(String, String, String, ProductVariantRecord)>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT p.id AS p_id, p.slug AS p_slug, p.title AS p_title,
                            v.id, v.product_id, v.sku, v.title, v.attributes_json,
                            v.price_amount, v.compare_at_amount, v.stock_qty, v.is_active,
                            v.created_at, v.updated_at
                     FROM product_variants v
                     INNER JOIN products p ON p.id = v.product_id
                     WHERE v.id = ?1 AND v.is_active = 1 AND p.status = 'active'
                     LIMIT 1",
                )
                .bind(variant_id)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| {
                    (
                        r.try_get("p_id").unwrap_or_default(),
                        r.try_get("p_slug").unwrap_or_default(),
                        r.try_get("p_title").unwrap_or_default(),
                        decode_sqlite_variant(&r),
                    )
                }))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT p.id AS p_id, p.slug AS p_slug, p.title AS p_title,
                            v.id, v.product_id, v.sku, v.title, v.attributes_json,
                            v.price_amount, v.compare_at_amount, v.stock_qty, v.is_active,
                            v.created_at, v.updated_at
                     FROM product_variants v
                     INNER JOIN products p ON p.id = v.product_id
                     WHERE v.id = $1 AND v.is_active = TRUE AND p.status = 'active'
                     LIMIT 1",
                )
                .bind(variant_id)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| {
                    (
                        r.try_get("p_id").unwrap_or_default(),
                        r.try_get("p_slug").unwrap_or_default(),
                        r.try_get("p_title").unwrap_or_default(),
                        decode_pg_variant(&r),
                    )
                }))
            }
        }
    }

    /// Atomically checks out the cart: strictly computes integer totals server-side from live DB prices,
    /// decrements variant inventory inside a transaction (blocking overselling), increments coupon usage,
    /// generates real EMVCo VietQR payload & SVG when `payment_method == "vietqr"`, and clears the cart.
    pub async fn checkout_cart(
        &self,
        token_hash: &str,
        input: CheckoutInput,
    ) -> Result<OrderRecord, CoreError> {
        self.checkout_cart_with_options(token_hash, input, true)
            .await
    }

    /// Variant of [`Self::checkout_cart`] allowing callers (such as plugin payment providers)
    /// to defer clearing the customer's cart until the external payment charge succeeds.
    pub async fn checkout_cart_with_options(
        &self,
        token_hash: &str,
        input: CheckoutInput,
        clear_cart_immediately: bool,
    ) -> Result<OrderRecord, CoreError> {
        self.checkout_cart_with_shipping_and_options(
            token_hash,
            input,
            None,
            clear_cart_immediately,
        )
        .await
    }

    /// Full checkout supporting server-validated plugin shipping override
    /// `(shipping_provider, shipping_service, fee_amount_i64)` and optional deferred cart clearing.
    pub async fn checkout_cart_with_shipping_and_options(
        &self,
        token_hash: &str,
        input: CheckoutInput,
        shipping_override: Option<(String, String, i64)>,
        clear_cart_immediately: bool,
    ) -> Result<OrderRecord, CoreError> {
        let name = input.customer_name.trim();
        let phone = input.customer_phone.trim();
        let addr = input.shipping_address.trim();
        if name.is_empty() || name.len() > 120 {
            return Err(CoreError::Validation(
                "customerName is required".to_string(),
            ));
        }
        if phone.len() < 7 || phone.len() > 24 {
            return Err(CoreError::Validation(
                "valid customerPhone is required".to_string(),
            ));
        }
        if addr.len() < 5 || addr.len() > 400 {
            return Err(CoreError::Validation(
                "shippingAddress is required".to_string(),
            ));
        }

        let cfg = self.get_shop_config().await?;
        let pay_method = input.payment_method.trim().to_ascii_lowercase();
        let is_valid_plugin_payment = pay_method
            .strip_prefix("plugin:")
            .map(|slug| {
                !slug.is_empty()
                    && slug.len() <= 64
                    && slug.chars().all(|c| {
                        c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_')
                    })
            })
            .unwrap_or(false);
        match pay_method.as_str() {
            "cod" if cfg.cod_enabled => {}
            "vietqr" if cfg.vietqr_enabled => {}
            _ if is_valid_plugin_payment => {}
            _ => {
                return Err(CoreError::Validation(format!(
                    "payment method '{pay_method}' is disabled or unsupported (use 'cod', 'vietqr', or an active 'plugin:<slug>')"
                )));
            }
        }

        let (stored_items, cart_coupon) = self.read_raw_cart(token_hash).await?;
        if stored_items.is_empty() {
            return Err(CoreError::Validation("cart is empty".to_string()));
        }

        let effective_coupon_code = input
            .coupon_code
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| s.to_ascii_uppercase())
            .or(cart_coupon);
        let coupon_rule = if let Some(ref code) = effective_coupon_code {
            Some(self.validate_live_coupon(code).await?)
        } else {
            None
        };

        // Hydrate live DB items & server-only prices
        let mut resolved_lines = Vec::new();
        let mut priced_inputs = Vec::new();
        for si in &stored_items {
            if si.quantity <= 0 {
                continue;
            }
            let Some((prod_id, _slug, prod_title, var)) = self
                .lookup_active_variant_with_product(&si.variant_id)
                .await?
            else {
                return Err(CoreError::Conflict(
                    "one or more cart items are no longer available".to_string(),
                ));
            };
            if si.quantity > var.stock_qty {
                return Err(CoreError::Conflict(format!(
                    "insufficient stock for SKU '{}'",
                    var.sku
                )));
            }
            let line_total = var
                .price_amount
                .checked_mul(si.quantity)
                .ok_or_else(|| CoreError::Validation("line total overflow".to_string()))?;
            priced_inputs.push(PricedLineInput {
                unit_price: var.price_amount,
                quantity: si.quantity,
            });
            resolved_lines.push((
                prod_id,
                var.id,
                var.sku,
                prod_title,
                var.title,
                var.price_amount,
                si.quantity,
                line_total,
            ));
        }

        let (shipping_provider, shipping_service, eff_ship_fee, eff_free_threshold) =
            if let Some((prov, svc, fee)) = shipping_override {
                if fee < 0 {
                    return Err(CoreError::Validation(
                        "shipping fee cannot be negative".to_string(),
                    ));
                }
                (
                    prov.chars().take(64).collect::<String>(),
                    svc.chars().take(64).collect::<String>(),
                    fee,
                    0_i64,
                )
            } else {
                (
                    "builtin".to_string(),
                    "standard".to_string(),
                    cfg.default_shipping_fee,
                    cfg.free_shipping_threshold,
                )
            };

        let totals: OrderTotals = calculate_order_totals(
            &priced_inputs,
            coupon_rule.as_ref(),
            eff_ship_fee,
            eff_free_threshold,
        )
        .map_err(|e| CoreError::Validation(e.to_string()))?;

        let now = Utc::now();
        let order_id = new_id();
        let short_suffix: String = order_id
            .chars()
            .rev()
            .filter(|c| c.is_ascii_alphanumeric())
            .take(6)
            .collect::<String>()
            .to_ascii_uppercase();
        let order_number = format!("FC-{}-{short_suffix}", now.format("%Y%m%d"));

        let (payment_status, vietqr_payload, vietqr_reference, vietqr_svg) =
            if pay_method == "vietqr" {
                let bank_acct = if cfg.bank_account.trim().is_empty() {
                    return Err(CoreError::Validation(
                        "VietQR bank account is not configured yet in Shop Settings".to_string(),
                    ));
                } else {
                    cfg.bank_account.as_str()
                };
                let reference = format!("TT {order_number}");
                let payload = build_vietqr_emvco_payload(
                    &cfg.bank_bin,
                    bank_acct,
                    totals.total_amount,
                    &reference,
                )
                .map_err(|e| CoreError::Validation(e.to_string()))?;
                let svg_xml =
                    render_vietqr_svg(&payload).map_err(|e| CoreError::Internal(e.to_string()))?;
                ("awaiting_transfer", payload, reference, Some(svg_xml))
            } else {
                ("unpaid", String::new(), String::new(), None)
            };

        let email: String = input.customer_email.trim().chars().take(160).collect();
        let note: String = input.note.trim().chars().take(500).collect();

        match self {
            Self::Sqlite(pool) => {
                let mut tx = pool.begin().await?;
                let now_str = now.to_rfc3339();

                // Atomic stock decrement with guard preventing overselling
                for (_, vid, sku, _, _, _, qty, _) in &resolved_lines {
                    let aff = sqlx::query(
                        "UPDATE product_variants
                         SET stock_qty = stock_qty - ?1, updated_at = ?2
                         WHERE id = ?3 AND stock_qty >= ?1",
                    )
                    .bind(*qty)
                    .bind(&now_str)
                    .bind(vid)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
                    if aff == 0 {
                        return Err(CoreError::Conflict(format!(
                            "insufficient stock for SKU '{sku}' during checkout"
                        )));
                    }
                }

                if let Some(ref code) = effective_coupon_code {
                    let aff = sqlx::query(
                        "UPDATE coupons SET used_count = used_count + 1
                         WHERE code = ?1 AND is_active = 1 AND (usage_limit IS NULL OR used_count < usage_limit)",
                    )
                    .bind(code)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
                    if aff == 0 {
                        return Err(CoreError::Conflict(
                            "coupon is no longer valid or reached its usage limit".to_string(),
                        ));
                    }
                }

                sqlx::query(
                    "INSERT INTO orders (
                        id, order_number, customer_name, customer_email, customer_phone,
                        shipping_address, shipping_provider, shipping_service, shipping_tracking_code,
                        note, payment_method, payment_status, order_status,
                        currency, subtotal_amount, discount_amount, shipping_amount, total_amount,
                        coupon_code, vietqr_payload, vietqr_reference, created_at, updated_at
                    ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, '', ?9, ?10, ?11, 'pending', ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20, ?20)",
                )
                .bind(&order_id)
                .bind(&order_number)
                .bind(name)
                .bind(&email)
                .bind(phone)
                .bind(addr)
                .bind(&shipping_provider)
                .bind(&shipping_service)
                .bind(&note)
                .bind(&pay_method)
                .bind(payment_status)
                .bind(&cfg.currency)
                .bind(totals.subtotal_amount)
                .bind(totals.discount_amount)
                .bind(totals.shipping_amount)
                .bind(totals.total_amount)
                .bind(&effective_coupon_code)
                .bind(&vietqr_payload)
                .bind(&vietqr_reference)
                .bind(&now_str)
                .execute(&mut *tx)
                .await?;

                for (pid, vid, sku, ptitle, vtitle, unit_p, qty, ltot) in &resolved_lines {
                    sqlx::query(
                        "INSERT INTO order_items (
                            id, order_id, product_id, variant_id, sku, product_title,
                            variant_title, unit_price, quantity, line_total
                        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                    )
                    .bind(new_id())
                    .bind(&order_id)
                    .bind(pid)
                    .bind(vid)
                    .bind(sku)
                    .bind(ptitle)
                    .bind(vtitle)
                    .bind(*unit_p)
                    .bind(*qty)
                    .bind(*ltot)
                    .execute(&mut *tx)
                    .await?;
                }

                if clear_cart_immediately {
                    sqlx::query("DELETE FROM carts WHERE token_hash = ?1")
                        .bind(token_hash)
                        .execute(&mut *tx)
                        .await?;
                }
                tx.commit().await?;
            }
            Self::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                for (_, vid, sku, _, _, _, qty, _) in &resolved_lines {
                    let aff = sqlx::query(
                        "UPDATE product_variants
                         SET stock_qty = stock_qty - $1, updated_at = $2
                         WHERE id = $3 AND stock_qty >= $1",
                    )
                    .bind(*qty)
                    .bind(now)
                    .bind(vid)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
                    if aff == 0 {
                        return Err(CoreError::Conflict(format!(
                            "insufficient stock for SKU '{sku}' during checkout"
                        )));
                    }
                }

                if let Some(ref code) = effective_coupon_code {
                    let aff = sqlx::query(
                        "UPDATE coupons SET used_count = used_count + 1
                         WHERE code = $1 AND is_active = TRUE AND (usage_limit IS NULL OR used_count < usage_limit)",
                    )
                    .bind(code)
                    .execute(&mut *tx)
                    .await?
                    .rows_affected();
                    if aff == 0 {
                        return Err(CoreError::Conflict(
                            "coupon is no longer valid or reached its usage limit".to_string(),
                        ));
                    }
                }

                sqlx::query(
                    "INSERT INTO orders (
                        id, order_number, customer_name, customer_email, customer_phone,
                        shipping_address, shipping_provider, shipping_service, shipping_tracking_code,
                        note, payment_method, payment_status, order_status,
                        currency, subtotal_amount, discount_amount, shipping_amount, total_amount,
                        coupon_code, vietqr_payload, vietqr_reference, created_at, updated_at
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, '', $9, $10, $11, 'pending', $12, $13, $14, $15, $16, $17, $18, $19, $20, $20)",
                )
                .bind(&order_id)
                .bind(&order_number)
                .bind(name)
                .bind(&email)
                .bind(phone)
                .bind(addr)
                .bind(&shipping_provider)
                .bind(&shipping_service)
                .bind(&note)
                .bind(&pay_method)
                .bind(payment_status)
                .bind(&cfg.currency)
                .bind(totals.subtotal_amount)
                .bind(totals.discount_amount)
                .bind(totals.shipping_amount)
                .bind(totals.total_amount)
                .bind(&effective_coupon_code)
                .bind(&vietqr_payload)
                .bind(&vietqr_reference)
                .bind(now)
                .execute(&mut *tx)
                .await?;

                for (pid, vid, sku, ptitle, vtitle, unit_p, qty, ltot) in &resolved_lines {
                    sqlx::query(
                        "INSERT INTO order_items (
                            id, order_id, product_id, variant_id, sku, product_title,
                            variant_title, unit_price, quantity, line_total
                        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)",
                    )
                    .bind(new_id())
                    .bind(&order_id)
                    .bind(pid)
                    .bind(vid)
                    .bind(sku)
                    .bind(ptitle)
                    .bind(vtitle)
                    .bind(*unit_p)
                    .bind(*qty)
                    .bind(*ltot)
                    .execute(&mut *tx)
                    .await?;
                }

                if clear_cart_immediately {
                    sqlx::query("DELETE FROM carts WHERE token_hash = $1")
                        .bind(token_hash)
                        .execute(&mut *tx)
                        .await?;
                }
                tx.commit().await?;
            }
        }

        let mut order = self
            .get_order_by_id(&order_id)
            .await?
            .ok_or_else(|| CoreError::Internal("created order missing".into()))?;
        order.vietqr_svg = vietqr_svg;
        Ok(order)
    }

    pub async fn clear_cart(&self, token_hash: &str) -> Result<(), CoreError> {
        match self {
            Self::Sqlite(pool) => {
                sqlx::query("DELETE FROM carts WHERE token_hash = ?1")
                    .bind(token_hash)
                    .execute(pool)
                    .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query("DELETE FROM carts WHERE token_hash = $1")
                    .bind(token_hash)
                    .execute(pool)
                    .await?;
            }
        }
        Ok(())
    }

    pub async fn list_orders(&self, limit: i64) -> Result<Vec<OrderRecord>, CoreError> {
        let lim = limit.clamp(1, 200);
        let mut orders = match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, order_number, customer_name, customer_email, customer_phone,
                            shipping_address, shipping_provider, shipping_service, shipping_tracking_code,
                            note, payment_method, payment_status, order_status,
                            currency, subtotal_amount, discount_amount, shipping_amount, total_amount,
                            coupon_code, vietqr_payload, vietqr_reference, created_at, updated_at
                     FROM orders ORDER BY created_at DESC LIMIT ?1",
                )
                .bind(lim)
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_sqlite_order).collect::<Vec<_>>()
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, order_number, customer_name, customer_email, customer_phone,
                            shipping_address, shipping_provider, shipping_service, shipping_tracking_code,
                            note, payment_method, payment_status, order_status,
                            currency, subtotal_amount, discount_amount, shipping_amount, total_amount,
                            coupon_code, vietqr_payload, vietqr_reference, created_at, updated_at
                     FROM orders ORDER BY created_at DESC LIMIT $1",
                )
                .bind(lim)
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_pg_order).collect::<Vec<_>>()
            }
        };
        for o in &mut orders {
            o.items = self.list_order_items(&o.id).await?;
        }
        Ok(orders)
    }

    pub async fn get_order_by_id(&self, order_id: &str) -> Result<Option<OrderRecord>, CoreError> {
        let base = match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT id, order_number, customer_name, customer_email, customer_phone,
                            shipping_address, shipping_provider, shipping_service, shipping_tracking_code,
                            note, payment_method, payment_status, order_status,
                            currency, subtotal_amount, discount_amount, shipping_amount, total_amount,
                            coupon_code, vietqr_payload, vietqr_reference, created_at, updated_at
                     FROM orders WHERE id = ?1 LIMIT 1",
                )
                .bind(order_id)
                .fetch_optional(pool)
                .await?;
                row.map(|r| decode_sqlite_order(&r))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, order_number, customer_name, customer_email, customer_phone,
                            shipping_address, shipping_provider, shipping_service, shipping_tracking_code,
                            note, payment_method, payment_status, order_status,
                            currency, subtotal_amount, discount_amount, shipping_amount, total_amount,
                            coupon_code, vietqr_payload, vietqr_reference, created_at, updated_at
                     FROM orders WHERE id = $1 LIMIT 1",
                )
                .bind(order_id)
                .fetch_optional(pool)
                .await?;
                row.map(|r| decode_pg_order(&r))
            }
        };
        let Some(mut o) = base else {
            return Ok(None);
        };
        o.items = self.list_order_items(&o.id).await?;
        if !o.vietqr_payload.is_empty() {
            o.vietqr_svg = render_vietqr_svg(&o.vietqr_payload).ok();
        }
        Ok(Some(o))
    }

    async fn list_order_items(&self, order_id: &str) -> Result<Vec<OrderItemRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, order_id, product_id, variant_id, sku, product_title,
                            variant_title, unit_price, quantity, line_total
                     FROM order_items WHERE order_id = ?1",
                )
                .bind(order_id)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_order_item).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, order_id, product_id, variant_id, sku, product_title,
                            variant_title, unit_price, quantity, line_total
                     FROM order_items WHERE order_id = $1",
                )
                .bind(order_id)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_order_item).collect())
            }
        }
    }

    pub async fn update_order_status(
        &self,
        order_id: &str,
        order_status: &str,
        payment_status: &str,
    ) -> Result<OrderRecord, CoreError> {
        let os = order_status.trim().to_ascii_lowercase();
        let ps = payment_status.trim().to_ascii_lowercase();
        if !matches!(
            os.as_str(),
            "pending" | "confirmed" | "shipping" | "completed" | "cancelled"
        ) {
            return Err(CoreError::Validation("invalid orderStatus".to_string()));
        }
        if !matches!(
            ps.as_str(),
            "unpaid" | "awaiting_transfer" | "paid" | "failed" | "refunded"
        ) {
            return Err(CoreError::Validation("invalid paymentStatus".to_string()));
        }
        let existing = self
            .get_order_by_id(order_id)
            .await?
            .ok_or_else(|| CoreError::NotFound("order not found".to_string()))?;
        let restore_stock = existing.order_status != "cancelled" && os == "cancelled";
        let now = Utc::now();

        match self {
            Self::Sqlite(pool) => {
                let mut tx = pool.begin().await?;
                let now_str = now.to_rfc3339();
                sqlx::query(
                    "UPDATE orders SET order_status = ?1, payment_status = ?2, updated_at = ?3 WHERE id = ?4",
                )
                .bind(&os)
                .bind(&ps)
                .bind(&now_str)
                .bind(order_id)
                .execute(&mut *tx)
                .await?;
                if restore_stock {
                    for it in &existing.items {
                        sqlx::query(
                            "UPDATE product_variants SET stock_qty = stock_qty + ?1, updated_at = ?2 WHERE id = ?3",
                        )
                        .bind(it.quantity)
                        .bind(&now_str)
                        .bind(&it.variant_id)
                        .execute(&mut *tx)
                        .await?;
                    }
                    if let Some(ref code) = existing.coupon_code {
                        sqlx::query(
                            "UPDATE coupons SET used_count = CASE WHEN used_count > 0 THEN used_count - 1 ELSE 0 END WHERE code = ?1",
                        )
                        .bind(code)
                        .execute(&mut *tx)
                        .await?;
                    }
                }
                tx.commit().await?;
            }
            Self::Postgres(pool) => {
                let mut tx = pool.begin().await?;
                sqlx::query(
                    "UPDATE orders SET order_status = $1, payment_status = $2, updated_at = $3 WHERE id = $4",
                )
                .bind(&os)
                .bind(&ps)
                .bind(now)
                .bind(order_id)
                .execute(&mut *tx)
                .await?;
                if restore_stock {
                    for it in &existing.items {
                        sqlx::query(
                            "UPDATE product_variants SET stock_qty = stock_qty + $1, updated_at = $2 WHERE id = $3",
                        )
                        .bind(it.quantity)
                        .bind(now)
                        .bind(&it.variant_id)
                        .execute(&mut *tx)
                        .await?;
                    }
                    if let Some(ref code) = existing.coupon_code {
                        sqlx::query(
                            "UPDATE coupons SET used_count = CASE WHEN used_count > 0 THEN used_count - 1 ELSE 0 END WHERE code = $1",
                        )
                        .bind(code)
                        .execute(&mut *tx)
                        .await?;
                    }
                }
                tx.commit().await?;
            }
        }
        self.get_order_by_id(order_id)
            .await?
            .ok_or_else(|| CoreError::NotFound("order not found".to_string()))
    }

    pub async fn update_order_payment_outcome(
        &self,
        order_id: &str,
        payment_status: &str,
        reference: &str,
    ) -> Result<OrderRecord, CoreError> {
        let ps = payment_status.trim().to_ascii_lowercase();
        if !matches!(ps.as_str(), "pending" | "paid" | "failed" | "refunded") {
            return Err(CoreError::Validation("invalid paymentStatus".to_string()));
        }
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let clean_ref: String = reference.trim().chars().take(120).collect();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE orders SET payment_status = ?1, vietqr_reference = ?2, updated_at = ?3 WHERE id = ?4",
                )
                .bind(&ps)
                .bind(&clean_ref)
                .bind(&now_str)
                .bind(order_id)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE orders SET payment_status = $1, vietqr_reference = $2, updated_at = $3 WHERE id = $4",
                )
                .bind(&ps)
                .bind(&clean_ref)
                .bind(now)
                .bind(order_id)
                .execute(pool)
                .await?;
            }
        }
        self.get_order_by_id(order_id)
            .await?
            .ok_or_else(|| CoreError::NotFound("order not found".to_string()))
    }

    pub async fn update_order_shipping_tracking(
        &self,
        order_id: &str,
        tracking_code: &str,
    ) -> Result<OrderRecord, CoreError> {
        let now = Utc::now();
        let now_str = now.to_rfc3339();
        let clean_code: String = tracking_code.trim().chars().take(120).collect();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "UPDATE orders SET shipping_tracking_code = ?1, updated_at = ?2 WHERE id = ?3",
                )
                .bind(&clean_code)
                .bind(&now_str)
                .bind(order_id)
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "UPDATE orders SET shipping_tracking_code = $1, updated_at = $2 WHERE id = $3",
                )
                .bind(&clean_code)
                .bind(now)
                .bind(order_id)
                .execute(pool)
                .await?;
            }
        }
        self.get_order_by_id(order_id)
            .await?
            .ok_or_else(|| CoreError::NotFound("order not found".to_string()))
    }

    // ========================================================================
    // Company Contact Leads
    // ========================================================================

    pub async fn create_contact_lead(
        &self,
        clean: CleanContactLead,
        ip_addr: &str,
    ) -> Result<ContactLeadRecord, CoreError> {
        let id = new_id();
        let now = Utc::now();
        match self {
            Self::Sqlite(pool) => {
                sqlx::query(
                    "INSERT INTO contact_leads (id, name, email, phone, company, subject, message, source_page, status, ip_addr, created_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 'new', ?9, ?10)",
                )
                .bind(&id)
                .bind(&clean.name)
                .bind(&clean.email)
                .bind(&clean.phone)
                .bind(&clean.company)
                .bind(&clean.subject)
                .bind(&clean.message)
                .bind(&clean.source_page)
                .bind(ip_addr)
                .bind(now.to_rfc3339())
                .execute(pool)
                .await?;
            }
            Self::Postgres(pool) => {
                sqlx::query(
                    "INSERT INTO contact_leads (id, name, email, phone, company, subject, message, source_page, status, ip_addr, created_at)
                     VALUES ($1, $2, $3, $4, $5, $6, $7, $8, 'new', $9, $10)",
                )
                .bind(&id)
                .bind(&clean.name)
                .bind(&clean.email)
                .bind(&clean.phone)
                .bind(&clean.company)
                .bind(&clean.subject)
                .bind(&clean.message)
                .bind(&clean.source_page)
                .bind(ip_addr)
                .bind(now)
                .execute(pool)
                .await?;
            }
        }
        Ok(ContactLeadRecord {
            id,
            name: clean.name,
            email: clean.email,
            phone: clean.phone,
            company: clean.company,
            subject: clean.subject,
            message: clean.message,
            source_page: clean.source_page,
            status: "new".to_string(),
            ip_addr: ip_addr.to_string(),
            created_at: now,
        })
    }

    pub async fn list_contact_leads(
        &self,
        status: Option<&str>,
    ) -> Result<Vec<ContactLeadRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, name, email, phone, company, subject, message, source_page, status, ip_addr, created_at
                     FROM contact_leads WHERE (?1 IS NULL OR status = ?1) ORDER BY created_at DESC LIMIT 200",
                )
                .bind(status)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_sqlite_lead).collect())
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, name, email, phone, company, subject, message, source_page, status, ip_addr, created_at
                     FROM contact_leads WHERE ($1::TEXT IS NULL OR status = $1) ORDER BY created_at DESC LIMIT 200",
                )
                .bind(status)
                .fetch_all(pool)
                .await?;
                Ok(rows.iter().map(decode_pg_lead).collect())
            }
        }
    }

    pub async fn update_contact_lead_status(
        &self,
        id: &str,
        status: &str,
    ) -> Result<bool, CoreError> {
        let clean = status.trim().to_ascii_lowercase();
        if !VALID_LEAD_STATUSES.contains(&clean.as_str()) {
            return Err(CoreError::Validation(
                "status must be new, read, replied, or archived".to_string(),
            ));
        }
        let aff = match self {
            Self::Sqlite(pool) => sqlx::query("UPDATE contact_leads SET status = ?1 WHERE id = ?2")
                .bind(&clean)
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => {
                sqlx::query("UPDATE contact_leads SET status = $1 WHERE id = $2")
                    .bind(&clean)
                    .bind(id)
                    .execute(pool)
                    .await?
                    .rows_affected()
            }
        };
        Ok(aff > 0)
    }

    pub async fn delete_contact_lead(&self, id: &str) -> Result<bool, CoreError> {
        let aff = match self {
            Self::Sqlite(pool) => sqlx::query("DELETE FROM contact_leads WHERE id = ?1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("DELETE FROM contact_leads WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(aff > 0)
    }

    // ========================================================================
    // Portfolio Projects & Case Studies
    // ========================================================================

    pub async fn list_portfolio_projects(
        &self,
        status: Option<&str>,
        locale: Option<&str>,
        tag_filter: Option<&str>,
    ) -> Result<Vec<PortfolioProjectRecord>, CoreError> {
        let mut projects = match self {
            Self::Sqlite(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, locale, title, client_name, project_year, role_summary, summary,
                            cover_image_url, gallery_json, tags_json, metrics_json, blocks_json,
                            live_url, status, is_featured, sort_order, created_at, updated_at
                     FROM portfolio_projects
                     WHERE (?1 IS NULL OR status = ?1) AND (?2 IS NULL OR locale = ?2)
                     ORDER BY sort_order ASC, is_featured DESC, updated_at DESC",
                )
                .bind(status)
                .bind(locale)
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_sqlite_project).collect::<Vec<_>>()
            }
            Self::Postgres(pool) => {
                let rows = sqlx::query(
                    "SELECT id, slug, locale, title, client_name, project_year, role_summary, summary,
                            cover_image_url, gallery_json, tags_json, metrics_json, blocks_json,
                            live_url, status, is_featured, sort_order, created_at, updated_at
                     FROM portfolio_projects
                     WHERE ($1::TEXT IS NULL OR status = $1) AND ($2::TEXT IS NULL OR locale = $2)
                     ORDER BY sort_order ASC, is_featured DESC, updated_at DESC",
                )
                .bind(status)
                .bind(locale)
                .fetch_all(pool)
                .await?;
                rows.iter().map(decode_pg_project).collect::<Vec<_>>()
            }
        };
        if let Some(tag) = tag_filter.map(str::trim).filter(|s| !s.is_empty()) {
            let low = tag.to_ascii_lowercase();
            projects.retain(|p| p.tags.iter().any(|t| t.to_ascii_lowercase() == low));
        }
        Ok(projects)
    }

    pub async fn get_published_portfolio_project(
        &self,
        slug: &str,
        locale: &str,
    ) -> Result<Option<PortfolioProjectRecord>, CoreError> {
        match self {
            Self::Sqlite(pool) => {
                let row = sqlx::query(
                    "SELECT id, slug, locale, title, client_name, project_year, role_summary, summary,
                            cover_image_url, gallery_json, tags_json, metrics_json, blocks_json,
                            live_url, status, is_featured, sort_order, created_at, updated_at
                     FROM portfolio_projects WHERE slug = ?1 AND locale = ?2 AND status = 'published' LIMIT 1",
                )
                .bind(slug)
                .bind(locale)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_sqlite_project(&r)))
            }
            Self::Postgres(pool) => {
                let row = sqlx::query(
                    "SELECT id, slug, locale, title, client_name, project_year, role_summary, summary,
                            cover_image_url, gallery_json, tags_json, metrics_json, blocks_json,
                            live_url, status, is_featured, sort_order, created_at, updated_at
                     FROM portfolio_projects WHERE slug = $1 AND locale = $2 AND status = 'published' LIMIT 1",
                )
                .bind(slug)
                .bind(locale)
                .fetch_optional(pool)
                .await?;
                Ok(row.map(|r| decode_pg_project(&r)))
            }
        }
    }

    pub async fn save_portfolio_project(
        &self,
        existing_id: Option<&str>,
        input: SavePortfolioProjectInput,
    ) -> Result<PortfolioProjectRecord, CoreError> {
        let slug = validate_slug(&input.slug, "project")?;
        let locale = validate_locale_code(&input.locale)?;
        let title = input.title.trim();
        if title.is_empty() || title.len() > 200 {
            return Err(CoreError::Validation(
                "project title must be 1..=200 characters".to_string(),
            ));
        }
        let status = input.status.trim().to_ascii_lowercase();
        if !matches!(status.as_str(), "draft" | "published") {
            return Err(CoreError::Validation(
                "project status must be draft or published".to_string(),
            ));
        }
        let live_url =
            validate_safe_external_url(&input.live_url).map_err(CoreError::Validation)?;
        let cover_url =
            validate_safe_external_url(&input.cover_image_url).map_err(CoreError::Validation)?;
        let (clean_blocks, _) = sanitize_blocks_and_extract_text(&input.blocks)?;
        let gallery_val = serde_json::to_value(&input.gallery)
            .map_err(|e| CoreError::Internal(format!("serialize gallery: {e}")))?;
        let tags_val = serde_json::to_value(&input.tags)
            .map_err(|e| CoreError::Internal(format!("serialize tags: {e}")))?;
        let metrics_val = serde_json::to_value(&input.metrics)
            .map_err(|e| CoreError::Internal(format!("serialize metrics: {e}")))?;
        let blocks_val = serde_json::to_value(&clean_blocks)
            .map_err(|e| CoreError::Internal(format!("serialize blocks: {e}")))?;

        let now = Utc::now();
        let id = existing_id.map(ToString::to_string).unwrap_or_else(new_id);
        let client_name: String = input.client_name.trim().chars().take(120).collect();
        let project_year: String = input.project_year.trim().chars().take(24).collect();
        let role_summary: String = input.role_summary.trim().chars().take(160).collect();
        let summary: String = input.summary.trim().chars().take(600).collect();

        match self {
            Self::Sqlite(pool) => {
                let now_str = now.to_rfc3339();
                if existing_id.is_some() {
                    let aff = sqlx::query(
                        "UPDATE portfolio_projects SET slug = ?1, locale = ?2, title = ?3, client_name = ?4,
                                project_year = ?5, role_summary = ?6, summary = ?7, cover_image_url = ?8,
                                gallery_json = ?9, tags_json = ?10, metrics_json = ?11, blocks_json = ?12,
                                live_url = ?13, status = ?14, is_featured = ?15, sort_order = ?16, updated_at = ?17
                         WHERE id = ?18",
                    )
                    .bind(&slug)
                    .bind(&locale)
                    .bind(title)
                    .bind(&client_name)
                    .bind(&project_year)
                    .bind(&role_summary)
                    .bind(&summary)
                    .bind(&cover_url)
                    .bind(gallery_val.to_string())
                    .bind(tags_val.to_string())
                    .bind(metrics_val.to_string())
                    .bind(blocks_val.to_string())
                    .bind(&live_url)
                    .bind(&status)
                    .bind(if input.is_featured { 1_i64 } else { 0_i64 })
                    .bind(input.sort_order)
                    .bind(&now_str)
                    .bind(&id)
                    .execute(pool)
                    .await?
                    .rows_affected();
                    if aff == 0 {
                        return Err(CoreError::NotFound(
                            "portfolio project not found".to_string(),
                        ));
                    }
                } else {
                    sqlx::query(
                        "INSERT INTO portfolio_projects (
                            id, slug, locale, title, client_name, project_year, role_summary, summary,
                            cover_image_url, gallery_json, tags_json, metrics_json, blocks_json,
                            live_url, status, is_featured, sort_order, created_at, updated_at
                        ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?18)",
                    )
                    .bind(&id)
                    .bind(&slug)
                    .bind(&locale)
                    .bind(title)
                    .bind(&client_name)
                    .bind(&project_year)
                    .bind(&role_summary)
                    .bind(&summary)
                    .bind(&cover_url)
                    .bind(gallery_val.to_string())
                    .bind(tags_val.to_string())
                    .bind(metrics_val.to_string())
                    .bind(blocks_val.to_string())
                    .bind(&live_url)
                    .bind(&status)
                    .bind(if input.is_featured { 1_i64 } else { 0_i64 })
                    .bind(input.sort_order)
                    .bind(&now_str)
                    .execute(pool)
                    .await?;
                }
            }
            Self::Postgres(pool) => {
                if existing_id.is_some() {
                    let aff = sqlx::query(
                        "UPDATE portfolio_projects SET slug = $1, locale = $2, title = $3, client_name = $4,
                                project_year = $5, role_summary = $6, summary = $7, cover_image_url = $8,
                                gallery_json = $9, tags_json = $10, metrics_json = $11, blocks_json = $12,
                                live_url = $13, status = $14, is_featured = $15, sort_order = $16, updated_at = $17
                         WHERE id = $18",
                    )
                    .bind(&slug)
                    .bind(&locale)
                    .bind(title)
                    .bind(&client_name)
                    .bind(&project_year)
                    .bind(&role_summary)
                    .bind(&summary)
                    .bind(&cover_url)
                    .bind(&gallery_val)
                    .bind(&tags_val)
                    .bind(&metrics_val)
                    .bind(&blocks_val)
                    .bind(&live_url)
                    .bind(&status)
                    .bind(input.is_featured)
                    .bind(input.sort_order)
                    .bind(now)
                    .bind(&id)
                    .execute(pool)
                    .await?
                    .rows_affected();
                    if aff == 0 {
                        return Err(CoreError::NotFound(
                            "portfolio project not found".to_string(),
                        ));
                    }
                } else {
                    sqlx::query(
                        "INSERT INTO portfolio_projects (
                            id, slug, locale, title, client_name, project_year, role_summary, summary,
                            cover_image_url, gallery_json, tags_json, metrics_json, blocks_json,
                            live_url, status, is_featured, sort_order, created_at, updated_at
                        ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16, $17, $18, $18)",
                    )
                    .bind(&id)
                    .bind(&slug)
                    .bind(&locale)
                    .bind(title)
                    .bind(&client_name)
                    .bind(&project_year)
                    .bind(&role_summary)
                    .bind(&summary)
                    .bind(&cover_url)
                    .bind(&gallery_val)
                    .bind(&tags_val)
                    .bind(&metrics_val)
                    .bind(&blocks_val)
                    .bind(&live_url)
                    .bind(&status)
                    .bind(input.is_featured)
                    .bind(input.sort_order)
                    .bind(now)
                    .execute(pool)
                    .await?;
                }
            }
        }

        Ok(PortfolioProjectRecord {
            id,
            slug,
            locale,
            title: title.to_string(),
            client_name,
            project_year,
            role_summary,
            summary,
            cover_image_url: cover_url,
            gallery: input.gallery,
            tags: input.tags,
            metrics: input.metrics,
            blocks: clean_blocks,
            live_url,
            status,
            is_featured: input.is_featured,
            sort_order: input.sort_order,
            created_at: now,
            updated_at: now,
        })
    }

    pub async fn delete_portfolio_project(&self, id: &str) -> Result<bool, CoreError> {
        let aff = match self {
            Self::Sqlite(pool) => sqlx::query("DELETE FROM portfolio_projects WHERE id = ?1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
            Self::Postgres(pool) => sqlx::query("DELETE FROM portfolio_projects WHERE id = $1")
                .bind(id)
                .execute(pool)
                .await?
                .rows_affected(),
        };
        Ok(aff > 0)
    }
}

// ============================================================================
// Row Decoders
// ============================================================================

fn decode_sqlite_product(r: &sqlx::sqlite::SqliteRow) -> ProductRecord {
    let blocks_raw: String = r.try_get("blocks_json").unwrap_or_else(|_| "[]".into());
    let gal_raw: String = r
        .try_get("gallery_urls_json")
        .unwrap_or_else(|_| "[]".into());
    let feat: i64 = r.try_get("is_featured").unwrap_or(0);
    ProductRecord {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".into()),
        title: r.try_get("title").unwrap_or_default(),
        summary: r.try_get("summary").unwrap_or_default(),
        blocks: serde_json::from_str(&blocks_raw).unwrap_or_default(),
        status: r.try_get("status").unwrap_or_else(|_| "draft".into()),
        featured_image_url: r.try_get("featured_image_url").unwrap_or_default(),
        gallery_urls: serde_json::from_str(&gal_raw).unwrap_or_default(),
        is_featured: feat != 0,
        variants: Vec::new(),
        min_price: 0,
        total_stock: 0,
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
        updated_at: parse_dt(&r.try_get::<String, _>("updated_at").unwrap_or_default()),
    }
}

fn decode_pg_product(r: &sqlx::postgres::PgRow) -> ProductRecord {
    let blocks_v: Value = r.try_get("blocks_json").unwrap_or_else(|_| json!([]));
    let gal_v: Value = r.try_get("gallery_urls_json").unwrap_or_else(|_| json!([]));
    ProductRecord {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".into()),
        title: r.try_get("title").unwrap_or_default(),
        summary: r.try_get("summary").unwrap_or_default(),
        blocks: serde_json::from_value(blocks_v).unwrap_or_default(),
        status: r.try_get("status").unwrap_or_else(|_| "draft".into()),
        featured_image_url: r.try_get("featured_image_url").unwrap_or_default(),
        gallery_urls: serde_json::from_value(gal_v).unwrap_or_default(),
        is_featured: r.try_get("is_featured").unwrap_or(false),
        variants: Vec::new(),
        min_price: 0,
        total_stock: 0,
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_variant(r: &sqlx::sqlite::SqliteRow) -> ProductVariantRecord {
    let attrs_raw: String = r.try_get("attributes_json").unwrap_or_else(|_| "{}".into());
    let active: i64 = r.try_get("is_active").unwrap_or(1);
    ProductVariantRecord {
        id: r.try_get("id").unwrap_or_default(),
        product_id: r.try_get("product_id").unwrap_or_default(),
        sku: r.try_get("sku").unwrap_or_default(),
        title: r.try_get("title").unwrap_or_default(),
        attributes: serde_json::from_str(&attrs_raw).unwrap_or_default(),
        price_amount: r.try_get("price_amount").unwrap_or(0),
        compare_at_amount: r.try_get("compare_at_amount").unwrap_or(None),
        stock_qty: r.try_get("stock_qty").unwrap_or(0),
        is_active: active != 0,
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
        updated_at: parse_dt(&r.try_get::<String, _>("updated_at").unwrap_or_default()),
    }
}

fn decode_pg_variant(r: &sqlx::postgres::PgRow) -> ProductVariantRecord {
    let attrs_v: Value = r.try_get("attributes_json").unwrap_or_else(|_| json!({}));
    ProductVariantRecord {
        id: r.try_get("id").unwrap_or_default(),
        product_id: r.try_get("product_id").unwrap_or_default(),
        sku: r.try_get("sku").unwrap_or_default(),
        title: r.try_get("title").unwrap_or_default(),
        attributes: serde_json::from_value(attrs_v).unwrap_or_default(),
        price_amount: r.try_get("price_amount").unwrap_or(0),
        compare_at_amount: r.try_get("compare_at_amount").unwrap_or(None),
        stock_qty: r.try_get("stock_qty").unwrap_or(0),
        is_active: r.try_get("is_active").unwrap_or(true),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_coupon(r: &sqlx::sqlite::SqliteRow) -> CouponRecord {
    let dt: String = r
        .try_get("discount_type")
        .unwrap_or_else(|_| "fixed".into());
    let active: i64 = r.try_get("is_active").unwrap_or(1);
    CouponRecord {
        id: r.try_get("id").unwrap_or_default(),
        code: r.try_get("code").unwrap_or_default(),
        discount_type: if dt == "percent" {
            DiscountType::Percent
        } else {
            DiscountType::Fixed
        },
        discount_value: r.try_get("discount_value").unwrap_or(0),
        min_order_amount: r.try_get("min_order_amount").unwrap_or(0),
        max_discount_amount: r.try_get("max_discount_amount").unwrap_or(None),
        usage_limit: r.try_get("usage_limit").unwrap_or(None),
        used_count: r.try_get("used_count").unwrap_or(0),
        expires_at: parse_opt_dt(r.try_get("expires_at").unwrap_or(None)),
        is_active: active != 0,
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
    }
}

fn decode_pg_coupon(r: &sqlx::postgres::PgRow) -> CouponRecord {
    let dt: String = r
        .try_get("discount_type")
        .unwrap_or_else(|_| "fixed".into());
    CouponRecord {
        id: r.try_get("id").unwrap_or_default(),
        code: r.try_get("code").unwrap_or_default(),
        discount_type: if dt == "percent" {
            DiscountType::Percent
        } else {
            DiscountType::Fixed
        },
        discount_value: r.try_get("discount_value").unwrap_or(0),
        min_order_amount: r.try_get("min_order_amount").unwrap_or(0),
        max_discount_amount: r.try_get("max_discount_amount").unwrap_or(None),
        usage_limit: r.try_get("usage_limit").unwrap_or(None),
        used_count: r.try_get("used_count").unwrap_or(0),
        expires_at: r.try_get("expires_at").unwrap_or(None),
        is_active: r.try_get("is_active").unwrap_or(true),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_order(r: &sqlx::sqlite::SqliteRow) -> OrderRecord {
    OrderRecord {
        id: r.try_get("id").unwrap_or_default(),
        order_number: r.try_get("order_number").unwrap_or_default(),
        customer_name: r.try_get("customer_name").unwrap_or_default(),
        customer_email: r.try_get("customer_email").unwrap_or_default(),
        customer_phone: r.try_get("customer_phone").unwrap_or_default(),
        shipping_address: r.try_get("shipping_address").unwrap_or_default(),
        shipping_provider: r
            .try_get("shipping_provider")
            .unwrap_or_else(|_| "builtin".into()),
        shipping_service: r.try_get("shipping_service").unwrap_or_default(),
        shipping_tracking_code: r.try_get("shipping_tracking_code").unwrap_or_default(),
        note: r.try_get("note").unwrap_or_default(),
        payment_method: r.try_get("payment_method").unwrap_or_default(),
        payment_status: r.try_get("payment_status").unwrap_or_default(),
        order_status: r.try_get("order_status").unwrap_or_default(),
        currency: r.try_get("currency").unwrap_or_else(|_| "VND".into()),
        subtotal_amount: r.try_get("subtotal_amount").unwrap_or(0),
        discount_amount: r.try_get("discount_amount").unwrap_or(0),
        shipping_amount: r.try_get("shipping_amount").unwrap_or(0),
        total_amount: r.try_get("total_amount").unwrap_or(0),
        coupon_code: r.try_get("coupon_code").unwrap_or(None),
        vietqr_payload: r.try_get("vietqr_payload").unwrap_or_default(),
        vietqr_reference: r.try_get("vietqr_reference").unwrap_or_default(),
        vietqr_svg: None,
        items: Vec::new(),
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
        updated_at: parse_dt(&r.try_get::<String, _>("updated_at").unwrap_or_default()),
    }
}

fn decode_pg_order(r: &sqlx::postgres::PgRow) -> OrderRecord {
    OrderRecord {
        id: r.try_get("id").unwrap_or_default(),
        order_number: r.try_get("order_number").unwrap_or_default(),
        customer_name: r.try_get("customer_name").unwrap_or_default(),
        customer_email: r.try_get("customer_email").unwrap_or_default(),
        customer_phone: r.try_get("customer_phone").unwrap_or_default(),
        shipping_address: r.try_get("shipping_address").unwrap_or_default(),
        shipping_provider: r
            .try_get("shipping_provider")
            .unwrap_or_else(|_| "builtin".into()),
        shipping_service: r.try_get("shipping_service").unwrap_or_default(),
        shipping_tracking_code: r.try_get("shipping_tracking_code").unwrap_or_default(),
        note: r.try_get("note").unwrap_or_default(),
        payment_method: r.try_get("payment_method").unwrap_or_default(),
        payment_status: r.try_get("payment_status").unwrap_or_default(),
        order_status: r.try_get("order_status").unwrap_or_default(),
        currency: r.try_get("currency").unwrap_or_else(|_| "VND".into()),
        subtotal_amount: r.try_get("subtotal_amount").unwrap_or(0),
        discount_amount: r.try_get("discount_amount").unwrap_or(0),
        shipping_amount: r.try_get("shipping_amount").unwrap_or(0),
        total_amount: r.try_get("total_amount").unwrap_or(0),
        coupon_code: r.try_get("coupon_code").unwrap_or(None),
        vietqr_payload: r.try_get("vietqr_payload").unwrap_or_default(),
        vietqr_reference: r.try_get("vietqr_reference").unwrap_or_default(),
        vietqr_svg: None,
        items: Vec::new(),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_order_item(r: &sqlx::sqlite::SqliteRow) -> OrderItemRecord {
    OrderItemRecord {
        id: r.try_get("id").unwrap_or_default(),
        order_id: r.try_get("order_id").unwrap_or_default(),
        product_id: r.try_get("product_id").unwrap_or_default(),
        variant_id: r.try_get("variant_id").unwrap_or_default(),
        sku: r.try_get("sku").unwrap_or_default(),
        product_title: r.try_get("product_title").unwrap_or_default(),
        variant_title: r.try_get("variant_title").unwrap_or_default(),
        unit_price: r.try_get("unit_price").unwrap_or(0),
        quantity: r.try_get("quantity").unwrap_or(1),
        line_total: r.try_get("line_total").unwrap_or(0),
    }
}

fn decode_pg_order_item(r: &sqlx::postgres::PgRow) -> OrderItemRecord {
    OrderItemRecord {
        id: r.try_get("id").unwrap_or_default(),
        order_id: r.try_get("order_id").unwrap_or_default(),
        product_id: r.try_get("product_id").unwrap_or_default(),
        variant_id: r.try_get("variant_id").unwrap_or_default(),
        sku: r.try_get("sku").unwrap_or_default(),
        product_title: r.try_get("product_title").unwrap_or_default(),
        variant_title: r.try_get("variant_title").unwrap_or_default(),
        unit_price: r.try_get("unit_price").unwrap_or(0),
        quantity: r.try_get("quantity").unwrap_or(1),
        line_total: r.try_get("line_total").unwrap_or(0),
    }
}

fn decode_sqlite_lead(r: &sqlx::sqlite::SqliteRow) -> ContactLeadRecord {
    ContactLeadRecord {
        id: r.try_get("id").unwrap_or_default(),
        name: r.try_get("name").unwrap_or_default(),
        email: r.try_get("email").unwrap_or_default(),
        phone: r.try_get("phone").unwrap_or_default(),
        company: r.try_get("company").unwrap_or_default(),
        subject: r.try_get("subject").unwrap_or_default(),
        message: r.try_get("message").unwrap_or_default(),
        source_page: r.try_get("source_page").unwrap_or_default(),
        status: r.try_get("status").unwrap_or_else(|_| "new".into()),
        ip_addr: r.try_get("ip_addr").unwrap_or_default(),
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
    }
}

fn decode_pg_lead(r: &sqlx::postgres::PgRow) -> ContactLeadRecord {
    ContactLeadRecord {
        id: r.try_get("id").unwrap_or_default(),
        name: r.try_get("name").unwrap_or_default(),
        email: r.try_get("email").unwrap_or_default(),
        phone: r.try_get("phone").unwrap_or_default(),
        company: r.try_get("company").unwrap_or_default(),
        subject: r.try_get("subject").unwrap_or_default(),
        message: r.try_get("message").unwrap_or_default(),
        source_page: r.try_get("source_page").unwrap_or_default(),
        status: r.try_get("status").unwrap_or_else(|_| "new".into()),
        ip_addr: r.try_get("ip_addr").unwrap_or_default(),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
    }
}

fn decode_sqlite_project(r: &sqlx::sqlite::SqliteRow) -> PortfolioProjectRecord {
    let gal: String = r.try_get("gallery_json").unwrap_or_else(|_| "[]".into());
    let tags: String = r.try_get("tags_json").unwrap_or_else(|_| "[]".into());
    let metrics: String = r.try_get("metrics_json").unwrap_or_else(|_| "[]".into());
    let blocks: String = r.try_get("blocks_json").unwrap_or_else(|_| "[]".into());
    let feat: i64 = r.try_get("is_featured").unwrap_or(0);
    PortfolioProjectRecord {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".into()),
        title: r.try_get("title").unwrap_or_default(),
        client_name: r.try_get("client_name").unwrap_or_default(),
        project_year: r.try_get("project_year").unwrap_or_default(),
        role_summary: r.try_get("role_summary").unwrap_or_default(),
        summary: r.try_get("summary").unwrap_or_default(),
        cover_image_url: r.try_get("cover_image_url").unwrap_or_default(),
        gallery: serde_json::from_str(&gal).unwrap_or_default(),
        tags: serde_json::from_str(&tags).unwrap_or_default(),
        metrics: serde_json::from_str(&metrics).unwrap_or_default(),
        blocks: serde_json::from_str(&blocks).unwrap_or_default(),
        live_url: r.try_get("live_url").unwrap_or_default(),
        status: r.try_get("status").unwrap_or_else(|_| "draft".into()),
        is_featured: feat != 0,
        sort_order: r.try_get("sort_order").unwrap_or(0),
        created_at: parse_dt(&r.try_get::<String, _>("created_at").unwrap_or_default()),
        updated_at: parse_dt(&r.try_get::<String, _>("updated_at").unwrap_or_default()),
    }
}

fn decode_pg_project(r: &sqlx::postgres::PgRow) -> PortfolioProjectRecord {
    let gal: Value = r.try_get("gallery_json").unwrap_or_else(|_| json!([]));
    let tags: Value = r.try_get("tags_json").unwrap_or_else(|_| json!([]));
    let metrics: Value = r.try_get("metrics_json").unwrap_or_else(|_| json!([]));
    let blocks: Value = r.try_get("blocks_json").unwrap_or_else(|_| json!([]));
    PortfolioProjectRecord {
        id: r.try_get("id").unwrap_or_default(),
        slug: r.try_get("slug").unwrap_or_default(),
        locale: r.try_get("locale").unwrap_or_else(|_| "vi".into()),
        title: r.try_get("title").unwrap_or_default(),
        client_name: r.try_get("client_name").unwrap_or_default(),
        project_year: r.try_get("project_year").unwrap_or_default(),
        role_summary: r.try_get("role_summary").unwrap_or_default(),
        summary: r.try_get("summary").unwrap_or_default(),
        cover_image_url: r.try_get("cover_image_url").unwrap_or_default(),
        gallery: serde_json::from_value(gal).unwrap_or_default(),
        tags: serde_json::from_value(tags).unwrap_or_default(),
        metrics: serde_json::from_value(metrics).unwrap_or_default(),
        blocks: serde_json::from_value(blocks).unwrap_or_default(),
        live_url: r.try_get("live_url").unwrap_or_default(),
        status: r.try_get("status").unwrap_or_else(|_| "draft".into()),
        is_featured: r.try_get("is_featured").unwrap_or(false),
        sort_order: r.try_get("sort_order").unwrap_or(0),
        created_at: r.try_get("created_at").unwrap_or_else(|_| Utc::now()),
        updated_at: r.try_get("updated_at").unwrap_or_else(|_| Utc::now()),
    }
}
