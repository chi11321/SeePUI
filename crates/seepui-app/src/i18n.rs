use cpui::i18n::Translations;
use cpui::{Ui, preferred_languages};

const EN_US: &str = include_str!("../locales/en-US.ftl");
const ZH_CN: &str = include_str!("../locales/zh-CN.ftl");
const ZH_TW: &str = include_str!("../locales/zh-TW.ftl");
const JA_JP: &str = include_str!("../locales/ja-JP.ftl");
const KO_KR: &str = include_str!("../locales/ko-KR.ftl");
const DE_DE: &str = include_str!("../locales/de-DE.ftl");
const FR_FR: &str = include_str!("../locales/fr-FR.ftl");
const ES_ES: &str = include_str!("../locales/es-ES.ftl");
const PT_BR: &str = include_str!("../locales/pt-BR.ftl");
const IT_IT: &str = include_str!("../locales/it-IT.ftl");
const RU_RU: &str = include_str!("../locales/ru-RU.ftl");

pub const LANG_SYSTEM: &str = "system";
pub const LANG_EN_US: &str = "en-US";
pub const LANG_ZH_CN: &str = "zh-CN";
pub const LANG_ZH_TW: &str = "zh-TW";
pub const LANG_JA_JP: &str = "ja-JP";
pub const LANG_KO_KR: &str = "ko-KR";
pub const LANG_DE_DE: &str = "de-DE";
pub const LANG_FR_FR: &str = "fr-FR";
pub const LANG_ES_ES: &str = "es-ES";
pub const LANG_PT_BR: &str = "pt-BR";
pub const LANG_IT_IT: &str = "it-IT";
pub const LANG_RU_RU: &str = "ru-RU";

/// All supported UI languages as `(BCP-47 tag, native autonym)` pairs for the Settings selector.
pub const SUPPORTED_LANGUAGES: &[(&str, &str)] = &[
    (LANG_ZH_CN, "简体中文"),
    (LANG_ZH_TW, "繁體中文"),
    (LANG_EN_US, "English"),
    (LANG_JA_JP, "日本語"),
    (LANG_KO_KR, "한국어"),
    (LANG_DE_DE, "Deutsch"),
    (LANG_FR_FR, "Français"),
    (LANG_ES_ES, "Español"),
    (LANG_PT_BR, "Português (Brasil)"),
    (LANG_IT_IT, "Italiano"),
    (LANG_RU_RU, "Русский"),
];

/// Builds the embedded Fluent translation catalog across all supported languages.
pub fn translations() -> Translations {
    Translations::new()
        .add(LANG_EN_US, EN_US)
        .add(LANG_ZH_CN, ZH_CN)
        .add(LANG_ZH_TW, ZH_TW)
        .add(LANG_JA_JP, JA_JP)
        .add(LANG_KO_KR, KO_KR)
        .add(LANG_DE_DE, DE_DE)
        .add(LANG_FR_FR, FR_FR)
        .add(LANG_ES_ES, ES_ES)
        .add(LANG_PT_BR, PT_BR)
        .add(LANG_IT_IT, IT_IT)
        .add(LANG_RU_RU, RU_RU)
}

/// Installs translations at startup and applies `preferred` (`"system"` or any supported BCP-47 tag).
pub fn install(preferred: &str) {
    translations().install();
    if preferred == LANG_SYSTEM {
        cpui::i18n::set_language(resolve_system_language());
    } else {
        cpui::i18n::set_language(resolve_tag(preferred).unwrap_or(LANG_EN_US));
    }
}

/// Switches UI language dynamically at runtime from the Settings window.
pub fn apply_language(ui: &mut Ui<'_>, preferred: &str) {
    if preferred == LANG_SYSTEM {
        ui.set_language(resolve_system_language());
    } else {
        ui.set_language(resolve_tag(preferred).unwrap_or(LANG_EN_US));
    }
}

fn resolve_tag(tag: &str) -> Option<&'static str> {
    let lower = tag.trim().to_ascii_lowercase().replace('_', "-");
    if lower.starts_with("zh") {
        if lower.contains("hant")
            || lower.contains("-tw")
            || lower.contains("-hk")
            || lower.contains("-mo")
        {
            return Some(LANG_ZH_TW);
        }
        return Some(LANG_ZH_CN);
    }
    if lower.starts_with("en") {
        return Some(LANG_EN_US);
    }
    if lower.starts_with("ja") {
        return Some(LANG_JA_JP);
    }
    if lower.starts_with("ko") {
        return Some(LANG_KO_KR);
    }
    if lower.starts_with("de") {
        return Some(LANG_DE_DE);
    }
    if lower.starts_with("fr") {
        return Some(LANG_FR_FR);
    }
    if lower.starts_with("es") {
        return Some(LANG_ES_ES);
    }
    if lower.starts_with("pt") {
        return Some(LANG_PT_BR);
    }
    if lower.starts_with("it") {
        return Some(LANG_IT_IT);
    }
    if lower.starts_with("ru") {
        return Some(LANG_RU_RU);
    }
    None
}

fn resolve_system_language() -> &'static str {
    for tag in preferred_languages() {
        if let Some(resolved) = resolve_tag(&tag) {
            return resolved;
        }
    }
    LANG_EN_US
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn translations_are_complete_and_valid() {
        let problems = translations().check();
        assert!(
            problems.is_empty(),
            "Fluent translation check failed:\n{}",
            problems.join("\n")
        );
    }

    #[test]
    fn language_tag_resolution_handles_variants() {
        assert_eq!(resolve_tag("zh-Hant-TW"), Some(LANG_ZH_TW));
        assert_eq!(resolve_tag("zh_HK"), Some(LANG_ZH_TW));
        assert_eq!(resolve_tag("zh-Hans-CN"), Some(LANG_ZH_CN));
        assert_eq!(resolve_tag("ja"), Some(LANG_JA_JP));
        assert_eq!(resolve_tag("pt-PT"), Some(LANG_PT_BR));
        assert_eq!(resolve_tag("ru-RU"), Some(LANG_RU_RU));
    }
}
