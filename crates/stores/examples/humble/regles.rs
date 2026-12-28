use super::*;

fn asked(method: &str, url: &str, action: Option<&str>) -> Asked {
    Asked {
        method: method.into(),
        url: url.into(),
        action: action.map(Into::into),
    }
}

#[test]
fn only_the_list_action_may_be_posted_in_the_background() {
    let site = Url::parse("https://www.humblebundle.com").unwrap();
    let read = Rule::Read(Some("aa".into()));
    let lib = "https://www.humblebundle.com/home/library";
    let yes = |r: &Rule, m, u: &str, a| allows(r, &site, &asked(m, u, a));
    assert!(yes(&read, "GET", lib, None));
    assert!(yes(&read, "GET", &format!("{lib}?page=2"), None));
    assert!(yes(&read, "POST", lib, Some("aa")));
    for (m, u, a) in [
        ("POST", lib.to_owned(), None),
        ("POST", lib.to_owned(), Some("bb")),
        ("POST", format!("{lib}/content/x"), Some("aa")),
        ("PUT", lib.to_owned(), Some("aa")),
        ("GET", format!("{lib}?_rsc=1"), None),
        ("GET", format!("{lib}/content/x"), None),
        (
            "GET",
            "https://www.humblebundle.com/membership/home".into(),
            None,
        ),
        ("GET", "https://autre.test/home/library".into(), None),
    ] {
        assert!(!yes(&read, m, &u, a), "{m} {u} {a:?}");
    }
    assert!(!yes(&Rule::Read(None), "POST", lib, None));
    for path in ["checkout", "membership/checkout", "gift/x", "%63heckout"] {
        let url = format!("https://www.humblebundle.com/{path}");
        assert!(!yes(&Rule::User, "GET", &url, None), "{path}");
    }
}

#[test]
fn a_date_is_read_only_when_it_is_certain() {
    let on = |y, m, d| chrono::NaiveDate::from_ymd_opt(y, m, d);
    for (text, want) in [
        ("Expire le 31 janvier 2027 à 18:00", on(2027, 1, 31)),
        ("Expire le 1er août 2027", on(2027, 8, 1)),
        ("Expires February 3, 2027 at 10:00 AM", on(2027, 2, 3)),
        ("Expires 2027-02-03", on(2027, 2, 3)),
        ("Expire le 25/12/2027", on(2027, 12, 25)),
        ("Expire le 03/04/2027", None),
        ("Expire le 31 février 2027", None),
        ("Expire le 3 mars", None),
        ("Du 1 mars 2027 au 2 mars 2027", None),
        ("Expire bientôt", None),
    ] {
        assert_eq!(date(text), want, "{text}");
    }
}

#[test]
fn a_key_must_be_alone_and_match_its_platform() {
    let key = |p, keys: &[&str]| Key::of(p, keys.iter().map(|k| (*k).into()).collect()).is_some();
    assert!(key(Platform::Steam, &["AAAAA-BBBBB-CCCCC"]));
    assert!(key(
        Platform::Steam,
        &["AAAAA-BBBBB-CCCCC", "AAAAA-BBBBB-CCCCC"]
    ));
    assert!(key(Platform::BattleNet, &["AAAA-BBBB-CCCC-DDDD"]));
    for (p, keys) in [
        (
            Platform::Steam,
            &["AAAAA-BBBBB-CCCCC", "AAAAA-BBBBB-DDDDD"][..],
        ),
        (Platform::Steam, &["AAAA-BBBB-CCCC-DDDD"]),
        (Platform::Steam, &["aaaaa-BBBBB-CCCCC"]),
        (Platform::Gog, &["AAAAA-BBBBB-CCCCC"]),
        (Platform::Unknown, &["AAAAA-BBBBB-CCCCC"]),
        (Platform::Steam, &[]),
    ] {
        assert!(!key(p, keys), "{p:?} {keys:?}");
    }
}

#[test]
fn a_direct_link_leads_to_the_exact_activation_page() {
    let link = |p, urls: &[&str]| {
        direct_link(p, &urls.iter().map(|u| (*u).into()).collect::<Vec<_>>()).is_some()
    };
    let steam = "https://store.steampowered.com/account/registerkey?key=AAAAA";
    assert!(link(Platform::Steam, &[steam]));
    assert!(link(
        Platform::Gog,
        &["https://www.gog.com/en/redeem/AAAAA"]
    ));
    for (p, urls) in [
        // Page nue, comme dans le code public de Humble : rien de plus que la clé.
        (
            Platform::Steam,
            &["https://store.steampowered.com/account/registerkey"][..],
        ),
        (Platform::Gog, &[steam]),
        (Platform::Unknown, &[steam]),
        (
            Platform::Steam,
            &["http://store.steampowered.com/account/registerkey?key=A"],
        ),
        (
            Platform::Steam,
            &["https://store.steampowered.com.evil.test/account/registerkey?key=A"],
        ),
        (
            Platform::Steam,
            &["https://a@store.steampowered.com/account/registerkey?key=A"],
        ),
        (
            Platform::Steam,
            &["https://store.steampowered.com/account/registerkeys?key=A"],
        ),
        (
            Platform::Steam,
            &[
                steam,
                "https://store.steampowered.com/account/registerkey?key=B",
            ],
        ),
    ] {
        assert!(!link(p, urls), "{p:?} {urls:?}");
    }
}

#[test]
fn owned_is_said_only_for_one_exact_title() {
    let games = [
        (1, "Jeu Inventé™"),
        (2, "Autre Jeu"),
        (3, "Double"),
        (4, "double"),
    ];
    assert_eq!(owned("Jeu inventé", &games, &[1]), Some(true));
    assert_eq!(owned("Autre jeu", &games, &[1]), Some(false));
    assert_eq!(owned("Double", &games, &[3]), None);
    assert_eq!(owned("Jeu", &games, &[1]), None);
    assert_eq!(owned("™", &games, &[1]), None);
}
