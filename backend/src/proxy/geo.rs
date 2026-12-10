use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct IpGeoResult {
    pub ip: String,
    pub country_name: String,
    pub country_code: String,
    pub city: String,
    pub time_zone: String,
    pub latitude: f64,
    pub longitude: f64,
    pub languages: String,
    pub latency_ms: i64,
}

pub fn country_code_to_lang(code: &str) -> (&'static str, &'static str) {
    match code.to_uppercase().as_str() {
        "CN" => ("zh-CN", "zh-CN,zh,en"),
        "TW" => ("zh-TW", "zh-TW,zh,en"),
        "HK" => ("zh-HK", "zh-HK,zh-TW,en"),
        "JP" => ("ja-JP", "ja-JP,ja,en-US"),
        "KR" => ("ko-KR", "ko-KR,ko,en-US"),
        "GB" => ("en-GB", "en-GB,en"),
        "DE" => ("de-DE", "de-DE,de,en"),
        "FR" => ("fr-FR", "fr-FR,fr,en"),
        "ES" => ("es-ES", "es-ES,es,en"),
        "IT" => ("it-IT", "it-IT,it,en"),
        "RU" => ("ru-RU", "ru-RU,ru,en"),
        "BR" => ("pt-BR", "pt-BR,pt,en"),
        "VN" => ("vi-VN", "vi-VN,vi,en"),
        "TH" => ("th-TH", "th-TH,th,en"),
        "ID" => ("id-ID", "id-ID,id,en"),
        "SG" => ("en-SG", "en-SG,en,zh-CN"),
        "MY" => ("ms-MY", "ms-MY,ms,en"),
        "PH" => ("en-PH", "en-PH,en"),
        "AU" => ("en-AU", "en-AU,en"),
        "CA" => ("en-CA", "en-CA,en,fr-CA"),
        _ => ("en-US", "en-US,en"),
    }
}
