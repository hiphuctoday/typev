//! The language of typev's own window, menu and messages.

use serde::{Deserialize, Serialize};
use windows::Win32::Globalization::{GetUserDefaultLangID, GetUserDefaultUILanguage};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Language {
    English,
    Vietnamese,
}

impl Default for Language {
    /// Vietnamese when Windows is in Vietnamese or set to that region.
    fn default() -> Self {
        // The low 10 bits are the language, the rest is the country.
        let vietnamese = |id: u16| id & 0x3FF == 0x2A;
        let (display, region) = unsafe { (GetUserDefaultUILanguage(), GetUserDefaultLangID()) };
        if vietnamese(display) || vietnamese(region) { Self::Vietnamese } else { Self::English }
    }
}

impl Language {
    /// Picks the text in this language.
    pub fn tr<T>(self, english: T, vietnamese: T) -> T {
        match self {
            Self::English => english,
            Self::Vietnamese => vietnamese,
        }
    }
}
