//! Description de boutique → texte brut. Rien n'est interprété : une balise devient un saut de
//! ligne ou disparaît, un lien ne garde que son libellé.

use crate::normalize::is_visible;

const MAX_TEXT: usize = 4000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Markup {
    /// GOG et Steam : les retours à la ligne ne comptent pas.
    Html,
    /// Epic : Markdown, commentaires HTML compris. Les retours à la ligne comptent.
    Markdown,
}

/// Paragraphes séparés par une ligne vide, listes en « • ». `None` s'il ne reste rien à lire.
pub(crate) fn plain(raw: &str, markup: Markup) -> Option<String> {
    let mut text = strip(raw, markup);
    if markup == Markup::Markdown {
        text = text
            .lines()
            .map(markdown_line)
            .collect::<Vec<_>>()
            .join("\n");
    }
    let mut out = String::new();
    let mut gap = 0;
    for line in text.lines() {
        let line = without_links(line);
        if line.is_empty() || line == "•" {
            gap = 2;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if gap == 2 { "\n\n" } else { "\n" });
        }
        gap = 0;
        out.push_str(&line);
    }
    (!out.is_empty()).then(|| shorten(out))
}

/// Texte en cours d'écriture. Les sauts attendent le mot suivant : jamais deux lignes vides.
#[derive(Default)]
struct Writer {
    out: String,
    breaks: usize,
    space: bool,
    bullet: bool,
}

impl Writer {
    fn push(&mut self, c: char) {
        if c.is_whitespace() {
            self.space = true;
            return;
        }
        if !is_visible(c) {
            return;
        }
        if !self.out.is_empty() && self.breaks > 0 {
            self.out.push_str(&"\n\n"[..self.breaks.min(2)]);
        } else if self.space && !self.out.is_empty() {
            self.out.push(' ');
        }
        if std::mem::take(&mut self.bullet) {
            self.out.push_str("• ");
        }
        self.breaks = 0;
        self.space = false;
        self.out.push(c);
    }

    fn line(&mut self) {
        // `<li><p>` : la puce reste devant son texte.
        if !self.bullet {
            self.breaks += 1;
        }
    }

    fn paragraph(&mut self) {
        if !self.bullet {
            self.breaks = 2;
        }
    }

    fn item(&mut self) {
        self.breaks = self.breaks.max(1);
        self.bullet = true;
    }
}

fn strip(raw: &str, markup: Markup) -> String {
    let mut w = Writer::default();
    let mut rest = raw;
    while let Some(c) = rest.chars().next() {
        if c == '<' {
            if let Some(comment) = rest.strip_prefix("<!--") {
                rest = comment.find("-->").map_or("", |end| &comment[end + 3..]);
                continue;
            }
            if let Some((tag, after)) = tag(rest) {
                rest = apply(&mut w, tag, after);
                continue;
            }
        }
        if c == '&'
            && let Some((decoded, after)) = entity(rest)
        {
            w.push(decoded);
            rest = after;
            continue;
        }
        if c == '\n' && markup == Markup::Markdown {
            w.line();
        } else {
            w.push(c);
        }
        rest = &rest[c.len_utf8()..];
    }
    w.out
}

/// Contenu de la balise et suite du texte. `None` : un simple « < », comme dans « <3 ».
fn tag(text: &str) -> Option<(&str, &str)> {
    let inner = &text[1..];
    let first = inner.trim_start_matches('/').chars().next()?;
    if !first.is_ascii_alphabetic() && first != '!' && first != '?' {
        return None;
    }
    let mut quote = None;
    let quoted_end = inner.char_indices().find_map(|(i, c)| {
        match (quote, c) {
            (None, '>') => return Some(i),
            (None, '"' | '\'') => quote = Some(c),
            (Some(q), c) if q == c => quote = None,
            _ => {}
        }
        None
    });
    // Guillemet jamais fermé, ou balise tronquée : rien ne doit ressortir comme du texte.
    let end = quoted_end.or_else(|| inner.find('>'));
    Some(match end {
        Some(end) => (&inner[..end], &inner[end + 1..]),
        None => (inner, ""),
    })
}

