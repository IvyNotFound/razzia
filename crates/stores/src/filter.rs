//! Filtre des requêtes d'une fenêtre, iframes et workers compris.
//!
//! Annuler une navigation ne suffit pas : WebView2 a pu envoyer la requête, cookies compris.
//! Seul endroit de la caisse qui appelle WebView2 directement, donc seul module `unsafe`.
//!
//! Non couvert par WebView2 : les WebSockets, et la cible d'une redirection décidée par un
//! serveur, dont seule la première adresse passe ici.

#![allow(unsafe_code)]

use tauri::webview::PlatformWebview;
use webview2_com::{
    Microsoft::Web::WebView2::Win32::{
        COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL, COREWEBVIEW2_WEB_RESOURCE_REQUEST_SOURCE_KINDS_ALL,
        ICoreWebView2_22, ICoreWebView2WebResourceRequest,
    },
    WebResourceRequestedEventHandler, take_pwstr,
};
use windows::core::{Interface, PWSTR, Result, w};

fn address(request: &ICoreWebView2WebResourceRequest) -> Result<String> {
    let mut raw = PWSTR::null();
    // SAFETY : `raw` est un emplacement valide pour la durée de l'appel. En cas de succès,
    // WebView2 y place une chaîne allouée par COM, que `take_pwstr` libère une seule fois.
    unsafe {
        request.Uri(&mut raw)?;
        Ok(take_pwstr(raw))
    }
}

/// Répond 403 sur place à chaque requête que `allows` refuse, ou dont l'adresse est illisible.
/// Le gestionnaire appartient à la webview : il est libéré avec elle.
///
/// À appeler sur le fil de la fenêtre, avant toute navigation.
pub(crate) fn install(
    webview: &PlatformWebview,
    allows: impl Fn(&str) -> bool + 'static,
) -> Result<()> {
    let environment = webview.environment();
    // SAFETY : `with_webview` donne un contrôleur vivant, sur le fil qui l'a créé.
    let core: ICoreWebView2_22 = unsafe { webview.controller().CoreWebView2()? }.cast()?;
    let handler = WebResourceRequestedEventHandler::create(Box::new(move |_, args| {
        let Some(args) = args else {
            return Ok(());
        };
        // SAFETY : `args` est valide pendant tout l'appel du gestionnaire, sur ce même fil.
        let request = unsafe { args.Request() };
        if request
            .and_then(|r| address(&r))
            .is_ok_and(|url| allows(&url))
        {
            return Ok(());
        }
        // SAFETY : mêmes conditions ; l'environnement est retenu par cette fermeture et les
        // textes sont des constantes terminées par un zéro.
        unsafe {
            let refusal = environment.CreateWebResourceResponse(None, 403, w!("Bloque"), w!(""))?;
            args.SetResponse(&refusal)
        }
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
