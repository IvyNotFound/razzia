# Sources: what the real stores answered

Observations made on 2026-12-27 and 2026-12-28, from France. Each section says whether an account was
connected. Store texts are quoted as displayed, with their meaning in English.

## Epic Games

Without an account, 2026-12-27 around 18:06 UTC.

| Endpoint | Result |
|---|---|
| `store-site-backend-static.ak.epicgames.com/freeGamesPromotions?locale=fr&country=FR&allowCountries=FR` | 200, JSON |
| `store.epicgames.com/...` (product page, `/free-games`) over plain HTTP | 403, Cloudflare challenge |
| `store.epicgames.com/graphql` over plain HTTP | 403 on 2026-12-27; on 2026-12-28, `GET ?query=…&variables=…` answers without cookies |

- Current offer: *Monument Valley 3*, from 12/27 16:00 to 12/28 16:00 UTC. Next: "Mystery Game 13".
- **The feed price proves nothing.** During the holidays the offer is a generic slot: `offerType: OTHERS`, `originalPrice: 0`, `isCodeRedemptionOnly: true`. The real game is linked only by `productSlug`.
- `discountPercentage: 0` means "free" (0% of the price left to pay), not "no discount".
- A "Mystery Game" has `productSlug: "[]"`.
- The feed does not list every game at -100%: three others were checked on their product page. GamerPower points them out, and the store must confirm.

### Public catalog (2026-12-28)

- `StorePageMapping.mapping(pageSlug)` gives `sandboxId` and `offerId` from the slug. `Catalog.catalogOffer` then gives texts, studio, publisher, genres (`groupName: genre`), screenshots (`featuredMedia`) and date (`pcReleaseDate`).
- Unknown slug: `mapping: null`. Unknown offer: status 200 with `errors[].status: 404`. Introspection is refused.
- `store-content.ak.epicgames.com/api/fr/content/products/<slug>`: 404.

## GOG

Without an account, 2026-12-27.

| Endpoint | Result |
|---|---|
| `www.gog.com/giveaway/api/get` | **404 while a giveaway is active: do not use** |
| `sections.gog.com/v1/pages/2f?countryCode=FR&locale=en-US&currencyCode=EUR` | 200, contains the identifier of the `GIVEAWAY_SECTION` section |
| `sections.gog.com/v1/pages/2f/sections/<sectionId>?...` | 200, product and `endDate` |
| `www.gog.com/giveaway/status` | 401 without a session |
| `www.gog.com/userData.json` | 200, says whether the session is connected |

- Current giveaway: *Memoria*, `endDate` 2026-12-28T16:00:59+02:00.
- According to the page's public script, the claim is a `POST www.gog.com/giveaway/claim` authenticated by a `Bearer` token. Never called directly: the button is used instead.
- **The displayed price stays paid during the giveaway** (€1.99). The cart would therefore charge for the game; only the "giveaway" path is free. No total at 0 can be read.

## Steam

Without an account. The JSON store services are the ones in use; they have no known official documentation.

- `api.steampowered.com/IStoreQueryService/Query/v1` lists free promotions (`only_free_items`, `min_discount_percent: 1`). An unknown filter is ignored without an error: beyond 100 results, the source is declared failed.
- `api.steampowered.com/IStoreBrowseService/GetItems/v1` confirms: `is_free_to_keep`, `free_to_keep_ends` (UTC), `packageid`, final and original prices.
- `type: 0` is a game, `4` a DLC. `is_free` and `is_free_temporarily` are misleading: both true for a game sold at €5.99.
- `store.steampowered.com/dynamicstore/userdata/`: 200, empty lists without a session.
- On 2026-12-27, no **game** to keep: three DLC at -100%.
- Not observed yet: a real game to keep, or a free weekend.

Seen on the older endpoints, all answering 200:

- `search/results/?maxprice=free&specials=1&infinite=1&cc=FR` (replaced by `Query`) gave 4 results, including *Train Simulator Classic* (€5.99) by mistake.
- `api/appdetails?appids=<id>&cc=FR` (still used for the details of a game): `price_overview.final` keeps the full price (699) despite `discount_percent: 100`. Its `fullgame` field gives the base game of a DLC.
- `api/packagedetails?packageids=<id>`: a gift to keep has a package with `is_free_license: true` at 0 cents, named "Limited Free Promotional Package".

## GamerPower

`www.gamerpower.com/api/giveaways?platform=epic-games-store|gog|steam`: 200, JSON. The app uses `api/filter`, which takes several stores at once and answers 201 when it has nothing. It mixes games, DLC, betas and keys, with stale entries. Usable only as a signal. An active link to GamerPower.com is mandatory.

