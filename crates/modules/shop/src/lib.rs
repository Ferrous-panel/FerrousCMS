use serde::{Deserialize, Serialize};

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
