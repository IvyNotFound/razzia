//! Fiche d'un jeu, lue chez sa boutique et par son identifiant exact : aucune recherche par titre.
//!
//! Chaque boutique est lue dans la langue demandée **et** en anglais : toutes rendent le texte
//! anglais sans le dire quand la traduction manque, et seule la comparaison le montre.
//!
//! Boutique sans fiche : `Ok` avec le titre seul. Panne : `Err`, pour que `core` ne retienne rien.

use crate::{
    epic::Image,
    epic_catalog::{self, Answer},
    genres,
    http::{Fetch, FetchError, get_json},
    normalize,
    steam::service_url,
    text::{Markup, plain},
};
use chrono::{DateTime, Duration, NaiveDate};
use razzia_contracts::{
    api::{GameDetails, Trailer, is_youtube_id},
    offer::{Genre, Offer, OfferKind, StoreId},
    store::StoreError,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::collections::HashMap;
use url::Url;

const MAX_SCREENSHOTS: usize = 6;
const MAX_GENRES: usize = 8;

/// Une langue et son nom dans chaque boutique. `None` : la boutique ne la propose pas.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Language {
    tag: &'static str,
    epic: &'static str,
    gog: Option<&'static str>,
    steam: Option<&'static str>,
}

const fn language(
    tag: &'static str,
    epic: &'static str,
    gog: Option<&'static str>,
    steam: Option<&'static str>,
) -> Language {
    Language {
        tag,
        epic,
        gog,
        steam,
    }
}

const ENGLISH: Language = language("en", "en-US", Some("en-US"), Some("english"));
const LANGUAGES: [Language; 32] = [
    ENGLISH,
    language("id", "id", None, Some("indonesian")),
    language("cs", "cs", None, Some("czech")),
    language("da", "da", None, Some("danish")),
    language("de", "de", Some("de-DE"), Some("german")),
    language("es", "es-ES", None, Some("spanish")),
    language("fr", "fr", Some("fr-FR"), Some("french")),
    language("it", "it", None, Some("italian")),
    language("hu", "hu", None, Some("hungarian")),
    language("nl", "nl", None, Some("dutch")),
    language("nb", "no", None, Some("norwegian")),
    language("pl", "pl", Some("pl-PL"), Some("polish")),
    language("pt-BR", "pt-BR", None, Some("brazilian")),
    language("pt-PT", "pt-PT", None, Some("portuguese")),
    language("ro", "ro", None, Some("romanian")),
    language("sk", "sk", None, None),
    language("fi", "fi", None, Some("finnish")),
    language("sv", "sv", None, Some("swedish")),
    language("vi", "vi", None, Some("vietnamese")),
    language("tr", "tr", None, Some("turkish")),
    language("el", "el", None, Some("greek")),
    language("bg", "bg", None, Some("bulgarian")),
    language("ru", "ru", Some("ru-RU"), Some("russian")),
    language("uk", "uk", None, Some("ukrainian")),
    language("he", "he", None, None),
    language("ar", "ar", None, Some("arabic")),
    language("hi", "hi", None, None),
    language("th", "th", None, Some("thai")),
    language("ko", "ko", None, Some("koreana")),
    language("ja", "ja", None, Some("japanese")),
    language("zh-Hans", "zh-Hans", Some("zh-Hans"), Some("schinese")),
    language("zh-Hant", "zh-Hant", None, Some("tchinese")),
];

impl Language {
    /// Mêmes règles que l'interface (`matchLanguage`) ; inconnue : l'anglais.
    fn find(tag: &str) -> Language {
        let tag = tag.to_ascii_lowercase().replace('_', "-");
        let mut parts = tag.split('-');
        let main = parts.next().unwrap_or_default();
        let rest: Vec<&str> = parts.collect();
        let has = |wanted: &[&str]| rest.iter().any(|p| wanted.contains(p));
        let wanted = match main {
            "zh" if has(&["hant"]) || (!has(&["hans"]) && has(&["tw", "hk", "mo"])) => "zh-Hant",
            "zh" => "zh-Hans",
            "pt" if rest.is_empty() || has(&["br"]) => "pt-BR",
            "pt" => "pt-PT",
            "no" | "nn" => "nb",
            other => other,
        };
        LANGUAGES
            .into_iter()
            .find(|l| l.tag == wanted)
            .unwrap_or(ENGLISH)
    }
}

