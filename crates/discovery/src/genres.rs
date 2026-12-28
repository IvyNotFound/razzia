//! Store tags → [`Genre`], from their identifiers, never their translated names.
//!
//! A tag missing from these tables is ignored: audience, mood, setting, game mode or point of view
//! are not genres. [`Genre::Other`] is a real genre without a value of its own (music, cards,
//! quiz…), and only when the game has no other.

use Genre::*;
use razzia_contracts::offer::Genre;

/// Share of the top-voted tag's weight below which a Steam tag no longer counts.
/// *Train Simulator Classic* is "casual" at 20%, *Cyberpunk 2077* "FPS" at 68%.
const MIN_WEIGHT_PERCENT: u64 = 40;

/// Sorted, without duplicates.
fn collect(found: impl Iterator<Item = &'static [Genre]>) -> Vec<Genre> {
    let mut genres: Vec<Genre> = found.flatten().copied().collect();
    genres.sort_unstable();
    genres.dedup();
    if genres.len() > 1 {
        genres.retain(|g| *g != Other);
    }
    genres
}

/// Identifiers of the catalog's `genre` group.
pub(crate) fn epic<'a>(ids: impl Iterator<Item = &'a str>) -> Vec<Genre> {
    collect(ids.map(|id| -> &'static [Genre] {
        match id {
            "1216" => &[Action],
            "1117" => &[Adventure],
            "1336" => &[Action, Adventure],
            // RPG, dungeon crawler.
            "1367" | "1265" => &[Rpg],
            // Strategy, turn-based, real-time, MOBA, tower defense.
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
            // Party, cards, trivia, music, rhythm.
            "1110" | "1181" | "1318" | "1129" | "1158" => &[Other],
            _ => &[],
        }
    }))
}

/// `tags`: three tags chosen by GOG. `properties`: votes, more numerous and less reliable.
pub(crate) fn gog<'a>(
    tags: impl Iterator<Item = &'a str>,
    properties: impl Iterator<Item = &'a str>,
) -> Vec<Genre> {
    // *Baldur's Gate 3* is voted "fighting": only GOG's own choice counts for this genre.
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

/// `genres`: chosen by the publisher, without horror, puzzle or shooter. `tags`: player votes, with
/// their weight, which complete them.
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
        // Adventure, point & click.
        21 | 1698 => &[Adventure],
        4106 => &[Action, Adventure],
        // RPG, dungeon crawler, JRPG, CRPG, tactical, strategy, party-based, MMORPG.
        122 | 1720 | 4434 | 4474 | 21725 | 17305 | 10695 | 1754 => &[Rpg],
        4231 => &[Action, Rpg],
        // Strategy, 4X, RTS, turn-based, tactical, grand strategy, wargame, MOBA, tower defense,
        // auto battler.
        9 | 1670 | 1676 | 1741 | 14139 | 3813 | 4364 | 4684 | 1718 | 1645 | 1_084_988 => {
            &[Strategy]
        }
        // City builder, colony sim.
        4328 | 220_585 => &[Strategy, Simulation],
        // Simulation, life, farming, job, space, automobile, management.
        599 | 10235 | 87918 | 35079 | 16598 | 1_100_687 | 12472 => &[Simulation],
        // Puzzle, logic, hidden object, match 3, sokoban, escape room.
        1664 | 6129 | 1738 | 1665 | 1730 | 769_306 => &[Puzzle],
        // Platformer, precision, 2D, 3D.
        1625 | 3877 | 5379 | 5395 => &[Platformer],
        5537 => &[Puzzle, Platformer],
        1628 => &[Action, Platformer],
        // Shooter: general, FPS, TPS, shoot 'em up, top-down, twin stick, arena, hero, looter,
        // on-rails, "boomer", extraction, bullet hell.
        1774 | 1663 | 3814 | 4255 | 4637 | 4758 | 5547 | 620_519 | 353_880 | 3954 | 56690
        | 1_023_537 | 1_199_779 | 4885 => &[Shooter],
        // Racing, combat racing.
        699 | 4102 => &[Racing],
        // Sports, soccer, American football, basketball, baseball, tennis, golf, hockey,
        // skateboarding.
        701 | 1_254_546 | 1_254_552 | 1746 | 5727 | 5914 | 7038 | 324_176 | 1753 => &[Sports],
        // Horror, survival horror, psychological horror.
        1667 | 3978 | 1721 => &[Horror],
        597 => &[Casual],
        // Story rich, narration, visual novel, interactive fiction, gamebook, walking simulator.
        1742 | 7702 | 3799 | 11014 | 4486 | 5900 => &[Narrative],
        // Fighting, 2D, 3D.
        1743 | 4736 | 6506 => &[Fighting],
        4158 => &[Action, Fighting],
        // Cards, board, rhythm, trivia, party, pinball, chess, typing.
        1666 | 1770 | 1752 | 10437 | 7178 | 6621 | 4184 | 1674 => &[Other],
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Tags recorded on December 28, 2026.
    #[test]
    fn epic_tags_of_real_games() {
        let of = |ids: &[&str]| epic(ids.iter().copied());
        // Monument Valley 3, with its non-genre tags.
        let monument = ["1296", "1298", "19847", "1370", "24570", "9547", "1117"];
        assert_eq!(of(&monument), [Adventure, Puzzle, Casual]);
        // "Indie", "First Person", "Open World".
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
        // "Indie", "Free To Play", "Early Access".
        assert_eq!(of(&["23", "37", "70"], &[]), []);
    }
}