## Projects studied and licenses

| Project | License | Use |
|---|---|---|
| `vogler/free-games-claimer` | AGPL-3.0 | read only, no code reused |
| `P-Adamiec/free-games-claimer-remaster` | AGPL-3.0 | read only, no code reused |
| `Citrinate/FreePackages` | Apache-2.0 | read only |

SteamDB is not used: its FAQ forbids scraping.

## Terms of use

- **Steam**: section 4.C of the subscriber agreement forbids scripts, bots and macros to interact with Steam.
- **Epic and GOG**: not checked, the pages refuse automated reading (403). To be read by hand.

## WebView2 prototype, accounts connected (2026-12-27)

The author signed in through the prototype's windows. Everything was read again after restarting the application, window hidden, **without any claim click**.

| | GOG | Steam | Epic |
|---|---|---|---|
| Sign-in inside WebView2 | yes | yes | yes, hCaptcha present on the page but not blocking |
| Session kept after restarting the application | yes | yes | yes |
| Ownership read from | `/user/data/games` | `dynamicstore/userdata` | button of the product page |
| Last button reached | "Add to library" | « Ajouter au compte » (add to account) | « Ajouter à la bibliothèque » (add to library) |
| Total at 0 readable | no | yes (`0,--€`) | yes (`0,00 €`) |
| Application command called from the page | refused | refused | refused |

Not tested: session after a PC restart, sign-in through Google, real lifetime of the sessions.

## Epic: from the product page to the library

### Product page and order

- The sign-in state is exposed by `<egs-navigation isloggedin>`.
- The product page shows `-100 %`, the old price struck through, « Gratuit » (free) and the end date. This tells a giveaway from a permanently free game.
- `offerId` and `sandboxId` can be read in the rendering data of the « Obtenir » (get) button.
- An owned game shows a disabled button, « Dans la bibliothèque » (in library).
- `store.epicgames.com/purchase?offers=1-<sandboxId>-<offerId>` opens the order directly, with the total and the final button.
- Under the final button, a legal notice says that the user states they are over 18, with a link to the EULA. 204 characters, FNV-1a fingerprint `4546f6e370190edc`, identical on two offers. The author agrees that razzia confirms it for them.
- The title is translated on the order (« Messager des morts »), while the product page and GamerPower give the English title.
- hCaptcha is loaded on the order page. A challenge screen is present but invisible (`visibility: hidden`). It contains the user's IP address: never log the text of this page.

### First real claim: *The Seven Enchantments* (2026-12-27)

Done with the author's agreement, in a single click, after the six checks of the prototype.

| Question | Answer |
|---|---|
| Does a captcha appear on the final click? | Not on this run. Users of existing projects report some, so it stays possible |
| What happens after the click? | Epic shows « Informations sur le droit de rétractation » (information on the right of withdrawal), with « J'accepte » (I accept) and « Annuler » (cancel). The author accepted it themselves this time |
| Is the game owned? | Yes, the product page shows « Dans la bibliothèque » |

- The author chose to automate « J'accepte ». Only the text recognized by `proof::is_epic_withdrawal_waiver` is accepted, after a total checked at 0. Any other text: `action_required` / `accept_terms`.
- The order page contains this text **before** the click, under the keys `eu.waiver.title` and `eu.waiver.content`. The connector therefore checks it before clicking, then checks that the window displayed is that one. Remove the « En savoir plus » (learn more) link before comparing.
- The fingerprint is that of the French version: open Epic in `/fr/`.

### First automatic claim by the application: *Bunnyhop* (2026-12-28)

Trial build limited to this offer, author present. Total `0,00 €` checked, single click, waiver recognized (2 buttons, 1 title, 4 lines) and accepted, ownership read again 9 s after the end of the attempt. No captcha. The four other offers stayed in simulation.

## GOG: from the banner to the library

### Proof that it is free, without a total

Before the claim, all these conditions must be true, otherwise give up:

1. the sections API announces a single giveaway, not expired;
2. the banner of the page names the same game (same `slug`, same title) and offers "Add to library";
3. the banner contains no link to the cart or to payment, and the application blocks those pages.

After the claim: the identifier is in `/user/data/games`, and the order has `total.isZero` true in `/account/settings/orders/data`.

### Marketing

