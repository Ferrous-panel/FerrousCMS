use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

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
    id: "news",
    name_vi: "Tin tức & Tạp chí",
    name_en: "News & Editorial",
    description_vi: "Chuyên mục, thẻ, hồ sơ tác giả, bài nổi bật, tìm kiếm FTS, RSS & sitemap.",
    description_en:
        "Categories, tags, author profiles, featured stories, FTS search, RSS & sitemap.",
    default_theme: "ferrous-press",
};

#[derive(Debug, Clone)]
pub struct RssChannel {
    pub title: String,
    pub link: String,
    pub description: String,
    pub language: String,
}

#[derive(Debug, Clone)]
pub struct RssItem {
    pub title: String,
    pub link: String,
    pub guid: String,
    pub description: String,
    pub pub_date_rfc2822: String,
}

#[derive(Debug, Clone)]
pub struct SitemapUrl {
    pub loc: String,
    pub lastmod: String,
    pub changefreq: &'static str,
    pub priority: &'static str,
}

pub fn escape_xml(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            c if !c.is_control() || matches!(c, '\n' | '\r' | '\t') => out.push(c),
            _ => {}
        }
    }
    out
}

/// Renders a standards-compliant RSS 2.0 XML document with strict XML escaping.
pub fn render_rss_xml(channel: &RssChannel, items: &[RssItem]) -> String {
    let mut xml = String::with_capacity(1024 + items.len() * 256);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<rss version=\"2.0\" xmlns:atom=\"http://www.w3.org/2005/Atom\">\n");
    xml.push_str("  <channel>\n");
    let _ = writeln!(xml, "    <title>{}</title>", escape_xml(&channel.title));
    let _ = writeln!(xml, "    <link>{}</link>", escape_xml(&channel.link));
    let _ = writeln!(
        xml,
        "    <description>{}</description>",
        escape_xml(&channel.description)
    );
    let _ = writeln!(
        xml,
        "    <language>{}</language>",
        escape_xml(&channel.language)
    );
    let _ = writeln!(
        xml,
        "    <atom:link href=\"{}/rss.xml\" rel=\"self\" type=\"application/rss+xml\" />",
        escape_xml(channel.link.trim_end_matches('/'))
    );
    for it in items {
        xml.push_str("    <item>\n");
        let _ = writeln!(xml, "      <title>{}</title>", escape_xml(&it.title));
        let _ = writeln!(xml, "      <link>{}</link>", escape_xml(&it.link));
        let _ = writeln!(
            xml,
            "      <guid isPermaLink=\"true\">{}</guid>",
            escape_xml(&it.guid)
        );
        let _ = writeln!(
            xml,
            "      <description>{}</description>",
            escape_xml(&it.description)
        );
        let _ = writeln!(
            xml,
            "      <pubDate>{}</pubDate>",
            escape_xml(&it.pub_date_rfc2822)
        );
        xml.push_str("    </item>\n");
    }
    xml.push_str("  </channel>\n</rss>\n");
    xml
}

/// Renders a standards-compliant `sitemap.xml` urlset.
pub fn render_sitemap_xml(urls: &[SitemapUrl]) -> String {
    let mut xml = String::with_capacity(512 + urls.len() * 180);
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str("<urlset xmlns=\"http://www.sitemaps.org/schemas/sitemap/0.9\">\n");
    for u in urls {
        xml.push_str("  <url>\n");
        let _ = writeln!(xml, "    <loc>{}</loc>", escape_xml(&u.loc));
        let _ = writeln!(xml, "    <lastmod>{}</lastmod>", escape_xml(&u.lastmod));
        let _ = writeln!(xml, "    <changefreq>{}</changefreq>", u.changefreq);
        let _ = writeln!(xml, "    <priority>{}</priority>", u.priority);
        xml.push_str("  </url>\n");
    }
    xml.push_str("</urlset>\n");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rss_and_sitemap_escape_xml_entities_safely() {
        let ch = RssChannel {
            title: "Tin <Rust> & Bảo mật".to_string(),
            link: "https://news.example.com".to_string(),
            description: "Bản tin \"Ferrous\"".to_string(),
            language: "vi".to_string(),
        };
        let rss = render_rss_xml(
            &ch,
            &[RssItem {
                title: "Bài <script>1</script>".to_string(),
                link: "https://news.example.com/p/post/bai-1?lang=vi&ref=rss".to_string(),
                guid: "https://news.example.com/p/post/bai-1".to_string(),
                description: "Mô tả & tóm tắt".to_string(),
                pub_date_rfc2822: "Mon, 14 Dec 2026 12:00:00 +0000".to_string(),
            }],
        );
        assert!(rss.contains("<rss version=\"2.0\""));
        assert!(rss.contains("Tin &lt;Rust&gt; &amp; Bảo mật"));
        assert!(!rss.contains("<script>"));
        assert!(rss.contains("lang=vi&amp;ref=rss"));

        let sm = render_sitemap_xml(&[SitemapUrl {
            loc: "https://news.example.com/?lang=vi&page=1".to_string(),
            lastmod: "2026-12-14".to_string(),
            changefreq: "daily",
            priority: "1.0",
        }]);
        assert!(sm.contains("<urlset"));
        assert!(sm.contains("lang=vi&amp;page=1"));
    }
}