/// Ce qu'une boutique dit d'un jeu, dans une langue.
#[derive(Debug, Clone, Default)]
struct Sheet {
    title: String,
    /// Du plus complet au plus court.
    texts: Vec<Option<String>>,
    developers: Vec<String>,
    publishers: Vec<String>,
    genres: Vec<String>,
    genre_codes: Vec<Genre>,
    released: Option<NaiveDate>,
    screenshots: Vec<String>,
    trailer: Option<Trailer>,
}

pub(crate) async fn fetch(
    http: &dyn Fetch,
    offer: &Offer,
    language: &str,
) -> Result<GameDetails, StoreError> {
    let language = Language::find(language);
    let sheets = match (offer.kind, offer.store) {
        (OfferKind::Mystery, _) => None,
        (_, StoreId::Epic) => epic(http, offer, language).await?,
        (_, StoreId::Gog) => gog(http, offer, language).await?,
        (_, StoreId::Steam) => steam(http, offer, language).await?,
    };
    Ok(match sheets {
        Some((local, english)) => assemble(offer, language, local, &english),
        None => assemble(offer, language, Sheet::default(), &Sheet::default()),
    })
}

fn assemble(offer: &Offer, language: Language, local: Sheet, english: &Sheet) -> GameDetails {
    let (description, language) = choose(language, &local.texts, &english.texts);
    let mut screenshots: Vec<String> = Vec::new();
    for raw in &local.screenshots {
        if let Some(url) = normalize::image_url(offer.store, raw)
            && !screenshots.contains(&url)
            && screenshots.len() < MAX_SCREENSHOTS
        {
            screenshots.push(url);
        }
    }
    GameDetails {
        id: offer.id.clone(),
        title: normalize::title(&local.title).unwrap_or_else(|| offer.title.clone()),
        description,
        language: language.map(str::to_owned),
        developer: names(&local.developers, usize::MAX).map(|n| n.join(", ")),
        publisher: names(&local.publishers, usize::MAX).map(|n| n.join(", ")),
        genres: names(&local.genres, MAX_GENRES).unwrap_or_default(),
        genre_codes: local.genre_codes,
        released: local.released.map(|d| d.format("%Y-%m-%d").to_string()),
        screenshots,
        trailer: local.trailer,
    }
}

fn names(raw: &[String], max: usize) -> Option<Vec<String>> {
    let mut names: Vec<String> = Vec::new();
    for name in raw.iter().filter_map(|n| normalize::title(n)) {
        if !names.contains(&name) && names.len() < max {
            names.push(name);
        }
    }
    (!names.is_empty()).then_some(names)
}

/// Le texte le plus complet vraiment traduit, même court ; sinon l'anglais.
/// Langue `None` quand rien ne permet de l'affirmer.
fn choose(
    language: Language,
    local: &[Option<String>],
    english: &[Option<String>],
) -> (Option<String>, Option<&'static str>) {
    if language != ENGLISH {
        let translated = local.iter().zip(english).find_map(|(text, english)| {
            text.as_ref()
                .filter(|t| Some(*t) != english.as_ref() && !is_english(t))
        });
        if let Some(text) = translated {
            return (Some(text.clone()), Some(language.tag));
        }
    }
    let texts = || english.iter().chain(local).flatten();
    match texts().find(|t| is_english(t)) {
        Some(text) => (Some(text.clone()), Some(ENGLISH.tag)),
        None => (texts().next().cloned(), None),
    }
}

/// Une boutique range parfois une autre langue sous « anglais », et l'inverse.
fn is_english(text: &str) -> bool {
    const COMMON: [&str; 10] = [
        "the", "and", "of", "to", "with", "your", "you", "from", "this", "is",
    ];
    let lower = text.to_lowercase();
    let (mut all, mut common) = (0, 0);
    for word in lower
        .split(|c: char| !c.is_alphabetic())
        .filter(|w| !w.is_empty())
    {
        all += 1;
        common += usize::from(COMMON.contains(&word));
    }
    // Les textes observés dépassent 15 % ; « is » et « of » existent aussi en néerlandais.
    common * 100 >= all * 8 && common > 0
}