- The "Add to library" button is visible without signing in. The text next to it counts as consent to receive marketing from GOG, including through its partners; it can be withdrawn afterwards in "Privacy & settings".
- The subscriptions are readable checkboxes in `/account/settings/subscriptions`. Each has a stable identifier, visible in the change attribute of its box: `changeSubscriptionChannel('<uuid>')`. Saving is immediate, without a button. Partners: `5353f0f4-3c06-11ee-b0fc-fa163ec9fc5f`. Promotions: `6c689b94-18f1-11ea-9c45-00163e4e09cc`.
- Before and after the claim: compare all the boxes, and restore only those the claim changed. On failure: "action required".

### First real claim: *Memoria* (2026-12-27)

Done with the author's agreement, in a single click, after the eight checks of the prototype.

| Question | Answer |
|---|---|
| Does the giveaway create an order? | Yes, `status: purchase`, `total.isZero: true`, `0.00 EUR`, visible at once |
| When does the game appear in `/user/data/games`? | About a minute after the order: read several times before concluding |
| Which subscriptions does the claim turn on? | Exactly two: "Trusted Partners" and "Promotions and hot deals" |
| Can they be withdrawn automatically? | Yes, by unchecking the boxes; original state confirmed by reading it again in a new instance |

- **The answer to the click was lost**: the prototype waited 20 s at most, less than the probe. Yet the click had happened. The connector must return right after the click and let `owns` conclude.

## Steam: from the product page to the library

### Product page

- The page of a content at -100% shows "Free to keep when you get it before…", a final price of `0,--€` and a form `POST freelicense/addfreelicense/` containing the `subid`. The total at 0 can therefore be read before the claim.
- The free box is `form[name=add_to_cart_<subid>]`. The boxes next to it are paid (« Acheter avec les DLC requis », buy with the required DLC).
- **Trap**: the button calls `addToCart(<subid>)`. If this form is missing or not free, the same function adds to the cart through `IAccountCartService`, without going through `/cart`. The connector requires the form by its name and blocks this service.

### First automatic claim by the application: *The Holiday Express* (2026-12-28)

DLC `222621`, package `1998885`. Trial build limited to this offer, author present. A single click, claim notification about 6 s later. Before that, the simulation with the real account had stopped at the same point on the three free DLC.

| Question | Answer |
|---|---|
| Does signing in work in razzia's window? | Yes, without unblocking anything under `checkout.steampowered.com` |
| Does the page of a connected account differ from the public one? | Not for the box: one free form, two amounts, one button, no field |
| Does an age page or a captcha appear? | Not on this run. A single run guarantees nothing for the future |
| What happens on the click? | The product page is left. The text of the answer was not recorded |

- The page shows a notice, « nécessite le jeu de base » (requires the base game). The author did not own it: the claim went through anyway.
- Afterwards, *Train Simulator Classic* also appeared in the library, without a license in the author's name.
- Ownership: `dynamicstore/userdata`, through `rgOwnedApps` or `rgOwnedPackages`. Which of the two answered was not logged.

### A real refusal (2026-12-28)

