use fingerbox_host::profile_bookmarks::Bookmark;
use serde::Serialize;
use std::{
    fs, io,
    path::{Path, PathBuf},
};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkbenchData {
    pub id: String,
    pub seq: i64,
    pub name: String,
    pub group_name: String,
    pub remark: String,
    pub platform: String,
    pub username: String,
    pub fa_secret_key: String,
    pub open_urls: Vec<String>,
    pub primary_url: String,
    pub has_proxy: bool,
    pub proxy_type: String,
    pub proxy_source_label: String,
    pub proxy_ok: bool,
    pub ip: String,
    pub country_name: String,
    pub city: String,
    pub time_zone: String,
    pub core_version: String,
    pub os_name: String,
    pub local_cookie_count: usize,
    pub bookmarks: Vec<Bookmark>,
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

pub fn normalize_launch_url(raw: &str) -> String {
    let t = raw.trim();
    if t.is_empty() {
        return String::new();
    }
    let lower = t.to_ascii_lowercase();
    if lower.starts_with("http://")
        || lower.starts_with("https://")
        || lower.starts_with("chrome-extension://")
    {
        return t.to_owned();
    }
    // Domain-like string (e.g. "example.com/login")
    let host_part = t.split(['/', ':', '?', '#']).next().unwrap_or("");
    if host_part.contains('.')
        && host_part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
        && !host_part.starts_with('.')
        && !host_part.ends_with('.')
    {
        return format!("https://{t}");
    }
    let preset = match lower.as_str() {
        "gmail邮箱" | "gmail" => "https://accounts.google.com/",
        "outlook邮箱" => "https://login.live.com/login.srf",
        "yahoo邮箱" => "https://login.yahoo.com/",
        "proton mail" => "https://account.proton.me/login",
        "icloud" => "https://www.icloud.com/",
        "zoho邮箱" => "https://accounts.zoho.com/signin",
        "网易邮箱" => "https://mail.163.com/",
        "qq邮箱" => "https://mail.qq.com/",
        "新浪邮箱" => "https://mail.sina.com.cn/",
        "139邮箱" => "https://mail.10086.cn/",
        "189邮箱" => "https://mail.189.cn/",
        "google" => "https://www.google.com/",
        "youtube" => "https://www.youtube.com/",
        "抖音" => "https://www.douyin.com/",
        "抖店" => "https://fxg.jinritemai.com/",
        "小红书" => "https://www.xiaohongshu.com/",
        "快手" => "https://www.kuaishou.com/",
        "淘宝/天猫" => "https://login.taobao.com/",
        "拼多多" => "https://mms.pinduoduo.com/",
        "微博" => "https://passport.weibo.com/",
        "知乎" => "https://www.zhihu.com/",
        "哔哩哔哩" => "https://www.bilibili.com/",
        "tiktok" => "https://www.tiktok.com/",
        "tiktok shop美国" => "https://seller-us.tiktok.com/account/login",
        "tiktok shop跨境" => "https://seller.tiktokshopglobalselling.com/account/login",
        "tiktok shop东南亚" => "https://seller-my.tiktok.com/account/login",
        "facebook" => "https://www.facebook.com/",
        "instagram" => "https://www.instagram.com/",
        "twitter" | "x" => "https://x.com/",
        "x / twitter" => "https://x.com/i/flow/login",
        "linkedin" => "https://www.linkedin.com/login",
        "reddit" => "https://www.reddit.com/login",
        "discord" => "https://discord.com/login",
        "telegram" => "https://web.telegram.org/",
        "whatsapp" => "https://web.whatsapp.com/",
        "pinterest" => "https://www.pinterest.com/",
        "snapchat" => "https://accounts.snapchat.com/",
        "amazon" | "亚马逊" => "https://www.amazon.com/",
        "amazon北美卖家" => "https://sellercentral.amazon.com/",
        "amazon欧洲卖家" => "https://sellercentral-europe.amazon.com/",
        "amazon日本卖家" => "https://sellercentral.amazon.co.jp/",
        "shopee" => "https://seller.shopee.cn/",
        "lazada" => "https://sellercenter.lazada.com.my/",
        "temu" => "https://seller.kuajingmaihuo.com/",
        "shein" => "https://sellerhub.shein.com/",
        "ebay" => "https://www.ebay.com/",
        "etsy" => "https://www.etsy.com/signin",
        "walmart" => "https://seller.walmart.com/",
        "shopify" => "https://admin.shopify.com/",
        "aliexpress" => "https://login.aliexpress.com/",
        "ozon" => "https://seller.ozon.ru/",
        "wildberries" => "https://seller-auth.wildberries.ru/",
        "mercadolibre" => "https://www.mercadolibre.com/",
        "wayfair" => "https://partners.wayfair.com/",
        "coupang" => "https://wing.coupang.com/",
        "rakuten" => "https://www.rakuten.co.jp/",
        "mercari" => "https://jp.mercari.com/",
        "qoo10" => "https://qsm.qoo10.jp/",
        "wish" => "https://merchant.wish.com/",
        "onbuy" => "https://www.onbuy.com/",
        "dhgate" => "https://seller.dhgate.com/",
        "hepsiburada" => "https://merchant.hepsiburada.com/",
        "allegro" => "https://allegro.pl/",
        "zalando" => "https://www.zalando.de/",
        "tokopedia" => "https://seller-id.tokopedia.com/account/login",
        "paypal" => "https://www.paypal.com/signin",
        "stripe" => "https://dashboard.stripe.com/login",
        "payoneer" => "https://myaccount.payoneer.com/",
        "pingpong" => "https://us.pingpongx.com/entrance/signin",
        "airwallex" => "https://www.airwallex.com/login",
        "wise" => "https://wise.com/login",
        "coinbase" => "https://login.coinbase.com/",
        "binance" => "https://accounts.binance.com/",
        "okx" => "https://www.okx.com/account/login",
        "支付宝" => "https://auth.alipay.com/login",
        "google ads" => "https://ads.google.com/",
        "meta ads" => "https://business.facebook.com/",
        "tiktok ads" => "https://ads.tiktok.com/i18n/login",
        "openai" => "https://chatgpt.com/",
        "claude" => "https://claude.ai/",
        "gemini" => "https://gemini.google.com/",
        "google cloud" => "https://console.cloud.google.com/",
        "github" => "https://github.com/login",
        "aws" => "https://console.aws.amazon.com/",
        "cloudflare" => "https://dash.cloudflare.com/login",
        "阿里云" => "https://signin.aliyun.com/login.htm",
        "yougov" => "https://account.yougov.com/",
        "freecash" => "https://freecash.com/",
        "primeopinion" => "https://www.primeopinion.com/",
        "surveyon" => "https://www.surveyon.com/",
        "timebucks" => "https://timebucks.com/",
        _ => "",
    };
    preset.to_owned()
}

pub fn collect_open_urls(platform: &str, url: &str) -> Vec<String> {
    let mut open_urls = Vec::new();
    let mut push_url = |raw: &str| {
        let norm = normalize_launch_url(raw);
        if !norm.is_empty() && !open_urls.iter().any(|u| u == &norm) {
            open_urls.push(norm);
        }
    };
    push_url(platform);
    for part in url.split(['\r', '\n', ',']) {
        push_url(part);
    }
    open_urls
}

pub fn build_workbench_html(data: &WorkbenchData) -> io::Result<String> {
    let safe_json = serde_json::to_string(data)?
        .replace('<', "\\u003c")
        .replace('>', "\\u003e");
    let seq_str = if data.seq > 0 {
        data.seq.to_string()
    } else {
        String::new()
    };
    let title_text = format!("FingerBox 账号安全台 - #{} {}", seq_str, data.name).trim().to_owned();
    let proxy_badge_text = if data.has_proxy {
        let pt = if data.proxy_type.trim().is_empty() {
            "HTTP".to_owned()
        } else {
            data.proxy_type.to_ascii_uppercase()
        };
        format!("{}: {pt}", data.proxy_source_label)
    } else {
        "本机直连".to_owned()
    };
    let ip_text = if data.ip.trim().is_empty() {
        "检测中..."
    } else {
        data.ip.as_str()
    };
    let mut loc_parts = Vec::new();
    if !data.country_name.trim().is_empty() {
        loc_parts.push(data.country_name.trim());
    }
    if !data.city.trim().is_empty() {
        loc_parts.push(data.city.trim());
    }
    let loc_text = if !loc_parts.is_empty() {
        loc_parts.join("  |  ")
    } else if data.has_proxy {
        "代理已连接".to_owned()
    } else {
        "本地网络".to_owned()
    };
    let header_loc = if !loc_parts.is_empty() {
        let ip_head = if data.ip.trim().is_empty() { "-" } else { data.ip.as_str() };
        format!("{ip_head} / {}", loc_parts.join(" "))
    } else if !data.ip.trim().is_empty() {
        data.ip.clone()
    } else {
        "检测中...".to_owned()
    };

    let display_name = if data.name.trim().is_empty() {
        "未命名窗口"
    } else {
        data.name.as_str()
    };
    let pill_name = if data.name.trim().is_empty() {
        format!("窗口 #{}", data.seq)
    } else {
        data.name.clone()
    };
    let step_proxy_class = if data.proxy_ok { "step-ok" } else { "step-warn" };
    let step_proxy_label = if data.has_proxy { "代理检测" } else { "直连网络" };

    let badge_source = if !data.platform.trim().is_empty() {
        data.platform.as_str()
    } else if !data.name.trim().is_empty() {
        data.name.as_str()
    } else {
        "W"
    };
    let stripped_badge = badge_source
        .trim()
        .trim_start_matches("https://")
        .trim_start_matches("http://")
        .trim_start_matches("www.")
        .trim();
    let badge_letter = stripped_badge
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "W".to_owned());

    let platform_label = if data.platform.trim().is_empty() {
        "账号平台"
    } else {
        data.platform.as_str()
    };
    let user_html = if !data.username.trim().is_empty() {
        format!(
            r#"<span class="account-user" id="copy-user-btn" title="点击复制账号: {}">{}</span>"#,
            escape_html(&data.username),
            escape_html(&data.username)
        )
    } else {
        String::new()
    };
    let open_link_html = if !data.primary_url.trim().is_empty() {
        format!(
            r#"<a class="open-link" href="{}" target="_blank" rel="noopener">打开</a>"#,
            escape_html(&data.primary_url)
        )
    } else {
        String::new()
    };
    let launch_disabled = if data.open_urls.is_empty() { "disabled" } else { "" };
    let group_label = if data.group_name.trim().is_empty() {
        "默认不分组"
    } else {
        data.group_name.as_str()
    };
    let remark_label = if data.remark.trim().is_empty() {
        "无"
    } else {
        data.remark.as_str()
    };
    let core_label = if data.core_version.trim().is_empty() {
        "148"
    } else {
        data.core_version.as_str()
    };
    let os_label = if data.os_name.trim().is_empty() {
        "Windows"
    } else {
        data.os_name.as_str()
    };
    let kv_name = if data.name.trim().is_empty() { "-" } else { data.name.as_str() };
    let cookie_pill_html = if data.local_cookie_count > 0 {
        format!(
            r#"<span class="cookie-pill">本地 Cookie: {} 条</span>"#,
            data.local_cookie_count
        )
    } else {
        String::new()
    };

    let valid_bookmarks: Vec<&Bookmark> = data
        .bookmarks
        .iter()
        .filter(|b| {
            let u = b.url.trim().to_ascii_lowercase();
            u.starts_with("http://") || u.starts_with("https://")
        })
        .collect();
    let favorites_card_html = if valid_bookmarks.is_empty() {
        String::new()
    } else {
        let mut folders: Vec<String> = Vec::new();
        for bm in &valid_bookmarks {
            let f = bm.folder.trim();
            if !f.is_empty() && !folders.iter().any(|existing| existing == f) {
                folders.push(f.to_owned());
            }
        }
        let folder_tabs_html = if folders.is_empty() {
            String::new()
        } else {
            let mut tabs = String::from(
                r#"<div class="fav-tabs" id="fav-tabs"><button type="button" class="fav-tab active" data-folder="__all__">全部</button>"#,
            );
            for folder in &folders {
                tabs.push_str(&format!(
                    r#"<button type="button" class="fav-tab" data-folder="{}">{}</button>"#,
                    escape_html(folder),
                    escape_html(folder),
                ));
            }
            if valid_bookmarks.iter().any(|b| b.folder.trim().is_empty()) {
                tabs.push_str(
                    r#"<button type="button" class="fav-tab" data-folder="__none__">未分组</button>"#,
                );
            }
            tabs.push_str("</div>");
            tabs
        };
        let mut items_html = String::new();
        for bm in &valid_bookmarks {
            let url = bm.url.trim();
            let title = if bm.title.trim().is_empty() {
                url
            } else {
                bm.title.trim()
            };
            let host = reqwest::Url::parse(url)
                .ok()
                .and_then(|u| u.host_str().map(str::to_owned))
                .unwrap_or_else(|| url.to_owned());
            let initial = title
                .chars()
                .next()
                .map(|c| c.to_uppercase().to_string())
                .unwrap_or_else(|| "W".to_owned());
            let folder_attr = bm.folder.trim();
            let folder_badge = if folder_attr.is_empty() {
                String::new()
            } else {
                format!(
                    r#"<span class="fav-folder">{}</span>"#,
                    escape_html(folder_attr)
                )
            };
            let tooltip = if bm.remark.trim().is_empty() {
                format!("{} - {}", title, url)
            } else {
                format!("{} ({}) - {}", title, bm.remark.trim(), url)
            };
            items_html.push_str(&format!(
                r#"<a class="fav-item" href="{url}" target="_blank" rel="noopener noreferrer" data-folder="{folder}" title="{tooltip}"><span class="fav-icon">{initial}</span><span class="fav-meta"><span class="fav-title">{title}</span><span class="fav-sub">{host}{folder_badge}</span></span></a>"#,
                url = escape_html(url),
                folder = escape_html(folder_attr),
                tooltip = escape_html(&tooltip),
                initial = escape_html(&initial),
                title = escape_html(title),
                host = escape_html(&host),
                folder_badge = folder_badge,
            ));
        }
        format!(
            r#"<div class="card"><div class="fav-header"><div class="card-title" style="margin-bottom:0">共享收藏夹 <span class="fav-count">{count}</span></div>{folder_tabs_html}</div><div class="fav-grid" id="fav-grid">{items_html}</div></div>"#,
            count = valid_bookmarks.len(),
            folder_tabs_html = folder_tabs_html,
            items_html = items_html,
        )
    };

    const FAVICON_SVG: &str = "%3Csvg%20xmlns%3D%22http%3A%2F%2Fwww.w3.org%2F2000%2Fsvg%22%20viewBox%3D%220%200%2064%2064%22%3E%3Cdefs%3E%3ClinearGradient%20id%3D%22g%22%20x1%3D%220%22%20y1%3D%220%22%20x2%3D%221%22%20y2%3D%221%22%3E%3Cstop%20offset%3D%220%25%22%20stop-color%3D%22%2338bdf8%22%2F%3E%3Cstop%20offset%3D%2255%25%22%20stop-color%3D%22%232563eb%22%2F%3E%3Cstop%20offset%3D%22100%25%22%20stop-color%3D%22%231e40af%22%2F%3E%3C%2FlinearGradient%3E%3C%2Fdefs%3E%3Cpath%20d%3D%22M32%205L10%2014v16c0%2014.5%209.4%2027.6%2022%2031%2012.6-3.4%2022-16.5%2022-31V14L32%205z%22%20fill%3D%22url(%23g)%22%2F%3E%3Cpath%20d%3D%22M23%2030c0-5%204-9%209-9s9%204%209%209m-14%200c0-2.8%202.2-5%205-5s5%202.2%205%205v6c0%203-1%206-2.5%208m-7.5-14v8c0%202.5.5%204.8%201.5%206.8%22%20fill%3D%22none%22%20stroke%3D%22%23fff%22%20stroke-width%3D%223.2%22%20stroke-linecap%3D%22round%22%2F%3E%3C%2Fsvg%3E";

    let html = format!(
        r##"<!DOCTYPE html>
<html lang="zh-CN">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>{title}</title>
  <link rel="icon" type="image/svg+xml" href="data:image/svg+xml,{FAVICON_SVG}" />
  <style>
    * {{ box-sizing: border-box; margin: 0; padding: 0; }}
    html, body {{
      min-height: 100%;
      font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", "PingFang SC", "Microsoft YaHei", sans-serif;
      color: #1d2433;
      background: linear-gradient(180deg, #e7f0ff 0%, #f3f7ff 28%, #f8faff 55%, #ffffff 100%);
      -webkit-font-smoothing: antialiased;
    }}
    .top-ribbon {{
      height: 36px;
      background: rgba(255, 255, 255, 0.92);
      border-bottom: 1px solid #e6edf8;
      display: flex;
      align-items: center;
      justify-content: center;
      gap: 36px;
      padding: 0 20px;
      font-size: 12px;
      color: #475569;
      position: sticky;
      top: 0;
      z-index: 10;
      backdrop-filter: blur(8px);
    }}
    .ribbon-item {{ display: inline-flex; align-items: center; gap: 6px; max-width: 320px; white-space: nowrap; overflow: hidden; text-overflow: ellipsis; }}
    .ribbon-label {{ color: #8c98ad; }}
    .ribbon-accent {{ color: #10b981; font-weight: 600; }}
    .container {{ max-width: 780px; margin: 0 auto; padding: 20px 20px 48px; }}
    .hero-bar {{ display: flex; align-items: center; justify-content: space-between; margin-bottom: 16px; }}
    .name-pill {{
      display: inline-flex; align-items: center; gap: 8px; padding: 6px 14px; border-radius: 999px;
      background: rgba(255, 255, 255, 0.9); border: 1px solid rgba(255, 255, 255, 0.95);
      box-shadow: 0 2px 10px rgba(37, 99, 235, 0.06); font-size: 12.5px; font-weight: 500; color: #334155;
      max-width: 380px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap;
    }}
    .refresh-btn {{
      width: 30px; height: 30px; border-radius: 50%; border: 1px solid #dbe6fa;
      background: rgba(255, 255, 255, 0.92); color: #2563eb; display: inline-flex;
      align-items: center; justify-content: center; cursor: pointer; transition: all 0.2s;
      box-shadow: 0 2px 8px rgba(37, 99, 235, 0.06);
    }}
    .refresh-btn:hover {{ background: #ffffff; transform: scale(1.06); }}
    .refresh-btn.spinning svg {{ animation: spin 0.9s linear infinite; }}
    @keyframes spin {{ from {{ transform: rotate(0deg); }} to {{ transform: rotate(360deg); }} }}
    .hero-ip-wrap {{ text-align: center; margin: 8px 0 24px; }}
    .hero-ip-row {{ display: inline-flex; align-items: center; gap: 10px; }}
    .hero-ip {{ font-size: 32px; font-weight: 700; letter-spacing: 0.3px; color: #111827; font-variant-numeric: tabular-nums; }}
    .icon-btn {{
      border: none; background: transparent; color: #3b82f6; cursor: pointer; padding: 4px;
      border-radius: 6px; display: inline-flex; align-items: center; justify-content: center; transition: background 0.15s;
    }}
    .icon-btn:hover {{ background: rgba(59, 130, 246, 0.1); }}
    .hero-loc {{ margin-top: 8px; font-size: 13px; color: #64748b; letter-spacing: 0.2px; }}
    .steps-card {{
      width: 340px; max-width: 100%; margin: 22px auto 0; background: #ffffff; border-radius: 12px;
      padding: 14px 24px; border: 1px solid #eef2fb; box-shadow: 0 6px 20px rgba(37, 99, 235, 0.06);
      display: flex; align-items: center; justify-content: space-between;
    }}
    .step-item {{ display: flex; flex-direction: column; align-items: center; gap: 6px; font-size: 12px; color: #334155; font-weight: 500; }}
    .step-icon {{ width: 22px; height: 22px; border-radius: 50%; display: inline-flex; align-items: center; justify-content: center; }}
    .step-ok {{ color: #16a34a; background: #ecfdf5; border: 1px solid #bbf7d0; }}
    .step-warn {{ color: #d97706; background: #fffbeb; border: 1px solid #fde68a; }}
    .step-dots {{ flex: 1; height: 1px; border-top: 2px dotted #86efac; margin: -18px 8px 0; }}
    .card {{
      background: #ffffff; border-radius: 14px; border: 1px solid #edf2fa;
      box-shadow: 0 8px 28px rgba(15, 23, 42, 0.045); padding: 20px 24px; margin-top: 18px;
    }}
    .card-title {{ font-size: 14px; font-weight: 600; color: #1e293b; margin-bottom: 16px; }}
    .account-grid {{ display: grid; grid-template-columns: 1.32fr 1fr; gap: 20px; align-items: center; }}
    .account-left {{ padding-right: 18px; border-right: 1px solid #eef2f8; display: flex; flex-direction: column; gap: 10px; min-width: 0; }}
    .account-row {{ display: flex; align-items: center; justify-content: space-between; gap: 10px; flex-wrap: nowrap; }}
    .platform-box {{ display: inline-flex; align-items: center; gap: 10px; min-width: 0; flex: 1; }}
    .platform-badge {{
      width: 34px; height: 34px; border-radius: 10px; background: linear-gradient(135deg, #eff6ff, #dbeafe);
      color: #2563eb; font-weight: 700; font-size: 14px; display: inline-flex; align-items: center;
      justify-content: center; flex-shrink: 0; border: 1px solid #cde0ff;
    }}
    .platform-meta {{ min-width: 0; flex: 1; }}
    .platform-top {{ display: flex; align-items: center; gap: 8px; font-size: 13px; min-width: 0; }}
    .platform-name {{ font-weight: 600; color: #1e293b; white-space: nowrap; flex-shrink: 0; }}
    .account-user {{ color: #475569; max-width: 118px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; cursor: pointer; }}
    .account-user:hover {{ color: #2563eb; }}
    .open-link {{ color: #2563eb; text-decoration: none; font-size: 12.5px; font-weight: 500; cursor: pointer; white-space: nowrap; }}
    .open-link:hover {{ text-decoration: underline; }}
    .launch-btn {{
      height: 32px; padding: 0 16px; border-radius: 8px; border: none;
      background: linear-gradient(180deg, #3b82f6 0%, #2563eb 100%); color: #ffffff;
      font-size: 12.5px; font-weight: 600; cursor: pointer; box-shadow: 0 4px 12px rgba(37, 99, 235, 0.28);
      transition: filter 0.15s; white-space: nowrap;
    }}
    .launch-btn:hover {{ filter: brightness(1.06); }}
    .launch-btn:disabled {{ opacity: 0.45; cursor: not-allowed; box-shadow: none; }}
    .sub-meta-row {{ display: flex; align-items: center; gap: 10px; flex-wrap: wrap; font-size: 12px; color: #64748b; }}
    .totp-pill {{
      display: inline-flex; align-items: center; gap: 6px; padding: 2px 8px; border-radius: 6px;
      background: #f8fafc; border: 1px solid #e2e8f0; color: #1e293b;
      font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; cursor: pointer;
    }}
    .totp-pill:hover {{ border-color: #93c5fd; background: #eff6ff; }}
    .totp-timer {{ color: #2563eb; font-weight: 600; }}
    .cookie-pill {{
      display: inline-flex; align-items: center; gap: 4px; padding: 2px 8px; border-radius: 999px;
      background: #ecfdf5; border: 1px solid #bbf7d0; color: #15803d; font-size: 11.5px; font-weight: 500;
    }}
    .account-right {{ display: grid; grid-template-columns: 1fr 1fr; gap: 10px 14px; font-size: 12.5px; }}
    .kv-mini {{ display: flex; align-items: baseline; gap: 6px; min-width: 0; }}
    .kv-mini .k {{ color: #94a3b8; flex-shrink: 0; }}
    .kv-mini .v {{ color: #334155; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }}
    .env-id-foot {{ margin-top: 8px; text-align: right; font-size: 11px; color: #cbd5e1; font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; }}
    .fp-list {{ display: flex; flex-direction: column; gap: 12px; padding: 2px 16px 6px; }}
    .fp-row {{ display: grid; grid-template-columns: 96px 1fr; gap: 20px; align-items: baseline; font-size: 13px; line-height: 1.55; }}
    .fp-k {{ text-align: right; color: #94a3b8; font-weight: 400; }}
    .fp-v {{ color: #1e293b; word-break: break-all; }}
    .fp-mono {{ font-family: ui-monospace, SFMono-Regular, Menlo, Consolas, monospace; font-size: 12.5px; }}
    .fav-header {{ display: flex; align-items: center; justify-content: space-between; gap: 12px; flex-wrap: wrap; margin-bottom: 14px; }}
    .fav-count {{ display: inline-flex; align-items: center; justify-content: center; margin-left: 6px; padding: 1px 7px; border-radius: 999px; background: #eff6ff; color: #2563eb; font-size: 11.5px; font-weight: 600; }}
    .fav-tabs {{ display: flex; align-items: center; gap: 6px; flex-wrap: wrap; }}
    .fav-tab {{ border: 1px solid #e2e8f0; background: #f8fafc; color: #475569; font-size: 11.5px; padding: 3px 10px; border-radius: 999px; cursor: pointer; transition: all 0.15s; }}
    .fav-tab:hover {{ border-color: #93c5fd; color: #2563eb; }}
    .fav-tab.active {{ background: #2563eb; border-color: #2563eb; color: #ffffff; font-weight: 500; }}
    .fav-grid {{ display: grid; grid-template-columns: repeat(auto-fill, minmax(210px, 1fr)); gap: 10px; }}
    .fav-item {{ display: flex; align-items: center; gap: 10px; padding: 10px 12px; border-radius: 10px; border: 1px solid #eef2fa; background: #f8fbff; text-decoration: none; color: inherit; transition: all 0.15s; min-width: 0; }}
    .fav-item:hover {{ border-color: #93c5fd; background: #eff6ff; transform: translateY(-1px); box-shadow: 0 4px 12px rgba(37, 99, 235, 0.08); }}
    .fav-icon {{ width: 30px; height: 30px; border-radius: 8px; background: linear-gradient(135deg, #eff6ff, #dbeafe); color: #2563eb; border: 1px solid #cde0ff; display: inline-flex; align-items: center; justify-content: center; font-size: 13px; font-weight: 700; flex-shrink: 0; }}
    .fav-meta {{ display: flex; flex-direction: column; min-width: 0; flex: 1; gap: 2px; }}
    .fav-title {{ font-size: 13px; font-weight: 600; color: #1e293b; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }}
    .fav-sub {{ display: flex; align-items: center; gap: 6px; font-size: 11.5px; color: #64748b; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }}
    .fav-folder {{ padding: 0 5px; border-radius: 4px; background: #e2e8f0; color: #475569; font-size: 10.5px; flex-shrink: 0; }}
    .toast {{
      position: fixed; top: 50px; left: 50%; transform: translateX(-50%) translateY(-10px);
      background: rgba(15, 23, 42, 0.88); color: #fff; padding: 7px 16px; border-radius: 999px;
      font-size: 12.5px; opacity: 0; pointer-events: none; transition: all 0.2s; z-index: 99;
    }}
    .toast.show {{ opacity: 1; transform: translateX(-50%) translateY(0); }}
    @media (max-width: 680px) {{
      .account-grid {{ grid-template-columns: 1fr; }}
      .account-left {{ border-right: none; border-bottom: 1px solid #eef2f8; padding-right: 0; padding-bottom: 14px; }}
      .top-ribbon {{ gap: 16px; justify-content: flex-start; overflow-x: auto; }}
    }}
  </style>
</head>
<body>
  <div class="top-ribbon">
    <div class="ribbon-item">
      <span class="ribbon-label">序号:</span>
      <span>{seq} / {display_name}</span>
    </div>
    <div class="ribbon-item">
      <span class="ribbon-label">IP:</span>
      <span id="ribbon-ip">{header_loc}</span>
    </div>
    <div class="ribbon-item">
      <span class="ribbon-label">代理:</span>
      <span class="ribbon-accent">{proxy_badge}</span>
    </div>
  </div>

  <div class="container">
    <div class="hero-bar">
      <div class="name-pill" title="{name_attr}">
        <svg width="16" height="16" viewBox="0 0 64 64"><defs><linearGradient id="lg" x1="0" y1="0" x2="1" y2="1"><stop offset="0%" stop-color="#38bdf8"/><stop offset="55%" stop-color="#2563eb"/><stop offset="100%" stop-color="#1e40af"/></linearGradient></defs><path d="M32 5L10 14v16c0 14.5 9.4 27.6 22 31 12.6-3.4 22-16.5 22-31V14L32 5z" fill="url(#lg)"/><path d="M23 30c0-5 4-9 9-9s9 4 9 9m-14 0c0-2.8 2.2-5 5-5s5 2.2 5 5v6" fill="none" stroke="#fff" stroke-width="3.6" stroke-linecap="round"/></svg>
        <span>{pill_name}</span>
      </div>
      <button id="refresh-ip-btn" class="refresh-btn" title="通过当前窗口网络重新检测实时出口 IP">
        <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2.2" stroke-linecap="round" stroke-linejoin="round"><path d="M21 12a9 9 0 1 1-2.64-6.36"/><polyline points="21 3 21 9 15 9"/></svg>
      </button>
    </div>

    <div class="hero-ip-wrap">
      <div class="hero-ip-row">
        <span id="hero-ip" class="hero-ip">{ip_text}</span>
        <button id="copy-ip-btn" class="icon-btn" title="复制出口 IP">
          <svg width="15" height="15" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><rect x="9" y="9" width="13" height="13" rx="2"/><path d="M5 15H4a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h9a2 2 0 0 1 2 2v1"/></svg>
        </button>
      </div>
      <div id="hero-loc" class="hero-loc">{loc_text}</div>

      <div class="steps-card">
        <div class="step-item">
          <span class="step-icon step-ok">
            <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>
          </span>
          <span>环境检测</span>
        </div>
        <div class="step-dots"></div>
        <div class="step-item">
          <span id="step-proxy-icon" class="step-icon {step_proxy_class}">
            <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>
          </span>
          <span id="step-proxy-label">{step_proxy_label}</span>
        </div>
        <div class="step-dots"></div>
        <div class="step-item">
          <span class="step-icon step-ok">
            <svg width="13" height="13" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="3" stroke-linecap="round" stroke-linejoin="round"><polyline points="20 6 9 17 4 12"/></svg>
          </span>
          <span>指纹保护</span>
        </div>
      </div>
    </div>

    <div class="card">
      <div class="card-title">账号信息</div>
      <div class="account-grid">
        <div class="account-left">
          <div class="account-row">
            <div class="platform-box">
              <div class="platform-badge">{badge_letter}</div>
              <div class="platform-meta">
                <div class="platform-top">
                  <span class="platform-name">{platform_label}</span>
                  {user_html}
                  {open_link_html}
                </div>
              </div>
            </div>
            <button id="launch-all-btn" class="launch-btn" {launch_disabled}>一键启动</button>
          </div>
          <div class="sub-meta-row">
            <span id="totp-wrap" style="display:none" class="totp-pill" title="点击复制 2FA 验证码">
              <span>2FA验证码:</span>
              <strong id="totp-code">------</strong>
              <span id="totp-rem" class="totp-timer">(--)</span>
            </span>
            {cookie_pill_html}
          </div>
        </div>

        <div>
          <div class="account-right">
            <div class="kv-mini"><span class="k">序号:</span><span class="v">{seq}</span></div>
            <div class="kv-mini"><span class="k">名称:</span><span class="v" title="{name_attr}">{kv_name}</span></div>
            <div class="kv-mini"><span class="k">分组:</span><span class="v">{group_label}</span></div>
            <div class="kv-mini"><span class="k">备注:</span><span class="v" title="{remark_label}">{remark_label}</span></div>
          </div>
          <div class="env-id-foot">{env_id}</div>
        </div>
      </div>
    </div>

    {favorites_card_html}

    <div class="card">
      <div class="card-title">指纹信息</div>
      <div class="fp-list">
        <div class="fp-row"><span class="fp-k">内核版本</span><span id="fp-core" class="fp-v">{core_label}</span></div>
        <div class="fp-row"><span class="fp-k">操作系统</span><span id="fp-os" class="fp-v">{os_label}</span></div>
        <div class="fp-row"><span class="fp-k">User Agent</span><span id="fp-ua" class="fp-v fp-mono">检测中...</span></div>
        <div class="fp-row"><span class="fp-k">语言</span><span id="fp-lang" class="fp-v">检测中...</span></div>
        <div class="fp-row"><span class="fp-k">分辨率 / 硬件</span><span id="fp-hw" class="fp-v">检测中...</span></div>
        <div class="fp-row"><span class="fp-k">WebGL 显卡</span><span id="fp-webgl" class="fp-v fp-mono">检测中...</span></div>
        <div class="fp-row"><span class="fp-k">时区</span><span id="fp-tz" class="fp-v">检测中...</span></div>
      </div>
    </div>
  </div>

  <div id="toast" class="toast"></div>

  <script>
    const DATA = {safe_json};

    function showToast(msg) {{
      const el = document.getElementById('toast');
      el.textContent = msg;
      el.classList.add('show');
      clearTimeout(window.__t);
      window.__t = setTimeout(() => el.classList.remove('show'), 1800);
    }}

    function copyText(txt, label) {{
      if (!txt) return;
      navigator.clipboard?.writeText(txt).then(() => showToast(label + '已复制')).catch(() => {{
        const ta = document.createElement('textarea');
        ta.value = txt; document.body.appendChild(ta); ta.select();
        document.execCommand('copy'); document.body.removeChild(ta);
        showToast(label + '已复制');
      }});
    }}

    function renderLiveFingerprint() {{
      const ua = navigator.userAgent || '';
      const m = ua.match(/Chrome\/(\d+)/);
      if (m) document.getElementById('fp-core').textContent = m[1];
      document.getElementById('fp-ua').textContent = ua || '-';
      document.getElementById('fp-lang').textContent =
        (navigator.languages && navigator.languages.length ? navigator.languages.join(', ') : navigator.language) || '-';
      const parts = [
        (screen.width && screen.height) ? (screen.width + ' × ' + screen.height) : '',
        navigator.hardwareConcurrency ? (navigator.hardwareConcurrency + ' 核 CPU') : '',
        navigator.deviceMemory ? (navigator.deviceMemory + ' GB 内存') : '',
      ].filter(Boolean);
      document.getElementById('fp-hw').textContent = parts.join('  ·  ') || '-';
      try {{
        document.getElementById('fp-tz').textContent = Intl.DateTimeFormat().resolvedOptions().timeZone || DATA.timeZone || '-';
      }} catch {{
        document.getElementById('fp-tz').textContent = DATA.timeZone || '-';
      }}
      try {{
        const c = document.createElement('canvas');
        const gl = c.getContext('webgl') || c.getContext('experimental-webgl');
        if (gl) {{
          const ext = gl.getExtension('WEBGL_debug_renderer_info');
          const vendor = ext ? gl.getParameter(ext.UNMASKED_VENDOR_WEBGL) : gl.getParameter(gl.VENDOR);
          const renderer = ext ? gl.getParameter(ext.UNMASKED_RENDERER_WEBGL) : gl.getParameter(gl.RENDERER);
          document.getElementById('fp-webgl').textContent = [vendor, renderer].filter(Boolean).join(' / ') || '-';
        }} else {{
          document.getElementById('fp-webgl').textContent = 'WebGL 未启用';
        }}
      }} catch {{
        document.getElementById('fp-webgl').textContent = '-';
      }}
    }}
    window.__fbRefreshLiveFingerprint = renderLiveFingerprint;
    renderLiveFingerprint();

    async function refreshLiveIp(silent) {{
      const btn = document.getElementById('refresh-ip-btn');
      btn.classList.add('spinning');
      try {{
        let info = null;
        try {{
          const r = await fetch('https://ipwho.is/', {{ cache: 'no-store' }});
          const j = await r.json();
          if (j && j.success && j.ip) {{
            info = {{ ip: j.ip, country: j.country || '', region: j.region || '', city: j.city || '' }};
          }}
        }} catch {{}}
        if (!info) {{
          const r2 = await fetch('https://ipinfo.io/json', {{ cache: 'no-store' }});
          const j2 = await r2.json();
          if (j2 && j2.ip) {{
            info = {{ ip: j2.ip, country: j2.country || '', region: j2.region || '', city: j2.city || '' }};
          }}
        }}
        if (info && info.ip) {{
          DATA.ip = info.ip;
          document.getElementById('hero-ip').textContent = info.ip;
          const loc = [info.country, info.region, info.city].filter(Boolean);
          document.getElementById('hero-loc').textContent = loc.join('  |  ') || '已连接';
          document.getElementById('ribbon-ip').textContent = info.ip + (loc.length ? ' / ' + loc.join(' ') : '');
          const icon = document.getElementById('step-proxy-icon');
          icon.classList.remove('step-warn');
          icon.classList.add('step-ok');
          if (!silent) showToast('出口 IP 已刷新');
        }} else if (!silent) {{
          showToast('未能获取实时出口 IP');
        }}
      }} catch {{
        if (!silent) showToast('实时 IP 检测失败，请检查代理网络');
      }} finally {{
        btn.classList.remove('spinning');
      }}
    }}

    document.getElementById('refresh-ip-btn').addEventListener('click', () => refreshLiveIp(false));
    document.getElementById('copy-ip-btn').addEventListener('click', () => copyText(document.getElementById('hero-ip').textContent, '出口 IP '));
    const userBtn = document.getElementById('copy-user-btn');
    if (userBtn) userBtn.addEventListener('click', () => copyText(DATA.username, '账号 '));
    if (!DATA.ip) refreshLiveIp(true);

    const launchBtn = document.getElementById('launch-all-btn');
    if (launchBtn) {{
      launchBtn.addEventListener('click', () => {{
        const urls = Array.isArray(DATA.openUrls) ? DATA.openUrls.filter(Boolean) : [];
        if (!urls.length) {{
          showToast('该窗口未配置打开网址，请先在编辑窗口中设置');
          return;
        }}
        showToast('正在打开目标页面...');
        urls.forEach((u, idx) => {{
          const target = /^https?:\/\//i.test(u) ? u : ('https://' + u);
          if (idx === 0) {{
            const a = document.createElement('a');
            a.href = target; a.target = '_blank'; a.rel = 'noopener noreferrer';
            document.body.appendChild(a); a.click(); document.body.removeChild(a);
          }} else {{
            const w = window.open(target, '_blank');
            if (!w) {{
              const a = document.createElement('a');
              a.href = target; a.target = '_blank'; a.rel = 'noopener noreferrer';
              document.body.appendChild(a); a.click(); document.body.removeChild(a);
            }}
          }}
        }});
      }});
    }}

    function extractBase32Secret(input) {{
      let raw = String(input || '').trim();
      if (!raw) return '';
      if (/^otpauth:\/\//i.test(raw)) {{
        try {{
          const s = new URL(raw).searchParams.get('secret');
          if (s) raw = s;
        }} catch {{}}
      }}
      return raw.toUpperCase().replace(/[^A-Z2-7]/g, '');
    }}
    function base32ToBytes(input) {{
      const alphabet = 'ABCDEFGHIJKLMNOPQRSTUVWXYZ234567';
      const cleaned = extractBase32Secret(input);
      let bits = 0, value = 0;
      const out = [];
      for (const ch of cleaned) {{
        const idx = alphabet.indexOf(ch);
        if (idx < 0) continue;
        value = (value << 5) | idx;
        bits += 5;
        if (bits >= 8) {{ out.push((value >>> (bits - 8)) & 0xff); bits -= 8; }}
      }}
      return new Uint8Array(out);
    }}
    function sha1(bytes) {{
      const len = bytes.length, bitLen = len * 8;
      const paddedLen = Math.ceil((len + 9) / 64) * 64;
      const buf = new Uint8Array(paddedLen);
      buf.set(bytes); buf[len] = 0x80;
      const dv = new DataView(buf.buffer);
      dv.setUint32(paddedLen - 8, Math.floor(bitLen / 0x100000000), false);
      dv.setUint32(paddedLen - 4, bitLen >>> 0, false);
      let h0 = 0x67452301, h1 = 0xefcdab89, h2 = 0x98badcfe, h3 = 0x10325476, h4 = 0xc3d2e1f0;
      const w = new Int32Array(80);
      const rol = (v, n) => ((v << n) | (v >>> (32 - n))) | 0;
      for (let i = 0; i < paddedLen; i += 64) {{
        for (let t = 0; t < 16; t++) w[t] = dv.getInt32(i + t * 4, false);
        for (let t = 16; t < 80; t++) w[t] = rol(w[t - 3] ^ w[t - 8] ^ w[t - 14] ^ w[t - 16], 1);
        let a = h0, b = h1, c = h2, d = h3, e = h4;
        for (let t = 0; t < 80; t++) {{
          let f, k;
          if (t < 20) {{ f = (b & c) | ((~b) & d); k = 0x5a827999; }}
          else if (t < 40) {{ f = b ^ c ^ d; k = 0x6ed9eba1; }}
          else if (t < 60) {{ f = (b & c) | (b & d) | (c & d); k = 0x8f1bbcdc; }}
          else {{ f = b ^ c ^ d; k = 0xca62c1d6; }}
          const temp = (rol(a, 5) + f + e + k + w[t]) | 0;
          e = d; d = c; c = rol(b, 30); b = a; a = temp;
        }}
        h0 = (h0 + a) | 0; h1 = (h1 + b) | 0; h2 = (h2 + c) | 0; h3 = (h3 + d) | 0; h4 = (h4 + e) | 0;
      }}
      const out = new Uint8Array(20);
      const odv = new DataView(out.buffer);
      odv.setInt32(0, h0, false); odv.setInt32(4, h1, false); odv.setInt32(8, h2, false);
      odv.setInt32(12, h3, false); odv.setInt32(16, h4, false);
      return out;
    }}
    function hmacSha1(keyBytes, msgBytes) {{
      let k = keyBytes;
      if (k.length > 64) k = sha1(k);
      const ipad = new Uint8Array(64 + msgBytes.length);
      const opad = new Uint8Array(64 + 20);
      for (let i = 0; i < 64; i++) {{
        const kb = i < k.length ? k[i] : 0;
        ipad[i] = kb ^ 0x36; opad[i] = kb ^ 0x5c;
      }}
      ipad.set(msgBytes, 64); opad.set(sha1(ipad), 64);
      return sha1(opad);
    }}
    function computeTotp(secret) {{
      const keyBytes = base32ToBytes(secret);
      if (!keyBytes.length) return null;
      const epoch = Math.floor(Date.now() / 1000);
      const counter = Math.floor(epoch / 30);
      const rem = 30 - (epoch % 30);
      const msg = new Uint8Array(8);
      const view = new DataView(msg.buffer);
      view.setUint32(0, Math.floor(counter / 0x100000000), false);
      view.setUint32(4, counter >>> 0, false);
      const sig = hmacSha1(keyBytes, msg);
      const offset = sig[sig.length - 1] & 0x0f;
      const code = (((sig[offset] & 0x7f) << 24) | ((sig[offset + 1] & 0xff) << 16) | ((sig[offset + 2] & 0xff) << 8) | (sig[offset + 3] & 0xff)) % 1000000;
      return {{ code: String(code).padStart(6, '0'), rem }};
    }}
    if (DATA.faSecretKey && extractBase32Secret(DATA.faSecretKey)) {{
      const wrap = document.getElementById('totp-wrap');
      const codeEl = document.getElementById('totp-code');
      const remEl = document.getElementById('totp-rem');
      wrap.style.display = 'inline-flex';
      const tick = () => {{
        try {{
          const r = computeTotp(DATA.faSecretKey);
          if (r) {{ codeEl.textContent = r.code; remEl.textContent = '(' + r.rem + 's)'; }}
        }} catch {{}}
      }};
      tick();
      setInterval(tick, 1000);
      wrap.addEventListener('click', () => copyText(codeEl.textContent, '2FA 验证码 '));
    }}

    const favTabs = document.getElementById('fav-tabs');
    if (favTabs) {{
      favTabs.addEventListener('click', (ev) => {{
        const btn = ev.target.closest('.fav-tab');
        if (!btn) return;
        const folder = btn.getAttribute('data-folder');
        favTabs.querySelectorAll('.fav-tab').forEach((el) => el.classList.toggle('active', el === btn));
        document.querySelectorAll('#fav-grid .fav-item').forEach((item) => {{
          const itemFolder = item.getAttribute('data-folder') || '';
          const visible = folder === '__all__' || (folder === '__none__' ? itemFolder === '' : itemFolder === folder);
          item.style.display = visible ? '' : 'none';
        }});
      }});
    }}
  </script>
</body>
</html>"##,
        title = escape_html(&title_text),
        seq = data.seq,
        display_name = escape_html(display_name),
        header_loc = escape_html(&header_loc),
        proxy_badge = escape_html(&proxy_badge_text),
        name_attr = escape_html(&data.name),
        pill_name = escape_html(&pill_name),
        ip_text = escape_html(ip_text),
        loc_text = escape_html(&loc_text),
        step_proxy_class = step_proxy_class,
        step_proxy_label = step_proxy_label,
        badge_letter = escape_html(&badge_letter),
        platform_label = escape_html(platform_label),
        user_html = user_html,
        open_link_html = open_link_html,
        launch_disabled = launch_disabled,
        cookie_pill_html = cookie_pill_html,
        kv_name = escape_html(kv_name),
        group_label = escape_html(group_label),
        remark_label = escape_html(remark_label),
        env_id = escape_html(&data.id),
        favorites_card_html = favorites_card_html,
        core_label = escape_html(core_label),
        os_label = escape_html(os_label),
        safe_json = safe_json,
    );
    Ok(html)
}

pub fn write_workbench_page(data_dir: &Path, data: &WorkbenchData) -> io::Result<PathBuf> {
    let dir = data_dir.join("WorkbenchPages");
    fs::create_dir_all(&dir)?;
    let safe_id: String = data
        .id
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let filename = if safe_id.is_empty() {
        "default.html".to_owned()
    } else {
        format!("{safe_id}.html")
    };
    let html_path = dir.join(filename);
    let html = build_workbench_html(data)?;
    fs::write(&html_path, html)?;
    Ok(html_path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_workbench_html_with_presets_and_file_url() -> io::Result<()> {
        let dir = tempfile::tempdir()?;
        let urls = collect_open_urls("Gmail邮箱", "example.com/app");
        assert_eq!(urls, vec!["https://accounts.google.com/", "https://example.com/app"]);
        let data = WorkbenchData {
            id: "prof-1".into(),
            seq: 1,
            name: "test@gmail.com".into(),
            group_name: "Google".into(),
            remark: "pixel".into(),
            platform: "Google".into(),
            username: "test@gmail.com".into(),
            fa_secret_key: "JBSWY3DPEHPK3PXP".into(),
            open_urls: urls.clone(),
            primary_url: urls[0].clone(),
            has_proxy: true,
            proxy_type: "socks5".into(),
            proxy_source_label: "代理池".into(),
            proxy_ok: true,
            ip: "1.2.3.4".into(),
            country_name: "United States".into(),
            city: "New York".into(),
            time_zone: "America/New_York".into(),
            core_version: "148".into(),
            os_name: "Windows".into(),
            local_cookie_count: 5,
            bookmarks: vec![Bookmark {
                id: "bm-1".into(),
                title: "Google Ads".into(),
                url: "https://ads.google.com/".into(),
                folder: "广告".into(),
                show_on_bookmark_bar: false,
                remark: "投放后台".into(),
            }],
        };
        let path = write_workbench_page(dir.path(), &data)?;
        let content = fs::read_to_string(&path)?;
        assert!(content.contains("FingerBox 账号安全台 - #1 test@gmail.com"));
        assert!(content.contains("1.2.3.4"));
        assert!(content.contains("本地 Cookie: 5 条"));
        assert!(content.contains("共享收藏夹"));
        assert!(content.contains("Google Ads"));
        assert!(content.contains("https://ads.google.com/"));
        let url = reqwest::Url::from_file_path(&path).expect("valid file url");
        assert_eq!(url.scheme(), "file");
        Ok(())
    }
}
