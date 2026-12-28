//! Étiquettes des boutiques → [`Genre`], d'après leurs identifiants, jamais leurs noms traduits.
//!
//! Une étiquette absente de ces tables est ignorée : public, ambiance, décor, mode de jeu ou point
//! de vue ne sont pas des genres. [`Genre::Other`] désigne un vrai genre sans valeur à lui (musique,
//! cartes, quiz…), et seulement quand le jeu n'en a pas d'autre.

use Genre::*;
use razzia_contracts::offer::Genre;

/// Part du poids de l'étiquette la plus votée sous laquelle une étiquette Steam ne compte plus.
/// *Train Simulator Classic* est « occasionnel » à 20 %, *Cyberpunk 2077* « FPS » à 68 %.
const MIN_WEIGHT_PERCENT: u64 = 40;

/// Triés, sans doublon.
fn collect(found: impl Iterator<Item = &'static [Genre]>) -> Vec<Genre> {
    let mut genres: Vec<Genre> = found.flatten().copied().collect();
    genres.sort_unstable();
    genres.dedup();
    if genres.len() > 1 {
        genres.retain(|g| *g != Other);
    }
    genres
}

/// Identifiants du groupe `genre` du catalogue.
pub(crate) fn epic<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<Genre> {
    collect(ids.map(|id| -> &'static [Genre] {
        match id {
            "1216" => &[Action],
            "1117" => &[Adventure],
            "1336" => &[Action, Adventure],
            // RPG, exploration de donjons.
            "1367" | "1265" => &[Rpg],
            // Stratégie, au tour par tour, en temps réel, MOBA, tower defense.
            "1115" | "1088" | "1120" | "1275" | "1170" => &[Strategy],
            "1146" => &[Strategy, Simulation],
            "1393" => &[Simulation],
            "1298" => &[Puzzle],
            "1151" => &[Platformer],
            "1210" => &[Shooter],
            "1212" => &[Racing],
            "1283" => &[Sports],
            "1218" => &[Horror],
            "1296" => &[Casual],
            "1395" => &[Narrative],
            "1344" => &[Fighting],
            // Jeu de groupe, cartes, quiz, musique, rythme.
            "1110" | "1181" | "1318" | "1129" | "1158" => &[Other],
            _ => &[],
        }
    }))
}

/// `tags` : trois étiquettes choisies par GOG. `properties` : votes, plus nombreux et moins sûrs.
pub(crate) fn gog<'a>(
    tags: impl Iterator<Item = &'a str>,
    properties: impl Iterator<Item = &'a str>,
) -> Vec<Genre> {
    // *Baldur's Gate 3* est voté « fighting » : seul le choix de GOG compte pour ce genre.
    let voted = properties.filter(|slug| *slug != "fighting");
    collect(tags.chain(voted).map(gog_slug))
}

fn gog_slug(slug: &str) -> &'static [Genre] {
    match slug {
        "action" | "hack-and-slash" => &[Action],
        "beat-em-up" => &[Action, Fighting],
        "adventure" | "pointandclick" | "point-and-click" => &[Adventure],
        "rpg" | "role-playing" | "jrpg" | "crpg" | "tactical-rpg" | "dungeon-crawler" => &[Rpg],
        "strategy" | "rts" | "grand-strategy" | "four-x" | "tower-defense" | "auto-battler" => {
            &[Strategy]
        }
        "city-builder" => &[Strategy, Simulation],
        "simulation" | "virtuallife" | "virtual-life" | "lifesim" | "farming" => &[Simulation],
        "puzzle" | "logic" | "hidden-object" | "match-three" | "escape-room" => &[Puzzle],
        "platformer" => &[Platformer],
        "puzzle-platformer" => &[Puzzle, Platformer],
        "metroidvania" => &[Action, Platformer],
        "shooter" | "fps" | "shoot-em-up" | "twin-stick-shooter" | "looter-shooter" => &[Shooter],
        "racing" | "rally" => &[Racing],
        "sports" | "teamsport" | "team-sport" | "soccer" | "football" => &[Sports],
        "horror" | "survival-horror" | "psychological-horror" => &[Horror],
        "casual" => &[Casual],
        "narrative"
        | "story-rich"
        | "visual-novel"
        | "choose-your-own-adventure"
        | "walking-simulator" => &[Narrative],
        "fighting" => &[Fighting],
        "card-game" | "board-game" | "chess" | "pinball" | "rhythm" | "party-game" | "typing" => {
            &[Other]
        }
        _ => &[],
    }
}

