use super::Settings;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Role {
    General,
    English,
    Persian,
    Translation,
}

pub struct Model {
    pub id: &'static str,
    pub role: Role,
    pub name: &'static str,
    pub description: [&'static str; 2],
    pub tone: Option<[&'static str; 2]>,
}

use Role::*;

const fn model(
    id: &'static str,
    role: Role,
    name: &'static str,
    en: &'static str,
    fa: &'static str,
) -> Model {
    Model {
        id,
        role,
        name,
        description: [en, fa],
        tone: None,
    }
}

const fn translator(
    id: &'static str,
    name: &'static str,
    tone: [&'static str; 2],
    en: &'static str,
    fa: &'static str,
) -> Model {
    Model {
        tone: Some(tone),
        ..model(id, Translation, name, en, fa)
    }
}

pub const MODELS: &[Model] = &[
    model(
        "tiny",
        General,
        "Whisper Tiny",
        "Smallest multilingual download",
        "کم‌حجم‌ترین مدل چندزبانه",
    ),
    model(
        "base",
        General,
        "Whisper Base",
        "Multilingual, uses less memory",
        "چندزبانه با مصرف حافظهٔ کمتر",
    ),
    model(
        "small",
        General,
        "Whisper Small",
        "Multilingual, higher accuracy",
        "چندزبانه با دقت بیشتر",
    ),
    model(
        "tiny.en",
        English,
        "Whisper Tiny.en",
        "English only, smallest download",
        "فقط انگلیسی، کم‌حجم‌ترین مدل",
    ),
    model(
        "base.en",
        English,
        "Whisper Base.en",
        "English only, balanced speed and accuracy",
        "فقط انگلیسی، تعادل سرعت و دقت",
    ),
    model(
        "small.en",
        English,
        "Whisper Small.en",
        "English only, uses more memory than Base.en",
        "فقط انگلیسی، مصرف حافظه بیشتر از Base.en",
    ),
    model(
        "vosk",
        Persian,
        "Vosk Persian Small",
        "Farsi only, small download, no punctuation",
        "فقط فارسی، کم‌حجم و بدون نشانه‌گذاری",
    ),
    model(
        "taraneh",
        Persian,
        "Taraneh Base",
        "Farsi only, uses less memory",
        "فقط فارسی با مصرف حافظهٔ کمتر",
    ),
    model(
        "persian",
        Persian,
        "Whisper Turbo Persian",
        "Farsi only, uses more memory",
        "فقط فارسی با مصرف حافظهٔ بیشتر",
    ),
    translator(
        "argos",
        "Argos EN → FA",
        ["Formal", "رسمی"],
        "Small download, translates through English",
        "کم‌حجم، ترجمه از طریق انگلیسی",
    ),
    translator(
        "marian",
        "Marian EN → FA",
        ["Conversational", "محاوره‌ای"],
        "Translates through English",
        "ترجمه از طریق انگلیسی",
    ),
    translator(
        "hplt",
        "HPLT + OPUS",
        ["Standard", "معیار"],
        "General text, translates through English",
        "متن عمومی، ترجمه از طریق انگلیسی",
    ),
    translator(
        "m2m",
        "M2M100 418M",
        ["Formal", "رسمی"],
        "Direct when possible, otherwise via English",
        "در صورت امکان مستقیم، وگرنه از طریق انگلیسی",
    ),
    translator(
        "madlad",
        "MADLAD-400 3B",
        ["Natural", "ترکیبی"],
        "Direct to Farsi, uses more memory",
        "مستقیم به فارسی با مصرف حافظهٔ بیشتر",
    ),
];

pub fn lookup(id: &str) -> Option<&'static Model> {
    MODELS.iter().find(|m| m.id == id)
}

pub fn role(id: &str) -> Option<Role> {
    lookup(id).map(|m| m.role)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    pub key: &'static str,
    pub label: [&'static str; 2],
    pub speech: &'static str,
    pub translation: Option<&'static str>,
}

pub fn presets(lang: &str) -> [Preset; 3] {
    let (light, balanced, quality) = match lang {
        "en" => (
            ("tiny.en", Some("argos")),
            ("base.en", Some("marian")),
            ("small.en", Some("madlad")),
        ),
        "fa" => (("vosk", None), ("taraneh", None), ("persian", None)),
        _ => (
            ("tiny", Some("argos")),
            ("base", Some("m2m")),
            ("small", Some("madlad")),
        ),
    };
    [
        ("light", ["Lightweight", "سبک"], light),
        ("balanced", ["Balanced", "متعادل"], balanced),
        ("quality", ["High quality", "کیفیت بالا"], quality),
    ]
    .map(|(key, label, (speech, translation))| Preset {
        key,
        label,
        speech,
        translation,
    })
}

impl Settings {
    pub(crate) fn validate_models(&mut self) {
        if role(&self.speech) != Some(General) {
            self.speech = "small".into();
        }
        if role(&self.translation) != Some(Translation) {
            self.translation = "madlad".into();
        }
        if role(&self.persian) != Some(Persian) {
            self.persian = "persian".into();
        }
        self.english = self
            .english
            .take()
            .filter(|s| matches!(role(s), Some(General | English)));
        self.english_translation = self
            .english_translation
            .take()
            .filter(|s| role(s) == Some(Translation));
    }

    pub fn speech_for(&self, lang: &str) -> &str {
        match lang {
            "fa" if self.specialist => &self.persian,
            "en" => self.english.as_deref().unwrap_or(&self.speech),
            _ => &self.speech,
        }
    }

    pub fn translator_for(&self, lang: &str) -> &str {
        if lang == "en" {
            self.english_translation
                .as_deref()
                .unwrap_or(&self.translation)
        } else {
            &self.translation
        }
    }

    pub fn caption_packages(&self, lang: &str) -> Vec<&str> {
        let mut packages = vec!["caption", self.speech_for(lang)];
        if lang != "fa" {
            packages.push(self.translator_for(lang));
        }
        packages
    }

    pub fn select_model(&mut self, id: &str, lang: &str) {
        match role(id) {
            Some(English) => self.english = Some(id.into()),
            Some(Persian) => {
                self.persian = id.into();
                self.specialist = true;
            }
            Some(General) if lang == "en" => self.english = Some(id.into()),
            Some(General) => {
                self.speech = id.into();
                if lang == "fa" {
                    self.specialist = false;
                }
            }
            Some(Translation) if lang == "en" => self.english_translation = Some(id.into()),
            Some(Translation) if lang == "auto" => self.translation = id.into(),
            Some(Translation) | None => {}
        }
    }

    pub fn forget_model(&mut self, id: &str) {
        if self.speech == id {
            self.speech = if id == "base" { "small" } else { "base" }.into();
        }
        if self.translation == id {
            self.translation = if id == "argos" { "madlad" } else { "argos" }.into();
        }
        if self.english.as_deref() == Some(id) {
            self.english = None;
        }
        if self.english_translation.as_deref() == Some(id) {
            self.english_translation = None;
        }
        if self.persian == id {
            self.specialist = false;
            self.persian = "persian".into();
        }
    }
}