/// Applique une balise et rend la suite du texte.
fn apply<'a>(w: &mut Writer, tag: &str, after: &'a str) -> &'a str {
    let closing = tag.starts_with('/');
    let name: String = tag
        .trim_start_matches('/')
        .chars()
        .take_while(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase();
    match name.as_str() {
        "script" | "style" | "video" | "audio" | "iframe" | "noscript" | "template" | "svg"
        | "object" | "title"
            if !closing =>
        {
            let end = format!("</{name}");
            return after
                .to_ascii_lowercase()
                .find(&end)
                .map_or("", |start| &after[start..]);
        }
        "br" => w.line(),
        "li" if closing => w.bullet = false,
        "li" => w.item(),
        "p" | "div" | "h1" | "h2" | "h3" | "h4" | "h5" | "h6" | "ul" | "ol" | "hr" | "table"
        | "section" | "article" | "header" | "footer" | "blockquote" | "pre" | "figure" | "dl" => {
            w.paragraph();
        }
        "tr" | "dt" | "dd" if !closing => w.breaks = w.breaks.max(1),
        "td" | "th" | "img" => w.space = true,
        _ => {}
    }
    after
}

fn entity(text: &str) -> Option<(char, &str)> {
    let end = text.bytes().take(12).position(|b| b == b';')?;
    let (name, after) = (&text[1..end], &text[end + 1..]);
    let decoded = if let Some(number) = name.strip_prefix('#') {
        let code = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16),
            None => number.parse(),
        };
        char::from_u32(code.ok()?)?
    } else {
        match name {
            "amp" => '&',
            "lt" => '<',
            "gt" => '>',
            "quot" => '"',
            "apos" => '\'',
            "nbsp" => ' ',
            "hellip" => '…',
            "ndash" => '–',
            "mdash" => '—',
            "lsquo" => '‘',
            "rsquo" => '’',
            "ldquo" => '“',
            "rdquo" => '”',
            "laquo" => '«',
            "raquo" => '»',
            "bull" => '•',
            "middot" => '·',
            "trade" => '™',
            "reg" => '®',
            "copy" => '©',
            "deg" => '°',
            "times" => '×',
            "eacute" => 'é',
            "egrave" => 'è',
            "ecirc" => 'ê',
            "agrave" => 'à',
            "ccedil" => 'ç',
            _ => return None,
        }
    };
    Some((decoded, after))
}

fn markdown_line(line: &str) -> String {
    let line = line.trim();
    if line.len() >= 3 && line.chars().all(|c| matches!(c, '-' | '*' | '_' | '=')) {
        return String::new();
    }
    let (bullet, body) = match ["- ", "* ", "+ ", "• "]
        .iter()
        .find_map(|m| line.strip_prefix(m))
    {
        Some(item) => ("• ", item),
        None => ("", line),
    };
    let heading = body.trim_start_matches('#');
    let body = if heading.starts_with(' ') {
        heading
    } else {
        body
    };
    let body = labels(body).replace("**", "").replace("__", "");
    // Italique : les astérisques vont par deux. Seul, il annonce une note.
    let body = if body.matches('*').count().is_multiple_of(2) {
        body.replace('*', "")
    } else {
        body
    };
    format!("{bullet}{}", body.trim())
}

/// `[libellé](adresse)` → `libellé`, `![image](adresse)` → rien.
fn labels(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(open) = rest.find('[') {
        let link = rest[open..].split_once("](").and_then(|(label, target)| {
            let label = &label[1..];
            let (_, after) = target.split_once(')')?;
            (!label.contains(['[', ']'])).then_some((label, after))
        });
        let Some((label, after)) = link else {
            out.push_str(&rest[..=open]);
            rest = &rest[open + 1..];
            continue;
        };
        match rest[..open].strip_suffix('!') {
            Some(before) => out.push_str(before),
            None => {
                out.push_str(&rest[..open]);
                out.push_str(label);
            }
        }
        rest = after;
    }
    out + rest
}

/// Retire adresses web et e-mails, même collés à une ponctuation.
fn without_links(line: &str) -> String {
    let words: Vec<&str> = line.split_whitespace().filter(|w| !is_link(w)).collect();
    words.join(" ")
}

fn is_link(word: &str) -> bool {
    let word = word
        .trim_matches(|c: char| !c.is_alphanumeric())
        .to_lowercase();
    if word.contains("://") || word.contains("www.") {
        return true;
    }
    let host = word.split(['/', '?', '#', ':']).next().unwrap_or_default();
    let (user, host) = host.split_once('@').unwrap_or(("", host));
    let Some((name, end)) = host.rsplit_once('.') else {
        return false;
    };
    let known = [
        "com", "net", "org", "gg", "io", "tv", "fr", "de", "eu", "me", "ly", "be", "app", "dev",
        "info", "games", "co", "uk", "ru", "pl", "cn", "jp",
    ];
    !name.is_empty()
        && (!user.is_empty() || known.contains(&end))
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'.')
}