/// `genres` : choisis par l'éditeur, sans horreur, réflexion ni tir. `tags` : votes des joueurs,
/// avec leur poids, qui les complètent.
pub(crate) fn steam<'a>(genres: impl Iterator<Item = &'a str>, tags: &[(u64, u64)]) -> Vec<Genre> {
    let top = tags.iter().map(|(_, weight)| *weight).max().unwrap_or(0);
    let voted = tags
        .iter()
        .filter(|(_, weight)| weight.saturating_mul(100) >= top.saturating_mul(MIN_WEIGHT_PERCENT))
        .map(|(id, _)| steam_tag(*id));
    let chosen = genres.map(|id| -> &'static [Genre] {
        match id {
            "1" => &[Action],
            "2" => &[Strategy],
            "3" => &[Rpg],
            "4" => &[Casual],
            "9" => &[Racing],
            "18" => &[Sports],
            "25" => &[Adventure],
            "28" => &[Simulation],
            _ => &[],
        }
    });
    collect(chosen.chain(voted))
}

fn steam_tag(id: u64) -> &'static [Genre] {
    match id {
        // Action, hack and slash, action roguelike, musou.
        19 | 1646 | 42804 | 323_922 => &[Action],
        // Aventure, point & click.
        21 | 1698 => &[Adventure],
        4106 => &[Action, Adventure],
        // RPG, donjons, J-RPG, C-RPG, tactique, stratégique, en équipe, MMORPG.
        122 | 1720 | 4434 | 4474 | 21725 | 17305 | 10695 | 1754 => &[Rpg],
        4231 => &[Action, Rpg],
        // Stratégie, 4X, RTS, tour par tour, tactique, grande stratégie, wargame, MOBA, tower
        // defense, auto battler.
        9 | 1670 | 1676 | 1741 | 14139 | 3813 | 4364 | 4684 | 1718 | 1645 | 1_084_988 => {
            &[Strategy]
        }
        // City builder, simulation de colonie.
        4328 | 220_585 => &[Strategy, Simulation],
        // Simulation, vie, ferme, métier, espace, automobile, gestion.
        599 | 10235 | 87918 | 35079 | 16598 | 1_100_687 | 12472 => &[Simulation],
        // Réflexion, logique, objets cachés, match 3, sokoban, escape game.
        1664 | 6129 | 1738 | 1665 | 1730 | 769_306 => &[Puzzle],
        // Plateforme, de précision, 2D, 3D.
        1625 | 3877 | 5379 | 5395 => &[Platformer],
        5537 => &[Puzzle, Platformer],
        1628 => &[Action, Platformer],
        // Tir : général, FPS, TPS, shoot 'em up, vu de dessus, twin stick, arène, héros, pillage,
        // rail, « boomer », extraction, bullet hell.
        1774 | 1663 | 3814 | 4255 | 4637 | 4758 | 5547 | 620_519 | 353_880 | 3954 | 56690
        | 1_023_537 | 1_199_779 | 4885 => &[Shooter],
        // Course, course de combat.
        699 | 4102 => &[Racing],
        // Sport, football, football américain, basket, baseball, tennis, golf, hockey, skateboard.
        701 | 1_254_546 | 1_254_552 | 1746 | 5727 | 5914 | 7038 | 324_176 | 1753 => &[Sports],
        // Horreur, survival horror, horreur psychologique.
        1667 | 3978 | 1721 => &[Horror],
        597 => &[Casual],
        // Histoire riche, récit, roman visuel, fiction interactive, livre-jeu, walking simulator.
        1742 | 7702 | 3799 | 11014 | 4486 | 5900 => &[Narrative],
        // Combat, en 2D, en 3D.
        1743 | 4736 | 6506 => &[Fighting],
        4158 => &[Action, Fighting],
        // Cartes, plateau, rythme, quiz, jeu de groupe, flipper, échecs, dactylographie.
        1666 | 1770 | 1752 | 10437 | 7178 | 6621 | 4184 | 1674 => &[Other],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Étiquettes relevées le 28 décembre 2026.
    #[test]
    fn epic_tags_of_real_games() {
        let of = |ids: &[&str]| epic(ids.iter().copied());
        // Monument Valley 3, avec ses étiquettes hors genre.
        let monument = ["1296", "1298", "19847", "1370", "24570", "9547", "1117"];
        assert_eq!(of(&monument), [Adventure, Puzzle, Casual]);
        // « Indépendant », « Première personne », « Monde ouvert ».
        assert_eq!(of(&["1263", "1294", "1307"]), []);
        assert_eq!(of(&["1129", "1263"]), [Other]);
        assert_eq!(of(&["1129", "1296"]), [Casual]);
        assert_eq!(of(&["1336", "1216"]), [Action, Adventure]);
        assert_eq!(of(&["999999"]), []);
    }

    #[test]
    fn gog_tags_of_real_games() {
        let of = |tags: &[&str], properties: &[&str]| {
            gog(tags.iter().copied(), properties.iter().copied())
        };
        let unreal = [
            "atmospheric",
            "sci-fi",
            "first-person",
            "multiplayer",
            "fps",
        ];
        assert_eq!(of(&["shooter", "fpp", "scifi"], &unreal), [Shooter]);
        let baldur = ["fantasy", "story-rich", "tactical-rpg", "fighting", "cats"];
        assert_eq!(
            of(&["rpg", "turnbased", "fantasy"], &baldur),
            [Rpg, Narrative]
        );
        assert_eq!(of(&["fighting"], &[]), [Fighting]);
        let stronghold = ["strategy", "sandbox", "medieval", "city-builder", "rts"];
        assert_eq!(
            of(&["strategy", "historical", "building"], &stronghold),
            [Strategy, Simulation]
        );
        let game_140 = ["puzzle", "casual", "puzzle-platformer", "rhythm"];
        assert_eq!(
            of(&["action", "arcade", "platformer"], &game_140),
            [Action, Puzzle, Platformer, Casual]
        );
    }

    #[test]
    fn steam_tags_of_real_games() {
        let of = |genres: &[&str], tags: &[(u64, u64)]| steam(genres.iter().copied(), tags);
        let train = [(599, 2306), (1616, 1897), (4182, 784), (597, 469)];
        assert_eq!(of(&["28"], &train), [Simulation]);
        let cyberpunk = [
            (4115, 872),
            (1695, 827),
            (6650, 733),
            (4182, 669),
            (122, 669),
            (1742, 633),
            (1663, 595),
        ];
        assert_eq!(of(&["3"], &cyberpunk), [Rpg, Shooter, Narrative]);
        let portal = [(1625, 587), (1664, 586), (3839, 560), (5537, 549)];
        assert_eq!(
            of(&["1", "25"], &portal),
            [Action, Adventure, Puzzle, Platformer]
        );
        let evil = [(1667, 1092), (3978, 857), (3839, 726)];
        assert_eq!(of(&["1", "25"], &evil), [Action, Adventure, Horror]);
        let tekken = [(1743, 1259), (6506, 933), (3859, 850), (19, 810)];
        assert_eq!(of(&["1"], &tekken), [Action, Fighting]);
        // « Indépendant », « Free-to-play », « Accès anticipé ».
        assert_eq!(of(&["23", "37", "70"], &[]), []);
    }
}