/// Lit la langue demandée et l'anglais. `None` : la boutique ne connaît pas ce jeu.
async fn both<T: DeserializeOwned + Clone>(
    http: &dyn Fetch,
    local: String,
    english: String,
) -> Result<(T, T), FetchError> {
    if local == english {
        let only: T = get_json(http, &english).await?;
        return Ok((only.clone(), only));
    }
    tokio::try_join!(get_json(http, &local), get_json(http, &english))
}

// --- Epic -------------------------------------------------------------------------------------

pub(crate) fn epic_offer_url(sandbox: &str, offer: &str, locale: &str) -> String {
    epic_catalog::url(
        "query sheet($sandbox: String!, $offer: String!, $locale: String!) { Catalog { local: catalogOffer(namespace: $sandbox, id: $offer, locale: $locale) { ...sheet } english: catalogOffer(namespace: $sandbox, id: $offer, locale: \"en-US\") { ...sheet } } } fragment sheet on CatalogOffer { id namespace title description longDescription developerDisplayName publisherDisplayName pcReleaseDate tags { id name groupName } keyImages { type url } }",
        &json!({ "sandbox": sandbox, "offer": offer, "locale": locale }),
    )
}

#[derive(Deserialize)]
struct OfferData {
    #[serde(rename = "Catalog")]
    catalog: Catalog,
}