/// Coupe après une phrase ou une ligne, sinon après un mot.
fn shorten(text: String) -> String {
    let Some((limit, _)) = text.char_indices().nth(MAX_TEXT) else {
        return text;
    };
    let kept = &text[..limit];
    let sentence = [". ", "! ", "? ", "\n", "。"]
        .iter()
        .filter_map(|end| kept.rfind(end).map(|i| i + end.trim_end().len()))
        .max()
        .filter(|end| *end > limit / 2);
    let end = sentence.or_else(|| kept.rfind(' ')).unwrap_or(limit);
    format!("{}\n\n…", kept[..end].trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(raw: &str) -> String {
        plain(raw, Markup::Html).unwrap_or_default()
    }

    fn markdown(raw: &str) -> String {
        plain(raw, Markup::Markdown).unwrap_or_default()
    }

    #[test]
    fn html_keeps_paragraphs_and_lists() {
        assert_eq!(
            html(
                "<h2 class=\"x\">Titre</h2><p>Un\n deux<br>trois</p>\n<br><br>\n<b>Fin</b>&nbsp;!"
            ),
            "Titre\n\nUn deux\ntrois\n\nFin !"
        );
        assert_eq!(
            html("Avant<ul><li>un</li>\n<li><p>deux</p></li><li></li></ul>Après"),
            "Avant\n\n• un\n• deux\n\nAprès"
        );
    }

    #[test]
    fn no_markup_survives() {
        assert_eq!(html("a<script>alert('<b>')</script>b"), "ab");
        assert_eq!(
            html("a<video poster=\"x>y\"><source src='z'></video>b"),
            "ab"
        );
        assert_eq!(html("a<img alt=\"1 > 0\" src=x>b"), "a b");
        assert_eq!(html("a<!-- <p>caché</p> -->b"), "ab");
        assert_eq!(html("a<SCRIPT>jamais fermé"), "a");
        assert_eq!(html("a<a href=\"jamais fermé"), "a");
        assert_eq!(html("a<a href=\"cassé>b</a>c"), "abc");
        assert_eq!(
            html("j'<3 & 1 < 2 &inconnu; &#233;&#xe9;"),
            "j'<3 & 1 < 2 &inconnu; éé"
        );
        assert_eq!(html("a\u{202e}b&#8238;c&#0;"), "abc");
        assert_eq!(plain("<p> </p><img src=x>", Markup::Html), None);
    }

    #[test]
    fn markdown_loses_its_marks() {
        assert_eq!(
            markdown(
                "<!--textBlock-->\n<!--title-->\n# Titre\n<!--text-->\nUn **gras** et *penché*.\nSuite\n\n- un\n* deux\n![i](https://x.test/i.png)\n---\n\\* note"
            ),
            "Titre\n\nUn gras et penché.\nSuite\n\n• un\n• deux\n\n\\* note"
        );
        assert_eq!(
            markdown("[le site](https://x.test) [1] ici"),
            "le site [1] ici"
        );
        assert_eq!(markdown("#1 des ventes"), "#1 des ventes");
    }

    #[test]
    fn addresses_are_removed() {
        for link in [
            "https://x.test/a",
            "(http://x.test)",
            "www.exemple.com",
            "discord.gg/abc",
            "exemple.com,",
            "moi@exemple.test",
            "javascript://x",
        ] {
            assert_eq!(html(&format!("Voir {link} ici")), "Voir ici", "{link}");
        }
        for text in [
            "S.T.A.L.K.E.R.",
            "3.5",
            "fin.Début",
            "24/7",
            "e.g.",
            "@home",
        ] {
            assert_eq!(html(text), text);
        }
    }

    #[test]
    fn long_texts_stop_after_a_sentence() {
        let text = html(&"Une phrase é. ".repeat(1000));
        assert!(text.chars().count() <= MAX_TEXT + 3);
        assert!(text.ends_with("é.\n\n…"));
        assert_eq!(html(&"x".repeat(5000)).chars().count(), MAX_TEXT + 3);
    }
}
