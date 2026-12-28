//! The languages of the interface. English and Chinese stand next to each other where a text is used, so neither can be forgotten.
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    English,
    Chinese,
}

static CHINESE: AtomicBool = AtomicBool::new(false);

impl Lang {
    pub const ALL: [Lang; 2] = [Lang::English, Lang::Chinese];

    /// The name every reader of the language knows.
    pub fn title(self) -> &'static str {
        match self { Lang::English => "English", Lang::Chinese => "中文" }
    }
    pub fn code(self) -> &'static str {
        match self { Lang::English => "en", Lang::Chinese => "zh" }
    }
    pub fn from_code(code: &str) -> Self {
        if code == "zh" { Lang::Chinese } else { Lang::English }
    }
}

pub fn now() -> Lang {
    if CHINESE.load(Ordering::Relaxed) { Lang::Chinese } else { Lang::English }
}
pub fn set(lang: Lang) {
    CHINESE.store(lang == Lang::Chinese, Ordering::Relaxed);
}

/// A fixed text in the language of the interface.
pub fn t(english: &'static str, chinese: &'static str) -> &'static str {
    if now() == Lang::Chinese { chinese } else { english }
}

/// `format!` with one pattern per language.
#[macro_export]
macro_rules! tf {
    ($english:literal, $chinese:literal $($rest:tt)*) => {
        if $crate::lang::now() == $crate::lang::Lang::Chinese { format!($chinese $($rest)*) } else { format!($english $($rest)*) }
    };
}
