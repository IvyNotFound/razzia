# Recorded responses

Recorded on 2026-12-27 around 18:33 UTC, without an account or cookies, then reduced to the useful fields.
No session data. The values kept were not modified. The Steam responses date from the same day, a little later.

| File | Source |
|---|---|
| `epic_feed.json` | Epic feed: a current game, an upcoming "Mystery Game" |
| `gog_page.json`, `gog_giveaway.json` | sections of the GOG home page, and the giveaway section |
| `steam_search.json` | `IStoreQueryService/Query`: *Train Simulator Classic* at -80% and three DLC to keep |
| `steam_items.json` | `IStoreBrowseService/GetItems`: DLC to keep, paid game, permanent free-to-play, unknown `appid` |
| `epic_products.json` | Epic's public catalog: from the slug to the identifiers and the cover |
| `details_epic_offer.json` | same catalog: sheet in French and in English |
| `details_gog_*.json` | `api.gog.com/v2/games`: *Memoria*, whose text is not translated |
| `details_steam_*.json` | *Train Simulator Classic*: `appdetails`, and `GetItems` for the player tags |
| `steam_parents.json` | `GetItems`: base games of the three DLC |
| `details_dlc_*.json` | `appdetails` of a DLC, *The Holiday Express* |
| `gamerpower.json` | games, DLC, beta, key, mobile and stale entry |

The sheets (`details_*`) date from December 28, 2026. Their descriptions are shortened, with no other
change.

The link from the DLC to their game (`related_items`) and `steam_parents.json` date from December 28, 2026.

No Steam game to keep, no free weekend and no ordinary Epic week were online that day. These cases are
built in `src/tests.rs` by modifying a real response.
