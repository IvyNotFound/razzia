//! Catalogue public d'Epic, celui que lisent les pages de sa boutique. Sans compte ni cookie.

use crate::{
    epic::{Image, cover},
    http::{Fetch, FetchError, get_json},
};
use serde::Deserialize;
use serde_json::{Map, Value};
use std::{collections::HashMap, fmt::Write};

/// Vrais identifiants d'un produit, et sa jaquette.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Product {
    pub sandbox: String,
    pub offer: String,
    pub cover: Option<String>,
}

pub(crate) fn url(query: &str, variables: &Value) -> String {
    let query: String = url::form_urlencoded::Serializer::new(String::new())
        .append_pair("query", query)
        .append_pair("variables", &variables.to_string())
        .finish();
    format!("https://store.epicgames.com/graphql?{query}")
}

/// Une seule requête pour tous les slugs, déjà validés par [`crate::normalize::is_slug`].
pub(crate) fn products_url<S: AsRef<str>>(slugs: &[S]) -> String {
    let (mut parameters, mut fields) = (Vec::new(), String::new());
    let mut variables = Map::new();
    for (i, slug) in slugs.iter().enumerate() {
        parameters.push(format!("$p{i}: String!"));
        // Écrire dans une chaîne n'échoue pas.
        let _ = write!(fields, "p{i}: mapping(pageSlug: $p{i}) {{ ...page }} ");
        variables.insert(format!("p{i}"), slug.as_ref().into());
    }
    let query = format!(
        "query products({}) {{ StorePageMapping {{ {fields}}} }} fragment page on PageSandboxModel {{ pageSlug sandboxId mappings {{ offerId offer(locale: \"fr\") {{ keyImages {{ type url }} }} }} }}",
        parameters.join(", ")
    );
    url(&query, &variables.into())
}

#[derive(Deserialize)]
pub(crate) struct Answer<T> {
    data: Option<T>,
    #[serde(default)]
    errors: Vec<Failure>,
}

#[derive(Deserialize)]
struct Failure {
    status: Option<u32>,
}

impl<T> Answer<T> {
    /// Une réponse peut porter des erreurs avec un statut 200. Seule l'erreur 404 dit que le
    /// produit n'existe pas ; les autres sont des pannes.
    pub fn read(self) -> Result<Option<T>, FetchError> {
        if self.errors.iter().any(|e| e.status != Some(404)) {
            return Err(FetchError::Changed("catalogue Epic"));
        }
        match self.data {
            Some(data) => Ok(Some(data)),
            None if self.errors.is_empty() => Err(FetchError::Changed("catalogue Epic")),
            None => Ok(None),
        }
    }
}

#[derive(Deserialize)]
struct PageData {
    #[serde(rename = "StorePageMapping")]
    pages: HashMap<String, Option<Page>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Page {
    page_slug: String,
    sandbox_id: Option<String>,
    mappings: Option<PageOffer>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PageOffer {
    offer_id: Option<String>,
    offer: Option<Images>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Images {
    key_images: Option<Vec<Image>>,
}

pub(crate) fn is_id(id: &str) -> bool {
    (1..=64).contains(&id.len()) && id.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// Par slug. Un slug inconnu, ou sans offre principale, manque : rien n'est deviné.
pub(crate) async fn products<S: AsRef<str>>(
    http: &dyn Fetch,
    slugs: &[S],
) -> Result<HashMap<String, Product>, FetchError> {
    if slugs.is_empty() {
        return Ok(HashMap::new());
    }
    let answer: Answer<PageData> = get_json(http, &products_url(slugs)).await?;
    let mut products = HashMap::new();
    let Some(mut data) = answer.read()? else {
        return Ok(products);
    };
    for (i, slug) in slugs.iter().enumerate() {
        let Some(page) = data.pages.remove(&format!("p{i}")).flatten() else {
            continue;
        };
        if page.page_slug != slug.as_ref() {
            return Err(FetchError::Changed("page du catalogue Epic"));
        }
        let (Some(sandbox), Some(main)) = (page.sandbox_id, page.mappings) else {
            continue;
        };
        let images = main.offer.and_then(|o| o.key_images).unwrap_or_default();
        if let Some(offer) = main.offer_id
            && is_id(&sandbox)
            && is_id(&offer)
        {
            let product = Product {
                sandbox,
                offer,
                cover: cover(&images),
            };
            products.insert(page.page_slug, product);
        }
    }
    Ok(products)
}