#[derive(Deserialize)]
struct Catalog {
    local: Option<EpicOffer>,
    english: Option<EpicOffer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EpicOffer {
    id: String,
    namespace: String,
    title: String,
    description: Option<String>,
    long_description: Option<String>,
    developer_display_name: Option<String>,
    publisher_display_name: Option<String>,
    pc_release_date: Option<String>,
    tags: Option<Vec<Option<EpicTag>>>,
    key_images: Option<Vec<Image>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EpicTag {
    id: String,
    name: Option<String>,
    group_name: Option<String>,
}

impl EpicOffer {
    fn sheet(self) -> Sheet {
        let plain = |raw: Option<String>| plain(&raw?, Markup::Markdown);
        let tags: Vec<EpicTag> = self
            .tags
            .into_iter()
            .flatten()
            .flatten()
            .filter(|t| t.group_name.as_deref() == Some("genre"))
            .collect();
        Sheet {
            title: self.title,
            texts: vec![plain(self.long_description), plain(self.description)],
            developers: self.developer_display_name.into_iter().collect(),
            publishers: self.publisher_display_name.into_iter().collect(),
            genre_codes: genres::epic(tags.iter().map(|t| t.id.as_str())),
            genres: tags.into_iter().filter_map(|t| t.name).collect(),
            // Epic écrit minuit, heure du studio : 22 h ou 23 h UTC la veille pour l'Europe.
            released: self
                .pc_release_date
                .and_then(|raw| normalize::utc(&raw))
                .and_then(|date| date.checked_add_signed(Duration::hours(2)))
                .map(|date| date.date_naive()),
            screenshots: self
                .key_images
                .into_iter()
                .flatten()
                .filter(|i| i.r#type == "featuredMedia")
                .filter_map(|i| epic_screenshot(&i.url))
                .collect(),
            // Aucune vidéo d'Epic ne se lit avec son son : voir `docs/sources.md`.
            trailer: None,
        }
    }
}

/// L'original pèse près de 2 Mo : le serveur d'images le réduit, comme pour les pages d'Epic.
fn epic_screenshot(raw: &str) -> Option<String> {
    let mut url = Url::parse(raw).ok()?;
    url.set_query(Some("w=1280&h=720&quality=medium&resize=1"));
    Some(url.into())
}

async fn epic(
    http: &dyn Fetch,
    offer: &Offer,
    language: Language,
) -> Result<Option<(Sheet, Sheet)>, StoreError> {
    let known = offer
        .claim_ref
        .as_deref()
        .and_then(|r| r.split_once('-'))
        .filter(|(sandbox, id)| epic_catalog::is_id(sandbox) && epic_catalog::is_id(id));
    let (sandbox, id) = match known {
        Some((sandbox, id)) => (sandbox.to_owned(), id.to_owned()),
        None => {
            let slug = &offer.product_ref;
            if !normalize::is_slug(slug) {
                return Err(StoreError::Internal("slug invalide"));
            }
            let mut found = epic_catalog::products(http, std::slice::from_ref(slug)).await?;
            match found.remove(slug) {
                Some(product) => (product.sandbox, product.offer),
                None => return Ok(None),
            }
        }
    };
    let answer: Answer<OfferData> =
        get_json(http, &epic_offer_url(&sandbox, &id, language.epic)).await?;
    let Some(OfferData { catalog }) = answer.read()? else {
        return Ok(None);
    };
    let (Some(local), Some(english)) = (catalog.local, catalog.english) else {
        return Ok(None);
    };
    if [&local, &english]
        .iter()
        .any(|o| o.id != id || o.namespace != sandbox)
    {
        return Err(FetchError::Changed("offre du catalogue Epic").into());
    }
    Ok(Some((local.sheet(), english.sheet())))
}

// --- GOG --------------------------------------------------------------------------------------

pub(crate) fn gog_url(id: &str, locale: &str) -> String {
    format!("https://api.gog.com/v2/games/{id}?locale={locale}")
}

#[derive(Clone, Deserialize)]
struct GogGame {
    description: Option<String>,
    overview: Option<String>,
    #[serde(rename = "_embedded")]
    embedded: GogParts,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GogParts {
    product: GogProduct,
    #[serde(default)]
    developers: Vec<Named>,
    publisher: Option<Named>,
    #[serde(default)]
    tags: Vec<GogTag>,
    #[serde(default)]
    properties: Vec<GogTag>,
    #[serde(default)]
    screenshots: Vec<GogScreenshot>,
    /// Lues à part : une forme inattendue ne fait pas perdre la fiche.
    #[serde(default)]
    videos: Value,
}

#[derive(Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
struct GogProduct {
    id: u64,
    title: String,
    /// Sortie du jeu ; celle sur GOG est à part.
    global_release_date: Option<String>,
    gog_release_date: Option<String>,
}

#[derive(Clone, Deserialize)]
struct Named {
    name: String,
}

#[derive(Clone, Deserialize)]
struct GogTag {
    name: String,
    slug: String,
}

#[derive(Clone, Deserialize)]
struct GogScreenshot {
    #[serde(rename = "_links")]
    links: GogLinks,
}

#[derive(Clone, Deserialize)]
struct GogLinks {
    #[serde(rename = "self")]
    own: GogLink,
}

#[derive(Clone, Deserialize)]
struct GogLink {
    href: String,
}

impl GogGame {
    fn sheet(self) -> Sheet {
        let plain = |raw: Option<String>| plain(&raw?, Markup::Html);
        let names = |named: Vec<Named>| named.into_iter().map(|n| n.name).collect();
        let parts = self.embedded;
        let released = parts
            .product
            .global_release_date
            .or(parts.product.gog_release_date);
        Sheet {
            title: parts.product.title,
            texts: vec![plain(self.description), plain(self.overview)],
            developers: names(parts.developers),
            publishers: names(parts.publisher.into_iter().collect()),
            genre_codes: genres::gog(
                parts.tags.iter().map(|t| t.slug.as_str()),
                parts.properties.iter().map(|t| t.slug.as_str()),
            ),
            genres: parts.tags.into_iter().map(|t| t.name).collect(),
            // Le jour tel qu'écrit, dans le fuseau de GOG.
            released: released
                .and_then(|raw| DateTime::parse_from_rfc3339(&raw).ok())
                .map(|date| date.date_naive()),
            screenshots: parts
                .screenshots
                .into_iter()
                .map(|s| s.links.own.href.replace("{formatter}", "1600"))
                .collect(),
            trailer: gog_trailer(&parts.videos),
        }
    }
}

/// Seul l'identifiant est repris, jamais l'adresse.
fn gog_trailer(videos: &Value) -> Option<Trailer> {
    videos.as_array()?.iter().find_map(|video| {
        let id = video["videoId"].as_str()?;
        (video["provider"] == "youtube" && is_youtube_id(id)).then(|| Trailer::Youtube {
            video_id: id.to_owned(),
        })
    })
}

async fn gog(
    http: &dyn Fetch,
    offer: &Offer,
    language: Language,
) -> Result<Option<(Sheet, Sheet)>, StoreError> {
    let id = &offer.product_ref;
    if !normalize::is_number(id) {
        return Err(StoreError::Internal("identifiant GOG invalide"));
    }
    let english = gog_url(id, "en-US");
    let local = language.gog.map_or(english.clone(), |l| gog_url(id, l));
    let (local, english): (GogGame, GogGame) = match both(http, local, english).await {
        Err(FetchError::Missing) => return Ok(None),
        other => other?,
    };
    if [&local, &english]
        .iter()
        .any(|g| g.embedded.product.id.to_string() != *id)
    {
        return Err(FetchError::Changed("identifiant GOG").into());
    }
    Ok(Some((local.sheet(), english.sheet())))
}

// --- Steam ------------------------------------------------------------------------------------

pub(crate) fn steam_url(app_id: &str, language: &str) -> String {
    format!(
        "https://store.steampowered.com/api/appdetails?appids={app_id}&cc=FR&l={language}&filters=basic,developers,publishers,genres,screenshots,release_date,movies"
    )
}

/// Étiquettes des joueurs : `appdetails` ne connaît ni l'horreur, ni la réflexion, ni le tir.
pub(crate) fn steam_tags_url(app_id: &str) -> String {
    let id = app_id.parse::<u64>().unwrap_or_default();
    service_url(
        "IStoreBrowseService/GetItems",
        json!({ "ids": [{ "appid": id }] }),
        json!({ "include_tag_count": 8 }),
    )
}

#[derive(Deserialize)]
struct SteamTags {
    response: SteamItems,
}

#[derive(Deserialize)]
struct SteamItems {
    store_items: Vec<SteamItem>,
}

#[derive(Deserialize)]
struct SteamItem {
    id: u64,
    #[serde(default)]
    tags: Vec<SteamTag>,
}

#[derive(Deserialize)]
struct SteamTag {
    tagid: u64,
    weight: u64,
}

#[derive(Clone, Deserialize)]
struct SteamAnswer {
    success: bool,
    data: Option<SteamApp>,
}

#[derive(Clone, Deserialize)]
struct SteamApp {
    steam_appid: u64,
    name: String,
    about_the_game: Option<String>,
    short_description: Option<String>,
    #[serde(default)]
    developers: Vec<String>,
    #[serde(default)]
    publishers: Vec<String>,
    #[serde(default)]
    genres: Vec<SteamGenre>,
    #[serde(default)]
    screenshots: Vec<SteamScreenshot>,
    /// Lues à part : une forme inattendue ne fait pas perdre la fiche.
    #[serde(default)]
    movies: Value,
    release_date: Option<SteamDate>,
}

#[derive(Clone, Deserialize)]
struct SteamGenre {
    id: String,
    description: String,
}

#[derive(Clone, Deserialize)]
struct SteamScreenshot {
    path_full: String,
}

#[derive(Clone, Deserialize)]
struct SteamDate {
    coming_soon: bool,
    date: String,
}

impl SteamApp {
    fn sheet(self, tags: &[(u64, u64)]) -> Sheet {
        let plain = |raw: Option<String>| plain(&raw?, Markup::Html);
        Sheet {
            title: self.name,
            texts: vec![plain(self.about_the_game), plain(self.short_description)],
            developers: self.developers,
            publishers: self.publishers,
            genre_codes: genres::steam(self.genres.iter().map(|g| g.id.as_str()), tags),
            genres: self.genres.into_iter().map(|g| g.description).collect(),
            // Écrite dans la langue demandée : seule la fiche anglaise donne une date lisible.
            released: self
                .release_date
                .filter(|d| !d.coming_soon)
                .and_then(|d| NaiveDate::parse_from_str(&d.date, "%d %b, %Y").ok()),
            screenshots: self.screenshots.into_iter().map(|s| s.path_full).collect(),
            trailer: steam_trailer(&self.movies),
        }
    }
}

fn steam_trailer(movies: &Value) -> Option<Trailer> {
    movies.as_array()?.iter().find_map(|movie| {
        let poster = movie["thumbnail"].as_str();
        Some(Trailer::Stream {
            url: normalize::steam_stream(movie["hls_h264"].as_str()?)?,
            poster: poster.and_then(|p| normalize::image_url(StoreId::Steam, p)),
        })
    })
}

async fn steam(
    http: &dyn Fetch,
    offer: &Offer,
    language: Language,
) -> Result<Option<(Sheet, Sheet)>, StoreError> {
    let id = &offer.product_ref;
    if !normalize::is_number(id) {
        return Err(StoreError::Internal("appid invalide"));
    }
    let english = steam_url(id, "english");
    let local = language.steam.map_or(english.clone(), |l| steam_url(id, l));
    type Apps = HashMap<String, SteamAnswer>;
    let tags_url = steam_tags_url(id);
    let ((mut local, mut english), tags): ((Apps, Apps), SteamTags) =
        tokio::try_join!(both(http, local, english), get_json(http, &tags_url))?;
    let changed = FetchError::Changed("fiche Steam");
    let (Some(local), Some(english)) = (local.remove(id), english.remove(id)) else {
        return Err(changed.into());
    };
    if !local.success || !english.success {
        return Ok(None);
    }
    let (Some(local), Some(english)) = (local.data, english.data) else {
        return Err(changed.into());
    };
    if [&local, &english]
        .iter()
        .any(|a| a.steam_appid.to_string() != *id)
    {
        return Err(changed.into());
    }
    let tags: Vec<(u64, u64)> = tags
        .response
        .store_items
        .into_iter()
        .filter(|item| item.id.to_string() == *id)
        .flat_map(|item| item.tags)
        .map(|tag| (tag.tagid, tag.weight))
        .collect();
    let (mut local, english) = (local.sheet(&tags), english.sheet(&tags));
    local.released = english.released;
    Ok(Some((local, english)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn language_tags_follow_the_interface() {
        for (tag, expected) in [
            ("fr", "fr"),
            ("fr-FR", "fr"),
            ("FR_ca", "fr"),
            ("zh", "zh-Hans"),
            ("zh-CN", "zh-Hans"),
            ("zh-TW", "zh-Hant"),
            ("zh-Hant-HK", "zh-Hant"),
            ("zh-Hans-HK", "zh-Hans"),
            ("pt", "pt-BR"),
            ("pt-PT", "pt-PT"),
            ("pt-AO", "pt-PT"),
            ("nn-NO", "nb"),
            ("xx", "en"),
            ("", "en"),
        ] {
            assert_eq!(Language::find(tag).tag, expected, "{tag}");
        }
    }

    #[test]
    fn the_language_is_only_stated_when_it_is_known() {
        let text = |s: &str| Some(s.to_owned());
        let english = text("Explore the forest with your friends and survive.");
        let short = text("Survive the night with your friends.");
        let french = text("Explorez la forêt entre amis.");
        let german = text("Erkunde den Wald mit deinen Freunden.");
        let fr = Language::find("fr");

        let translated = choose(fr, &[french.clone(), None], &[english.clone(), None]);
        assert_eq!(translated, (french.clone(), Some("fr")));
        // Long texte non traduit, résumé traduit : le résumé.
        let summary = choose(
            fr,
            &[english.clone(), french.clone()],
            &[english.clone(), short.clone()],
        );
        assert_eq!(summary, (french, Some("fr")));
        let fallback = choose(fr, &[english.clone(), None], &[english.clone(), None]);
        assert_eq!(fallback, (english.clone(), Some("en")));
        // Une autre version anglaise n'est pas une traduction.
        let variant = choose(fr, &[short, None], &[english.clone(), None]);
        assert_eq!(variant, (english, Some("en")));
        // Texte allemand rangé sous « anglais ».
        for asked in [fr, ENGLISH] {
            let unknown = choose(asked, &[german.clone(), None], &[german.clone(), None]);
            assert_eq!(unknown, (german.clone(), None));
        }
        assert_eq!(choose(fr, &[None], &[None]), (None, None));
    }
}
