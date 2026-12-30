//! Language of the notifications and of the notification area. The interface translates its own texts.

mod texts;

use crate::win32;
use razzia_contracts::offer::OfferKind;
use std::sync::{
    OnceLock,
    atomic::{AtomicUsize, Ordering},
};

/// In a plural, `{n}` is the number. "Just one" has its own sentence, so the forms start at two, in
/// the order of [`Lang::form`].
pub struct Texts {
    pub open: &'static str,
    pub check: &'static str,
    pub pause: &'static str,
    pub resume: &'static str,
    pub quit: &'static str,
    /// Between a name and what is said about it.
    pub colon: &'static str,
    pub quotes: [&'static str; 2],
    pub comma: &'static str,
    pub and: &'static str,
    /// End of a list of games that is too long.
    pub others: &'static [&'static str],
    pub added: Titles,
    /// In the singular, `{store}` is the name of the store.
    pub free: Titles,
    pub action_one: &'static str,
    pub actions: &'static [&'static str],
    pub up_to_date: &'static str,
    pub checking: &'static str,
    pub claiming: &'static str,
    pub paused: &'static str,
    pub offline: &'static str,
    /// Title, then sentence.
    pub session_expired: [&'static str; 2],
    pub captcha: [&'static str; 2],
    pub two_factor: [&'static str; 2],
    pub accept_terms: [&'static str; 2],
    pub check_possession: [&'static str; 2],
    pub store_refused: [&'static str; 2],
    pub marketing: [&'static str; 2],
    /// `{version}` is the new version of Razzia.
    pub update: [&'static str; 2],
    /// The same, once installed.
    pub updated: &'static str,
}

/// Title of a notification, depending on what it announces. `mixed`: games and DLC together.
pub struct Titles {
    pub game: &'static str,
    pub games: &'static [&'static str],
    pub dlc: &'static str,
    pub dlcs: &'static [&'static str],
    pub mixed: &'static [&'static str],
}

macro_rules! languages {
    ($($lang:ident $tag:literal $texts:ident,)*) => {
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Lang { $($lang),* }

        impl Lang {
            pub const ALL: &[Lang] = &[$(Lang::$lang),*];

            #[cfg(test)]
            pub fn tag(self) -> &'static str {
                match self { $(Lang::$lang => $tag),* }
            }

            pub fn texts(self) -> &'static Texts {
                match self { $(Lang::$lang => &texts::$texts),* }
            }

            /// Exact tag, in lower case.
            fn exact(tag: &str) -> Option<Self> {
                match tag { $(t if t.eq_ignore_ascii_case($tag) => Some(Lang::$lang),)* _ => None }
            }
        }
    };
}

languages! {
    En "en" EN,
    Fr "fr" FR,
    Es "es" ES,
    De "de" DE,
    It "it" IT,
    PtBr "pt-BR" PT_BR,
    PtPt "pt-PT" PT_PT,
    Nl "nl" NL,
    Pl "pl" PL,
    Cs "cs" CS,
    Sk "sk" SK,
    Sv "sv" SV,
    Da "da" DA,
    Nb "nb" NB,
    Fi "fi" FI,
    Hu "hu" HU,
    Ro "ro" RO,
    Bg "bg" BG,
    El "el" EL,
    Tr "tr" TR,
    Uk "uk" UK,
    Ru "ru" RU,
    Ja "ja" JA,
    Ko "ko" KO,
    ZhHans "zh-Hans" ZH_HANS,
    ZhHant "zh-Hant" ZH_HANT,
    Id "id" ID,
    Vi "vi" VI,
    Th "th" TH,
    Hi "hi" HI,
    Ar "ar" AR,
    He "he" HE,
}

impl Lang {
    /// Closest language to a BCP 47 tag: "fr-CA" gives French.
    fn parse(tag: &str) -> Option<Self> {
        let mut parts = tag.split(['-', '_']);
        let primary = parts.next()?.to_ascii_lowercase();
        let rest: Vec<String> = parts.map(str::to_ascii_lowercase).collect();
        let has = |names: &[&str]| rest.iter().any(|p| names.contains(&p.as_str()));
        match primary.as_str() {
            "zh" if has(&["hans"]) => Some(Lang::ZhHans),
            "zh" if has(&["hant", "tw", "hk", "mo"]) => Some(Lang::ZhHant),
            "zh" => Some(Lang::ZhHans),
            // Without a region, Portuguese is Brazilian, as in Windows.
            "pt" if rest.is_empty() || has(&["br"]) => Some(Lang::PtBr),
            "pt" => Some(Lang::PtPt),
            "no" | "nn" => Some(Lang::Nb),
            primary => Lang::exact(primary),
        }
    }

    /// First Windows language that the application knows, otherwise English.
    fn of_windows() -> Self {
        static WINDOWS: OnceLock<Lang> = OnceLock::new();
        *WINDOWS.get_or_init(|| first_known(&win32::ui_languages()))
    }

    /// Language set by the user, or the Windows one. An unknown language gives English.
    fn chosen(setting: Option<&str>) -> Self {
        match setting {
            Some(tag) => Lang::parse(tag).unwrap_or(Lang::En),
            None => Lang::of_windows(),
        }
    }

    /// Plural form for `n >= 2`, following the CLDR rules.
    fn form(self, n: usize) -> usize {
        let (tens, units) = (n % 100, n % 10);
        let few = (2..=4).contains(&units) && !(12..=14).contains(&tens);
        match self {
            Lang::Cs | Lang::Sk => usize::from(n > 4),
            Lang::Pl => usize::from(!few),
            Lang::Ru | Lang::Uk if units == 1 && tens != 11 => 0,
            Lang::Ru | Lang::Uk => 1 + usize::from(!few),
            Lang::Ro => usize::from(!(1..=19).contains(&tens)),
            Lang::He => usize::from(n != 2),
            Lang::Ar => match (n, tens) {
                (2, _) => 0,
                (_, 3..=10) => 1,
                (_, 11..=99) => 2,
                _ => 3,
            },
            _ => 0,
        }
    }

    /// `one` for a single item, otherwise the right form, number included.
    pub fn count(self, n: usize, one: &str, forms: &[&str]) -> String {
        match n {
            1 => one.into(),
            _ => forms[self.form(n)].replace("{n}", &n.to_string()),
        }
    }

    /// Title that names what `kinds` contains.
    pub fn title(self, t: &Titles, kinds: &[OfferKind]) -> String {
        let dlcs = kinds.iter().filter(|k| **k == OfferKind::Dlc).count();
        match (kinds.len() - dlcs, dlcs) {
            (games, 0) => self.count(games, t.game, t.games),
            (0, dlcs) => self.count(dlcs, t.dlc, t.dlcs),
            // At least two: the singular sentence is not used.
            (games, dlcs) => self.count(games + dlcs, t.game, t.mixed),
        }
    }

    /// "Razzia: up to date".
    pub fn label(self, name: &str, what: &str) -> String {
        self.line(format!("{name}{}{what}", self.texts().colon))
    }

    /// An Arabic or Hebrew line that starts with a Latin name would be read backwards.
    pub fn line(self, text: String) -> String {
        match self {
            Lang::Ar | Lang::He => format!("\u{200f}{text}"),
            _ => text,
        }
    }

    /// Title in quotes. In Arabic and Hebrew, isolated from the direction of the sentence.
    pub fn quoted(self, title: &str) -> String {
        let [open, close] = self.texts().quotes;
        match self {
            Lang::Ar | Lang::He => format!("{open}\u{2068}{title}\u{2069}{close}"),
            _ => format!("{open}{title}{close}"),
        }
    }

    /// "A", "A and B", "A, B and C", "A, B and 4 others".
    pub fn list(self, titles: &[&str]) -> String {
        let t = self.texts();
        let quoted = |titles: &[&str]| {
            let titles: Vec<String> = titles.iter().map(|title| self.quoted(title)).collect();
            titles.join(t.comma)
        };
        self.line(match titles {
            [start @ .., last] if (2..=3).contains(&titles.len()) => {
                format!("{}{}{}", quoted(start), t.and, self.quoted(last))
            }
            [a, b, rest @ ..] => quoted(&[a, b]) + &self.count(rest.len(), t.others[0], t.others),
            short => quoted(short),
        })
    }
}

fn first_known(tags: &[String]) -> Lang {
    tags.iter().find_map(|t| Lang::parse(t)).unwrap_or(Lang::En)
}

/// Rank in [`Lang::ALL`]. The Windows language until the settings are read.
static CURRENT: AtomicUsize = AtomicUsize::new(usize::MAX);

pub fn current() -> Lang {
    let known = Lang::ALL.get(CURRENT.load(Ordering::Relaxed)).copied();
    known.unwrap_or_else(Lang::of_windows)
}

/// At every snapshot: applies the user's setting.
pub fn set(setting: Option<&str>) -> Lang {
    let lang = Lang::chosen(setting);
    CURRENT.store(lang as usize, Ordering::Relaxed);
    lang
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::{BTreeMap, BTreeSet};

    #[test]
    fn a_language_is_found_from_any_usual_tag() {
        for lang in Lang::ALL {
            assert_eq!(Lang::parse(lang.tag()), Some(*lang), "{}", lang.tag());
            assert_eq!(Lang::chosen(Some(lang.tag())), *lang);
        }
        for (tag, expected) in [
            ("fr-CA", Some(Lang::Fr)),
            ("EN-us", Some(Lang::En)),
            ("es-419", Some(Lang::Es)),
            ("pt", Some(Lang::PtBr)),
            ("pt-AO", Some(Lang::PtPt)),
            ("zh", Some(Lang::ZhHans)),
            ("zh-CN", Some(Lang::ZhHans)),
            ("zh-SG", Some(Lang::ZhHans)),
            ("zh-TW", Some(Lang::ZhHant)),
            ("zh-Hant-HK", Some(Lang::ZhHant)),
            ("zh-Hans-HK", Some(Lang::ZhHans)),
            ("nb-NO", Some(Lang::Nb)),
            ("nn-NO", Some(Lang::Nb)),
            ("eo", None),
            ("", None),
        ] {
            assert_eq!(Lang::parse(tag), expected, "{tag}");
        }
        assert_eq!(Lang::chosen(Some("eo")), Lang::En);
        let windows =
            |tags: &[&str]| first_known(&tags.iter().map(|t| t.to_string()).collect::<Vec<_>>());
        assert_eq!(windows(&["eo", "de-AT", "en-US"]), Lang::De);
        assert_eq!(windows(&["eo"]), Lang::En);
        assert_eq!(windows(&[]), Lang::En);
    }

    #[test]
    fn windows_gives_its_language() {
        let tags = win32::ui_languages();
        println!("{tags:?} : {:?}", Lang::of_windows());
        assert!(!tags.is_empty());
        assert!(
            tags.iter().all(|t| t.len() >= 2 && !t.contains('\0')),
            "{tags:?}"
        );
    }

    /// Each plural has exactly the forms that its language uses.
    #[test]
    fn every_plural_has_the_forms_of_its_language() {
        for lang in Lang::ALL {
            let used: BTreeSet<usize> = (2..=200).map(|n| lang.form(n)).collect();
            let t = lang.texts();
            for forms in plurals(t) {
                let all: BTreeSet<usize> = (0..forms.len()).collect();
                assert_eq!(all, used, "{} : {forms:?}", lang.tag());
                for n in 2..=200 {
                    // The Arabic or Hebrew dual says "two" without a digit.
                    let dual = n == 2 && matches!(lang, Lang::Ar | Lang::He);
                    assert_eq!(
                        forms[lang.form(n)].matches("{n}").count(),
                        usize::from(!dual)
                    );
                }
            }
            for one in [t.free.game, t.free.dlc] {
                assert_eq!(one.matches("{store}").count(), 1, "{}", lang.tag());
            }
            for title in [t.update[0], t.updated] {
                assert_eq!(title.matches("{version}").count(), 1, "{}", lang.tag());
            }
        }
    }

    #[test]
    fn plurals_are_right() {
        for (lang, n, expected) in [
            (Lang::Fr, 2, "2 actions requises"),
            (Lang::Pl, 2, "wymagane 2 działania"),
            (Lang::Pl, 5, "wymaganych 5 działań"),
            (Lang::Pl, 12, "wymaganych 12 działań"),
            (Lang::Pl, 22, "wymagane 22 działania"),
            (Lang::Pl, 21, "wymaganych 21 działań"),
            (Lang::Cs, 4, "vyžadovány 4 akce"),
            (Lang::Cs, 22, "vyžadováno 22 akcí"),
            (Lang::Ru, 3, "требуются 3 действия"),
            (Lang::Ru, 11, "требуется 11 действий"),
            (Lang::Ru, 21, "требуется 21 действие"),
            (Lang::Uk, 14, "потрібно 14 дій"),
            (Lang::Ro, 19, "19 acțiuni necesare"),
            (Lang::Ro, 20, "20 de acțiuni necesare"),
            (Lang::Ro, 101, "101 acțiuni necesare"),
            (Lang::Ar, 2, "إجراءان مطلوبان"),
            (Lang::Ar, 3, "3 إجراءات مطلوبة"),
            (Lang::Ar, 11, "11 إجراءً مطلوبًا"),
            (Lang::Ar, 100, "100 إجراء مطلوب"),
            (Lang::He, 2, "נדרשות שתי פעולות"),
            (Lang::Ja, 7, "7 件の操作が必要です"),
        ] {
            let t = lang.texts();
            assert_eq!(lang.count(n, t.action_one, t.actions), expected);
        }
    }

    fn plurals(t: &Texts) -> [&'static [&'static str]; 8] {
        let (added, free) = (&t.added, &t.free);
        [
            t.others,
            t.actions,
            added.games,
            added.dlcs,
            added.mixed,
            free.games,
            free.dlcs,
            free.mixed,
        ]
    }

    /// "DLC" is used in all these languages; a mix mentions neither game nor DLC.
    #[test]
    fn a_dlc_is_never_called_a_game() {
        use OfferKind::{Dlc, Game};
        for lang in Lang::ALL {
            for t in [&lang.texts().added, &lang.texts().free] {
                assert!(lang.title(t, &[Dlc]).contains("DLC"), "{}", lang.tag());
                assert!(lang.title(t, &[Dlc, Dlc]).contains("DLC"), "{}", lang.tag());
                assert!(!lang.title(t, &[Game]).contains("DLC"), "{}", lang.tag());
                let mixed = lang.title(t, &[Game, Dlc, Dlc]);
                assert!(mixed.contains('3') && !mixed.contains("DLC"), "{mixed}");
                assert_ne!(mixed, lang.title(t, &[Game; 3]), "{}", lang.tag());
            }
        }
        let title = |lang: Lang, kinds: &[OfferKind]| lang.title(&lang.texts().added, kinds);
        assert_eq!(title(Lang::Fr, &[Dlc]), "DLC ajouté à votre compte");
        assert_eq!(
            title(Lang::Fr, &[Game, Dlc]),
            "2 contenus ajoutés à votre compte"
        );
        assert_eq!(
            title(Lang::Pl, &[Dlc; 5]),
            "5 DLC dodanych do Twojego konta"
        );
        assert_eq!(
            title(Lang::Ru, &[Dlc, Game]),
            "2 позиции добавлены в ваш аккаунт"
        );
    }

    fn all(t: &Texts) -> Vec<&'static str> {
        let mut all = vec![
            t.open,
            t.check,
            t.pause,
            t.resume,
            t.quit,
            t.added.game,
            t.added.dlc,
            t.free.game,
            t.free.dlc,
            t.action_one,
            t.up_to_date,
            t.checking,
            t.claiming,
            t.paused,
            t.offline,
            t.updated,
        ];
        for pair in [
            t.session_expired,
            t.captcha,
            t.two_factor,
            t.accept_terms,
            t.check_possession,
            t.store_refused,
            t.marketing,
            t.update,
        ] {
            all.extend(pair);
        }
        for forms in plurals(t) {
            all.extend(forms);
        }
        all
    }

    /// Empty text, left in another language, or copied from one language to another.
    #[test]
    fn nothing_is_left_untranslated() {
        let mut sentences = BTreeMap::new();
        for lang in Lang::ALL {
            let t = lang.texts();
            for text in all(t) {
                assert!(!text.trim().is_empty(), "{}", lang.tag());
                // In a Windows menu, "&" underlines the next letter.
                assert!(!text.contains('&'), "{text}");
            }
            for text in [t.captcha[1], t.check_possession[1], t.marketing[1]] {
                if let Some(other) = sentences.insert(text, lang.tag()) {
                    // The two kinds of Portuguese share some sentences, not all.
                    assert_eq!((other, lang.tag()), ("pt-BR", "pt-PT"), "{text}");
                }
            }
            // Expected alphabet, apart from proper nouns.
            let script = |range: std::ops::RangeInclusive<char>| {
                all(t).iter().all(|s| s.chars().any(|c| range.contains(&c)))
            };
            assert!(
                match lang {
                    Lang::Bg | Lang::Ru | Lang::Uk => script('\u{400}'..='\u{4ff}'),
                    Lang::El => script('\u{370}'..='\u{3ff}'),
                    Lang::Ar => script('\u{600}'..='\u{6ff}'),
                    Lang::He => script('\u{590}'..='\u{5ff}'),
                    Lang::Th => script('\u{e00}'..='\u{e7f}'),
                    Lang::Hi => script('\u{900}'..='\u{97f}'),
                    Lang::Ko => script('\u{ac00}'..='\u{d7a3}'),
                    Lang::Ja | Lang::ZhHans | Lang::ZhHant => script('\u{3040}'..='\u{9fff}'),
                    _ => true,
                },
                "{}",
                lang.tag()
            );
        }
    }

    /// The installer speaks the same languages, our own messages included.
    #[test]
    fn the_installer_speaks_every_language() {
        const NSIS: &[(Lang, &str, u32)] = &[
            (Lang::En, "English", 1033),
            (Lang::Fr, "French", 1036),
            (Lang::Es, "SpanishInternational", 3082),
            (Lang::De, "German", 1031),
            (Lang::It, "Italian", 1040),
            (Lang::PtBr, "PortugueseBR", 1046),
            (Lang::PtPt, "Portuguese", 2070),
            (Lang::Nl, "Dutch", 1043),
            (Lang::Pl, "Polish", 1045),
            (Lang::Cs, "Czech", 1029),
            (Lang::Sk, "Slovak", 1051),
            (Lang::Sv, "Swedish", 1053),
            (Lang::Da, "Danish", 1030),
            (Lang::Nb, "Norwegian", 1044),
            (Lang::Fi, "Finnish", 1035),
            (Lang::Hu, "Hungarian", 1038),
            (Lang::Ro, "Romanian", 1048),
            (Lang::Bg, "Bulgarian", 1026),
            (Lang::El, "Greek", 1032),
            (Lang::Tr, "Turkish", 1055),
            (Lang::Uk, "Ukrainian", 1058),
            (Lang::Ru, "Russian", 1049),
            (Lang::Ja, "Japanese", 1041),
            (Lang::Ko, "Korean", 1042),
            (Lang::ZhHans, "SimpChinese", 2052),
            (Lang::ZhHant, "TradChinese", 1028),
            (Lang::Id, "Indonesian", 1057),
            (Lang::Vi, "Vietnamese", 1066),
            (Lang::Th, "Thai", 1054),
            (Lang::Hi, "Hindi", 1081),
            (Lang::Ar, "Arabic", 1025),
            (Lang::He, "Hebrew", 1037),
        ];
        let langs: Vec<Lang> = NSIS.iter().map(|(lang, ..)| *lang).collect();
        assert_eq!(langs, Lang::ALL);

        let config: serde_json::Value =
            serde_json::from_str(include_str!("../../tauri.conf.json")).unwrap();
        let nsis = &config["bundle"]["windows"]["nsis"];
        // Order matters: the first one is used when Windows speaks a language we do not have.
        let names: Vec<&str> = NSIS.iter().map(|(_, name, _)| *name).collect();
        assert_eq!(nsis["languages"], serde_json::json!(names));

        let messages = include_str!("../../installer/messages.nsh");
        for (_, name, id) in NSIS {
            let calls = messages.matches(&format!("RAZZIA_MESSAGES {id} ")).count();
            assert_eq!(calls, 1, "{name} in messages.nsh");
        }

        // Texts that Tauri does not have in these languages: same keys everywhere.
        let keys = |file: &str, name: &str| -> BTreeSet<String> {
            let id = format!("${{LANG_{}}}", name.to_uppercase());
            let lines = file
                .lines()
                .filter(|l| !l.starts_with(';') && !l.is_empty());
            lines
                .map(|line| {
                    let words: Vec<&str> = line.splitn(4, ' ').collect();
                    assert_eq!((words[0], words[2]), ("LangString", id.as_str()), "{name}");
                    assert!(
                        words[3].len() > 4 && words[3].ends_with('"'),
                        "{name} : {line}"
                    );
                    words[1].to_owned()
                })
                .collect()
        };
        let mut expected = None;
        for (name, path) in nsis["customLanguageFiles"].as_object().unwrap() {
            let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
            let file = std::fs::read_to_string(root.join(path.as_str().unwrap())).unwrap();
            let found = keys(&file, name);
            assert_eq!(&found, expected.get_or_insert(found.clone()), "{name}");
            assert_eq!(found.len(), 28, "{name}");
        }
    }
}
