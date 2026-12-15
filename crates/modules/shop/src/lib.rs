use qrcode::render::svg;
use qrcode::QrCode;
use serde::{Deserialize, Serialize};
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ModuleMeta {
    pub id: &'static str,
    pub name_vi: &'static str,
    pub name_en: &'static str,
    pub description_vi: &'static str,
    pub description_en: &'static str,
    pub default_theme: &'static str,
}

pub const MODULE_META: ModuleMeta = ModuleMeta {
    id: "shop",
    name_vi: "Cửa hàng Online",
    name_en: "Online Shop",
    description_vi: "Sản phẩm, biến thể, tồn kho, giỏ hàng, đơn hàng, mã giảm giá, COD & VietQR (tính tiền số nguyên ở server).",
    description_en: "Products, variants, inventory, cart, orders, coupons, COD & VietQR (server-side integer money).",
    default_theme: "ferrous-atelier",
};

#[derive(Debug, Error)]
pub enum ShopCalcError {
    #[error("cart is empty")]
    EmptyCart,
    #[error("invalid quantity or price")]
    InvalidInput(String),
    #[error("integer arithmetic overflow in order calculation")]
    Overflow,
    #[error("coupon cannot be applied: {0}")]
    CouponInvalid(String),
    #[error("invalid VietQR configuration: {0}")]
    InvalidVietQr(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ShopConfig {
    pub currency: String,
    pub default_shipping_fee: i64,
    pub free_shipping_threshold: i64,
    pub cod_enabled: bool,
    pub vietqr_enabled: bool,
    /// 6-digit NAPAS Bank BIN (e.g. `970436` for Vietcombank, `970415` VietinBank, `970422` MB Bank).
    pub bank_bin: String,
    pub bank_account: String,
    pub bank_account_name: String,
    pub bank_name: String,
}

impl Default for ShopConfig {
    fn default() -> Self {
        Self {
            currency: "VND".to_string(),
            default_shipping_fee: 30_000,
            free_shipping_threshold: 500_000,
            cod_enabled: true,
            vietqr_enabled: true,
            bank_bin: "970422".to_string(),
            bank_account: "".to_string(),
            bank_account_name: "".to_string(),
            bank_name: "MB Bank".to_string(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DiscountType {
    Fixed,
    Percent,
}

#[derive(Debug, Clone)]
pub struct PricedLineInput {
    pub unit_price: i64,
    pub quantity: i64,
}

#[derive(Debug, Clone)]
pub struct CouponRule {
    pub code: String,
    pub discount_type: DiscountType,
    pub discount_value: i64,
    pub min_order_amount: i64,
    pub max_discount_amount: Option<i64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OrderTotals {
    pub subtotal_amount: i64,
    pub discount_amount: i64,
    pub shipping_amount: i64,
    pub total_amount: i64,
}

/// Strictly server-side integer (`i64`) order pricing engine with checked arithmetic (zero floats!).
pub fn calculate_order_totals(
    lines: &[PricedLineInput],
    coupon: Option<&CouponRule>,
    default_shipping_fee: i64,
    free_shipping_threshold: i64,
) -> Result<OrderTotals, ShopCalcError> {
    if lines.is_empty() {
        return Err(ShopCalcError::EmptyCart);
    }
    if default_shipping_fee < 0 || free_shipping_threshold < 0 {
        return Err(ShopCalcError::InvalidInput(
            "shipping settings cannot be negative".to_string(),
        ));
    }

    let mut subtotal: i64 = 0;
    for line in lines {
        if line.unit_price < 0 || line.quantity <= 0 || line.quantity > 10_000 {
            return Err(ShopCalcError::InvalidInput(
                "unit_price must be >= 0 and quantity must be 1..=10000".to_string(),
            ));
        }
        let line_total = line
            .unit_price
            .checked_mul(line.quantity)
            .ok_or(ShopCalcError::Overflow)?;
        subtotal = subtotal
            .checked_add(line_total)
            .ok_or(ShopCalcError::Overflow)?;
    }

    let discount = if let Some(c) = coupon {
        if subtotal < c.min_order_amount {
            return Err(ShopCalcError::CouponInvalid(format!(
                "minimum order amount {} not met",
                c.min_order_amount
            )));
        }
        let raw_disc = match c.discount_type {
            DiscountType::Fixed => {
                if c.discount_value <= 0 {
                    return Err(ShopCalcError::CouponInvalid(
                        "discount value must be positive".to_string(),
                    ));
                }
                c.discount_value
            }
            DiscountType::Percent => {
                if !(1..=100).contains(&c.discount_value) {
                    return Err(ShopCalcError::CouponInvalid(
                        "percent discount must be 1..=100".to_string(),
                    ));
                }
                subtotal
                    .checked_mul(c.discount_value)
                    .ok_or(ShopCalcError::Overflow)?
                    / 100
            }
        };
        let capped = match c.max_discount_amount {
            Some(cap) if cap >= 0 => raw_disc.min(cap),
            _ => raw_disc,
        };
        capped.min(subtotal)
    } else {
        0
    };

    let after_discount = subtotal
        .checked_sub(discount)
        .ok_or(ShopCalcError::Overflow)?;

    let shipping = if free_shipping_threshold > 0 && after_discount >= free_shipping_threshold {
        0
    } else {
        default_shipping_fee
    };

    let total = after_discount
        .checked_add(shipping)
        .ok_or(ShopCalcError::Overflow)?;

    Ok(OrderTotals {
        subtotal_amount: subtotal,
        discount_amount: discount,
        shipping_amount: shipping,
        total_amount: total,
    })
}

fn tlv(id: &str, value: &str) -> Result<String, ShopCalcError> {
    let len = value.len();
    if len > 99 {
        return Err(ShopCalcError::InvalidVietQr(format!(
            "TLV field {id} exceeds 99 bytes"
        )));
    }
    Ok(format!("{id}{len:02}{value}"))
}

/// Computes EMVCo CRC-16/CCITT-FALSE (polynomial `0x1021`, initial `0xFFFF`).
pub fn crc16_ccitt_false(data: &[u8]) -> u16 {
    let mut crc: u16 = 0xFFFF;
    for &byte in data {
        crc ^= u16::from(byte) << 8;
        for _ in 0..8 {
            if (crc & 0x8000) != 0 {
                crc = (crc << 1) ^ 0x1021;
            } else {
                crc <<= 1;
            }
        }
    }
    crc
}

/// Builds a standards-compliant NAPAS 247 / EMVCo VietQR payload string (`QRIBFTTA`, currency `704` VND,
/// integer amount, transfer reference, and CRC-16/CCITT-FALSE checksum).
pub fn build_vietqr_emvco_payload(
    bank_bin: &str,
    account_number: &str,
    amount_vnd: i64,
    reference: &str,
) -> Result<String, ShopCalcError> {
    let bin = bank_bin.trim();
    if bin.len() != 6 || !bin.chars().all(|c| c.is_ascii_digit()) {
        return Err(ShopCalcError::InvalidVietQr(
            "bank_bin must be a 6-digit NAPAS BIN (e.g. 970422)".to_string(),
        ));
    }
    let acct: String = account_number
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .collect();
    if acct.is_empty() || acct.len() > 25 {
        return Err(ShopCalcError::InvalidVietQr(
            "bank_account must be 1..=25 alphanumeric characters".to_string(),
        ));
    }
    if amount_vnd < 0 {
        return Err(ShopCalcError::InvalidVietQr(
            "amount_vnd cannot be negative".to_string(),
        ));
    }
    let clean_ref: String = reference
        .trim()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '_'))
        .take(50)
        .collect();

    // Tag 38: Merchant Account Information (NAPAS GUID A000000727 + beneficiary + service QRIBFTTA)
    let beneficiary = format!("{}{}", tlv("00", bin)?, tlv("01", &acct)?);
    let napas_info = format!(
        "{}{}{}",
        tlv("00", "A000000727")?,
        tlv("01", &beneficiary)?,
        tlv("02", "QRIBFTTA")?
    );

    let mut body = String::new();
    body.push_str(&tlv("00", "01")?); // Payload Format Indicator
    body.push_str(&tlv("01", "12")?); // Dynamic QR (12)
    body.push_str(&tlv("38", &napas_info)?);
    body.push_str(&tlv("53", "704")?); // VND numeric ISO 4217 code
    if amount_vnd > 0 {
        body.push_str(&tlv("54", &amount_vnd.to_string())?);
    }
    body.push_str(&tlv("58", "VN")?);
    if !clean_ref.is_empty() {
        let purpose = tlv("08", &clean_ref)?;
        body.push_str(&tlv("62", &purpose)?);
    }
    body.push_str("6304");
    let crc = crc16_ccitt_false(body.as_bytes());
    Ok(format!("{body}{crc:04X}"))
}

/// Renders an EMVCo VietQR payload directly to an offline standalone SVG (zero third-party calls).
pub fn render_vietqr_svg(payload: &str) -> Result<String, ShopCalcError> {
    let code = QrCode::new(payload.as_bytes())
        .map_err(|e| ShopCalcError::InvalidVietQr(format!("QR encode failed: {e}")))?;
    Ok(code
        .render::<svg::Color<'_>>()
        .min_dimensions(220, 220)
        .dark_color(svg::Color("#0F172A"))
        .light_color(svg::Color("#FFFFFF"))
        .build())
}

/// Formats integer minor-unit currency cleanly (e.g. `450000` -> `450.000 ₫` for VND).
pub fn format_money_int(amount: i64, currency: &str) -> String {
    let neg = amount < 0;
    let digits = amount.unsigned_abs().to_string();
    let mut grouped = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, ch) in digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(ch);
    }
    let formatted: String = grouped.chars().rev().collect();
    let sign = if neg { "-" } else { "" };
    if currency.eq_ignore_ascii_case("VND") {
        format!("{sign}{formatted} ₫")
    } else {
        format!("{sign}{formatted} {currency}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn server_side_integer_order_totals_with_percent_coupon_cap_and_free_shipping(
    ) -> Result<(), ShopCalcError> {
        let lines = vec![
            PricedLineInput {
                unit_price: 250_000,
                quantity: 2,
            },
            PricedLineInput {
                unit_price: 100_000,
                quantity: 1,
            },
        ];
        // Subtotal = 600_000; 20% = 120_000, capped at 80_000 => after_discount = 520_000 >= 500_000 => free ship!
        let coupon = CouponRule {
            code: "RUST20".to_string(),
            discount_type: DiscountType::Percent,
            discount_value: 20,
            min_order_amount: 300_000,
            max_discount_amount: Some(80_000),
        };
        let totals = calculate_order_totals(&lines, Some(&coupon), 30_000, 500_000)?;
        assert_eq!(totals.subtotal_amount, 600_000);
        assert_eq!(totals.discount_amount, 80_000);
        assert_eq!(totals.shipping_amount, 0);
        assert_eq!(totals.total_amount, 520_000);

        // Overflow must return Err, never wrap or panic!
        let overflow = calculate_order_totals(
            &[PricedLineInput {
                unit_price: i64::MAX,
                quantity: 2,
            }],
            None,
            0,
            0,
        );
        assert!(overflow.is_err());
        Ok(())
    }

    #[test]
    fn vietqr_emvco_payload_has_valid_crc16_and_renders_svg() -> Result<(), ShopCalcError> {
        let payload = build_vietqr_emvco_payload("970422", "0123456789", 520_000, "FC-2026-0001")?;
        assert!(payload.starts_with("000201010212"));
        assert!(payload.contains("A000000727"));
        assert!(payload.contains("5303704"));
        assert!(payload.contains("5406520000"));
        assert!(payload.contains("FC-2026-0001"));

        // Verify trailing 4 hex chars equal CRC16-CCITT-FALSE of preceding bytes
        let split_at = payload.len().saturating_sub(4);
        let prefix = payload.get(..split_at).unwrap_or("");
        let crc_hex = payload.get(split_at..).unwrap_or("");
        assert_eq!(
            format!("{:04X}", crc16_ccitt_false(prefix.as_bytes())),
            crc_hex
        );

        let svg_xml = render_vietqr_svg(&payload)?;
        assert!(svg_xml.contains("<svg") && svg_xml.contains("</svg>"));
        assert_eq!(format_money_int(520_000, "VND"), "520.000 ₫");
        Ok(())
    }
}
