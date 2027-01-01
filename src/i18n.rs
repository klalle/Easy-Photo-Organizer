//! Språk: svenska eller engelska, valt efter datorns språk (eller manuellt).
//!
//! Texterna står direkt där de används, som `tr!("svenska", "English")`.
//! Både vanliga strängar och `format!(…)` fungerar i båda armarna. Ett nytt
//! språk läggs till genom en ny arm i makrot och en ny `Lang`.

use std::sync::atomic::{AtomicU8, Ordering};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Lang {
    Sv,
    En,
}

/// Inställningen: följ systemet eller välj själv.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default, Serialize, Deserialize)]
pub enum LangSetting {
    #[default]
    Auto,
    Sv,
    En,
}

static CURRENT: AtomicU8 = AtomicU8::new(1);

pub fn current() -> Lang {
    if CURRENT.load(Ordering::Relaxed) == 0 {
        Lang::Sv
    } else {
        Lang::En
    }
}

pub fn is_sv() -> bool {
    current() == Lang::Sv
}

/// Systemets språk. Allt som inte är svenska blir engelska.
pub fn system() -> Lang {
    match sys_locale::get_locale() {
        Some(l) if l.to_ascii_lowercase().starts_with("sv") => Lang::Sv,
        _ => Lang::En,
    }
}

pub fn apply(setting: LangSetting) {
    let lang = match setting {
        LangSetting::Auto => system(),
        LangSetting::Sv => Lang::Sv,
        LangSetting::En => Lang::En,
    };
    CURRENT.store(if lang == Lang::Sv { 0 } else { 1 }, Ordering::Relaxed);
}

macro_rules! tr {
    ($sv:expr, $en:expr $(,)?) => {
        if $crate::i18n::is_sv() { $sv } else { $en }
    };
}
