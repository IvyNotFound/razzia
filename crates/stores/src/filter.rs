//! Filtre des requêtes d'une fenêtre, iframes et workers compris.
//!
//! Annuler une navigation ne suffit pas : WebView2 a pu envoyer la requête, cookies compris.
//! Seul endroit de la caisse qui appelle WebView2 directement, donc seul module `unsafe`.
//!
//! Limites connues, que cet événement de WebView2 ne montre pas :
//! - les WebSockets ;
//! - les préchargements demandés par une page avec `<script type="speculationrules">` ;
//! - la cible d'une redirection décidée par un serveur, dont seule la première adresse passe ici.
//!
//! Aucune ne permet d'agir à la place du connecteur : elles laissent partir une requête de la
//! page, sans jamais afficher le panier ni le paiement.

#![allow(unsafe_code)]

use tauri::webview::PlatformWebview;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        ICoreWebView2_22, ICoreWebView2WebResourceRequest, ICoreWebView2WebResourceResponse,
    },
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::{
    Win32::Foundation::E_POINTER,
    core::{Interface, PWSTR, Result, w},
};

fn address(request: &ICoreWebView2WebResourceRequest) -> Result<String> {
    let mut raw = PWSTR::null();
    // SAFETY : `raw` est un emplacement valide pour la durée de l'appel. En cas de succès,
    // WebView2 y place une chaîne allouée par COM, que `take_pwstr` libère une seule fois.
    unsafe {
        request.Uri(&mut raw)?;
        Ok(take_pwstr(raw))
    }
}

/// Fabrique la réponse 403 rendue à la place du serveur.
pub(crate) fn refusal(
    webview: &PlatformWebview,
) -> impl Fn() -> Result<ICoreWebView2WebResourceResponse> + 'static {
    let environment = webview.environment();
    move || {
        // SAFETY : l'environnement est retenu par cette fermeture, appelée sur le fil de la
        // fenêtre. Les textes sont des constantes terminées par un zéro.
        unsafe { environment.CreateWebResourceResponse(None, 403, w!("Bloque"), w!("")) }
    }
}

/// Répond par `refusal` à chaque requête que `allows` refuse, ou dont l'adresse est illisible. Si
/// cette réponse est impossible, arrête la page et appelle `close`.
/// Le gestionnaire appartient à la webview : il est libéré avec elle.
///
/// À appeler sur le fil de la fenêtre, avant toute navigation.
pub(crate) fn install(
    webview: &PlatformWebview,
    allows: impl Fn(&str) -> bool + 'static,
    refusal: impl Fn() -> Result<ICoreWebView2WebResourceResponse> + 'static,
    close: impl Fn() + 'static,
) -> Result<()> {
    // SAFETY : `with_webview` donne un contrôleur vivant, sur le fil qui l'a créé.
    let core: ICoreWebView2_22 = unsafe { webview.controller().CoreWebView2()? }.cast()?;
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |sender, args| {
        let refused = args.ok_or_else(|| E_POINTER.into()).and_then(|args| {
            // SAFETY : `args` est valide pendant tout l'appel du gestionnaire, sur ce même fil.
            let request = unsafe { args.Request() };
            if request
                .and_then(|r| address(&r))
                .is_ok_and(|url| allows(&url))
            {
                return Ok(());
            }
            let response = refusal()?;
            // SAFETY : mêmes conditions, avec une réponse vivante.
            unsafe { args.SetResponse(&response) }
        });
        if refused.is_err() {
            if let Some(core) = sender {
                // SAFETY : l'émetteur est la webview de cet événement, vivante, sur son fil.
                let _ = unsafe { core.Stop() };
            }
            close();
        }
        refused
    }));
    let mut token = Default::default();
    // SAFETY : objets COM vivants, sur leur fil ; `token` est un emplacement valide. WebView2
    // garde sa propre référence au gestionnaire.
    unsafe {
        core.add_WebResourceRequested(&handler, &mut token)?;
        core.AddWebResourceRequestedFilterWithRequestSourceKinds(
            w!("*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
            COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        )
    }
}