- Seen by the author on `5557680` (package `1999404`): breadcrumb « Accueil > Oups ! » (home > oops), title « Oups ! », « Une erreur est survenue lors du traitement de votre requête » (an error occurred while processing your request), then « Un problème est survenu lors de l'ajout de ce produit à votre compte Steam. » (there was a problem adding this product to your Steam account). No reason given.
- Refused twice: by version 0.1.9, then by hand in the application's window. Automation is not the cause.
- The same page, opened without an account or a product, puts its error in `#error_box .error`, in French as in English. The connector reads this structure, without quoting the text. The shape of a success is still unknown; only ownership proves it.
- The author owned none of the three base games. `222621` and `4680240` were accepted, `5557680` was not. Same « nécessite le jeu de base » notice, same tooltip (« Jusqu'à épuisement du stock », while stocks last), same fields in `GetItems`, no condition in `packagedetails`: **nothing public announces the refusal**. Cause unknown, perhaps a rule specific to the package.
- Consequence: never predict a refusal nor drop a DLC in advance. Try once, then read the answer.

## Trailers (2026-12-28)

Plain HTTP requests, without an account or cookies.

**What the application does:** the Steam trailer plays in the sheet with a plain `<video>` tag and no library. For GOG, only the YouTube identifier is kept, to open the video in the browser. For Epic, nothing.

### What the stores give

| | Steam | GOG | Epic |
|---|---|---|---|
| Source | `appdetails`, with `movies` in `filters` | `api.gog.com/v2/games/<id>` | catalog, plus two requests |
| Field | `movies[].hls_h264`, `dash_h264`, `dash_av1` | `_embedded.videos[]`: `provider`, `videoId` | `keyImages[]` of type `heroCarouselVideo` |
| Format | HLS and DASH, H.264 or AV1, sound included | YouTube only | WebM VP8, MP4 H.264, HLS; picture and sound separate |
| Sizes | 360p to 1080p (720p at most for an old video) | those of YouTube | 480p, 720p, 1080p |
| Preview | `movies[].thumbnail`, 600 × 337 or 293 × 165 | `img.youtube.com` | `cover` parameter of the address, on `cdn1.epicgames.com` |
| Video domain | `video.akamai.steamstatic.com` | `www.youtube.com` | `media-cdn.epicgames.com` |

- **Steam, excerpt:** `GetItems` with `include_trailers` also gives a `microtrailer` of 6 s, silent, 480p, in WebM or MP4 (2.4 and 2.0 MB on the one measured).
- **Steam, old `movie480.mp4` files:** present for an old video, 404 for a recent one. Do not use them.
- **Epic, old form** `com.epicgames.video://<id>`: `Video.fetchVideoByLocale(videoId, locale)` gives `mediaRefId`s, then `Media.getMediaRef(mediaRefId)` the addresses.
- **Epic, new form** `com.epicgames.video.qs://<id>`: these requests fail (errors 500 and 400) and no public address was found. One of the servers tried answers 403: we stop there.

### Weight of the Steam videos, without sound

| Video | Length | 1080p | 720p | 480p | 360p |
|---|---|---|---|---|---|
| *Train Simulator Classic* | 30 s | 21 MB | 9.5 MB | 5.1 MB | 3.7 MB |
| *Tagah Character Pack* | 99 s | 72 MB | 33 MB | 18 MB | 13 MB |
| *The Holiday Express* | 82 s | none | 27 MB | 15 MB | 11 MB |

Sound adds 0.7 to 2.4 MB. For comparison, a 20 s Epic video weighs 1.5 MB (480p), 3 MB (720p) or 6 MB (1080p) in WebM, without sound.

### Playback in WebView2

Tried in a real WebView2 159 (`wry`, invisible window, sound muted), with `default-src 'none'` and `media-src` only.

| Source | `<video>` alone |
|---|---|
| Steam HLS | yes, in 1080p with sound. About 7 MB loaded for 4 s played: the player reads ahead |
| Steam `microtrailer` | yes, silent |
| Steam DASH | no, it would need a library |
| Epic HLS | no, despite native playback. Cause not established |
| Epic WebM | yes, but without the sound, delivered in another file. Joining them would take code (Media Source Extensions) |
| GOG | no, YouTube player mandatory |

- `preload="none"`: the video stays idle until the click. The preview image loads with the sheet.
- Native HLS playback dates from Chromium 142, according to the press and not an official note. WebView2 updates itself; on a PC frozen at an earlier version, the video would not play.
- No simple quality setting: the player chooses. Steam's per-size playlists have no sound.

### Offers of the day (12, without the "Mystery Game" slot)

| Store | Offers | Video announced | Playable on click, with sound |
|---|---|---|---|
| Epic | 8 | 6 | 0 (2 playable without sound, 4 without an address found) |
| GOG | 1 | 0 | 0 |
| Steam | 3 DLC | 2 | 2 |

Well-known games: 7 out of 7 have a video on Steam, 7 out of 7 on GOG.

### Security and privacy

- **CSP for Steam:** `media-src https://*.steamstatic.com`. Neither `connect-src` nor `frame-src`. Only `video.akamai` was observed; the wildcard follows the rule for images.
- **Privacy for Steam:** no cookie set during the trial. Steam sees the IP address, as for the screenshots.
- **Embedded YouTube, before any click:** about 1.3 MB and nine domains, including `doubleclick.net`, and five cookies, four of them kept 180 days.
- **`youtube-nocookie.com`, before any click:** no cookie and no `doubleclick.net`, but the same weight and seven domains, including `www.google.com`. After playback: not measured.
- **Conclusion:** keep `frame-src` closed and open `https://www.youtube.com/watch?v=<videoId>` in the browser, after checking `provider: youtube` and the shape of the identifier. Do not show the `img.youtube.com` preview, which would contact Google as soon as the sheet opens.

## Amazon Prime games (2026-12-28)

Study only, nothing is built. Without an account, from France: plain HTTP requests, then the public pages
opened in an invisible WebView2 with an empty profile. No claim button was clicked.

**Recommendation:** do not connect Amazon in Razzia. A reminder that opens the claims page in the user's
browser is enough. It needs no account and reads nothing from Amazon.

### State of the service

- Prime Gaming is now part of Amazon Luna. `gaming.amazon.com` redirects (302) to `luna.amazon.fr/claims`.
- `www.amazon.fr/prime-gaming` answers 503 to plain HTTP, with a notice about automated access. We stopped there.

### Reading the list without an account

| Method | Result |
|---|---|
| `luna.amazon.fr/claims/home` over plain HTTP | 200, but an empty shell: the games are loaded by script |
| `POST luna.amazon.fr/graphql` over plain HTTP, without the page's token or cookies | 403. Not pushed further |
| The page itself in WebView2, signed out | the full list, in French |

So the list is public, but Razzia's current HTTP client cannot read it. It would take a hidden browser
window. Amazon sets session cookies as soon as the page opens.

- List: operation `OffersContext_Offers_And_Items`, collection `FREE_GAMES`. Useful fields: `id`, `assets.title`, `category` (`FULL_GAME`), `isFGWP`, `offers[].startTime` and `endTime` (UTC).
- **The list does not state the platform.** The sheet does (`ItemV2Context`): `assets.redemptionPlatforms`, `grantsCode`, `requiresLinkBeforeClaim`.
- **Trap:** for *WarBreeds*, `grantsCode` is `false` in the list and `true` in the sheet.
- The page address ends in `-epic`, `-gog` or `-aga` (Amazon Games). This matched on the three sheets opened, but it is a naming habit, not a field to rely on.

| Game | Platform | End (UTC) |
|---|---|---|
| *Arcadia Fallen* | Amazon Games, read in the sheet | 2026-12-28 18:00 |
| *Warhammer 40,000: Space Marine - Master Crafted Edition* | Epic, from the address | 2027-01-06 18:00 |
| *Bloodshed* | Epic, read in the sheet | 2027-01-06 18:00 |
| *WarBreeds* | GOG, read in the sheet | 2027-01-08 18:00 |
| *Abriss: Build to Destroy* | Epic, from the address | 2027-01-13 18:00 |
| *The Coma 2B: Catacomb* | Epic, from the address | 2027-01-20 18:00 |
| *Unrailed!* | Epic, from the address | 2027-01-25 18:00 |

Five Epic, one GOG, one Amazon Games. Each stays available for at least 34 days: nothing here needs an hourly check.

### How a game is claimed

According to the public sheets:

| Platform | Path | Shared with Humble |
|---|---|---|
| Epic (`EPIC_STORE`) | link the Epic account to the Amazon account once, then claim: the game goes to the Epic library, without a key | the idea of a linked account, as with Humble's keyless GOG games |
| GOG (`GOG`) | « Réclamer le code » (claim the code) shows a code and leads to `gog.com/redeem`. The code has its own deadline | yes: the same GOG activation page |
| Amazon Games (`AMAZON_GAMES_APP`) | added to the Amazon account, then installed with the Amazon Games app | nothing |

- The page script also knows Legacy Games, Microsoft Store, Steam, Ubisoft and others. None was in the list.
- An Epic offer counts once per Amazon account and once per Epic account, and cannot be moved afterwards. Linking the wrong account is therefore costly.
- A Prime subscription, or Luna Premium, is required to claim. Games already claimed are kept if it ends.
- The only reusable part is GOG activation: one game out of seven this month.

### What the terms say

- Amazon's Conditions of Use exclude from the licence "any use of data mining, robots, or similar data gathering and extraction tools". They cover all Amazon services. Read in the [UK version of 28 November 2025](https://digprjsurvey.amazon.co.uk/csad/help/node/GLSBYFE9MGKKQXXM), section on the licence; the US version of 14 August 2026 has the same clause.
- The [Luna terms](https://digprjsurvey.amazon.co.uk/csad/help/node/G5FYRVVJK7KFGQQN) (UK, 10 June 2026) refer to those conditions. They have no clause of their own on robots. A material breach allows immediate termination.
- **Not read: the French version**, linked from the Luna page (`www.amazon.fr/gp/help/customer/display.html?nodeId=201909000`), because that host refused our first request. To be read by hand.
- Reading by a non-lawyer: automatic claiming is exposed, and so is reading the list on a schedule, even signed out.

### Risks

- An Amazon session gives access to orders, addresses and saved payment methods. Epic and Steam hold purchases too, but the damage from a mistake or a leak would be far wider here.
- Blocking payment pages, as we do elsewhere, would reduce the risk of a purchase, not the exposure of the session.
- A suspended Amazon account would cost much more than some games: orders, Prime, Kindle, devices.
- Captcha and two-step verification: none seen signed out. Both are to be expected at sign-in; how often they would interrupt a hidden session is unknown.

### Options

| Option | Verdict |
|---|---|
| Automatic claim | no: terms, sensitive account, and an Epic link that cannot be undone game by game |
| Read the public list in a hidden window, then notify | possible technically, but covered by the robots clause and fragile. Only if the author accepts it knowingly |
| Monthly reminder with a button that opens `https://luna.amazon.fr/claims/home` in the browser | **recommended**, off by default. It does not name the games, and must say so |

GamerPower cannot replace the list: none of its 128 entries that day was a Prime game, and it has no such platform.

### To check with the user's account

1. Does sign-in ask for a captcha or a code, and how long does the session last?
2. Is claiming one click, or is there a confirmation?
3. How does the sheet show a game already claimed (`offerState`, `isClaimed`)?
4. Where does the GOG code appear, and does it stay visible afterwards? Does the redirect put it in the address?
5. How long before an Epic game appears in the Epic library?

## Game ratings (2026-12-28)

Study only, nothing is built. Without an account, over plain HTTP. Offers read at 15:15 UTC.

**Recommendation:** show the store's own rating in the sheet, with its number of reviews. Do not build the
filter now: it would have skipped nothing on this day's offers.

### What each store gives

| | Steam | GOG | Epic |
|---|---|---|---|
| Source | `GetItems`, already called: add `include_reviews` | `reviews.gog.com/v1/products/<id>/averageRating`, one more request | catalog `graphql`: `RatingsPolls.getProductResult(sandboxId, locale)` |
| Rating | `percent_positive`, 0 to 100, and `review_score`, 0 to 9 | `value`, out of 5 | `averageRating`, out of 5 |
| Number of reviews | `review_count` | `count` | **none found** |
| Without a rating | `review_count: 0`, `percent_positive: 0` | not observed for this request; the catalog gives 0 and 0 | `averageRating: null` |

- **Trap, Steam:** a game without reviews has `percent_positive: 0`. Always read `review_count` first. With a single review, `review_score` stays 0.
- **GOG:** `api.gog.com/v2/games`, which we already read, has no rating. `?reviewer=verified_owner` keeps only owners: *Memoria* goes from 4.4 (464 reviews) to 4.2 (158).
- **Epic:** `pollResult` has totals, but they count answers to separate questions (difficulty, characters…), not ratings. `ratingCount` and `totalRatings` do not exist.

### Offers of the day

| Store | Offers | With a rating | With a rating and enough reviews |
|---|---|---|---|
| Epic | 9 | 3: *Monument Valley 3* 4.86, *Alien: Isolation* 4.62 (upcoming), *Together After Dark* 3.37 | unknown, no count |
| Steam | 3 DLC | 1: *The Holiday Express*, 100% from a single review | 0 |
| GOG | 0 | – | – |

Four out of twelve have a rating, and none can be shown to rest on enough reviews. The base games of the
three DLC are rated (73%, 83% and 87%), but that says nothing about the DLC.

### Do the scales compare?

No. Steam counts the share of people who recommend the game; GOG and Epic average stars.

| Game | Steam | GOG | Epic |
|---|---|---|---|
| *Cyberpunk 2077* | 87% (920,463) | 3.8 (20,135) | 4.71 |
| *The Witcher 3: Wild Hunt* | 96% (859,800) | 4.8 (12,979) | 4.88 |
| *Hollow Knight* | 96% (514,036) | 4.7 (2,860) | not read |
| *Hades* | 97% (289,570) | not found | 4.9 |

*Cyberpunk 2077* gets 3.8 on GOG and 4.71 on Epic, on the same scale out of 5. A single threshold would
keep it in one store and could drop it in the other. Never convert or merge ratings, and never look up another store's
rating by title: that would risk rating the wrong game.

### If the filter is built one day

1. Off by default, with one threshold per store, on its own scale.
2. Skip a game only if its own store gives a low rating **and** enough reviews. 50 reviews is a proposal, not a measured value.
3. No rating, too few reviews, no known count, or a failed request: **add the game anyway**. A free game missed is lost; an unwanted one costs nothing.
4. Consequence: the filter cannot act on Epic, which gives no count, and rarely on DLC. The setting must say so.
5. A skipped game stays visible, with the reason and a button to add it.
