# Project status

**1.0.2 is published.** Epic Games, GOG and Steam work, and the app updates itself from GitHub releases. Humble Bundle is next, on the `humble` branch.

## Proven for real

| What | When |
|---|---|
| Epic: automatic claims by the app, starting with *Bunnyhop* | 2026-12-28 |
| GOG: claim with the prototype (*Memoria*), marketing consent removed again | 2026-12-27 |
| Steam: automatic claims of two DLC, and one refusal by Steam reported as such | 2026-12-28 |
| Update from 1.0.0 to 1.0.1 through GitHub: 2 seconds from click to restart, nothing lost | 2026-12-28 |
| Hidden start with Windows after a real reboot | 2026-12-28 |
| GOG: claim by the app itself, read again in the library | 2026-12-30 |
| Epic: *Another Crab's Treasure* added with the 60-second wait, after a failure with the 8-second one | 2026-12-30 |

## Not proven yet

- A full game on Steam: only DLC were tried.
- The background click on the only Epic account: the page was observed and the user clicked it, but Razzia itself never has. The page of an expired session was only described.
- Why the Epic order button was not found three times for *The Survivalists* on 2026-12-29 and 30. The log now tells.
- What GOG Galaxy shows for a game the user does not own.
- Countries other than France, currencies other than the euro.
- Most translations, which no native speaker has reviewed.

## Decisions

| Date | Decision |
|---|---|
| 2026-12-27 | Public repository, commits with GitHub's noreply address |
| 2026-12-27 | GOG: a matching announcement and banner replace the total, which that store never shows. Marketing consent is removed right after the claim |
| 2026-12-27 | Epic: the waiver of the right of withdrawal is accepted automatically, only at 0 and only if its text is recognised word for word |
| 2026-12-28 | Epic: the final click confirms that the user is over 18 and accepts the licence agreement, only if the notice is exactly the known one |
| 2026-12-28 | Steam: automatic claims are optional, because section 4.C of its agreement forbids automation. "Notify only" is the default, and turning it on shows a warning |
| 2026-12-28 | Steam DLC: optional and off by default. Never filtered in advance, since nothing public tells which ones Steam will refuse |
| 2026-12-28 | Interface in 32 languages. In the background, Epic is still read in French and GOG in English |
| 2026-12-28 | Trailers: only what the store itself provides, loaded only on click. Nothing usable at Epic |
| 2026-12-28 | A check at every start and wake-up, on top of the chosen frequency |
| 2026-12-28 | Updates are signed. The key and its password never leave the author's PC |
| 2026-12-28 | MIT licence. The displayed name is "Razzia"; identifiers, folders and the repository keep `razzia` |
| 2026-12-28 | The whole repository is in English |
| 2026-12-30 | Epic: Razzia may confirm the only account listed with one click, at most once an hour, so that the user does not have to log in again every day. Never with a password, a code or a captcha |
| 2026-12-30 | The update found at startup installs by itself, once per version and never during a check, a claim or a user's action. On by default, with a setting. An update found later, or with an unreadable database, waits for a click |

## Next

1. **Windows warning at install time.** SignPath signs open source projects for free: the author applied on 2026-12-28. An individual in France cannot use Microsoft's own signing service.
2. **Humble Bundle.** Shows the games of the month not redeemed yet and helps activate their keys. The site's old internal API answers 404, so the Library page is read instead. Never touches the subscription, the payment or a paused month. A key is revealed only on click, never logged or stored in clear text. Off by default: Humble forbids automated tools.
3. **Games included with Amazon Prime.** Same idea as Humble. Feasibility under study: an Amazon account also holds payment methods and orders, so it may stop at "tell me and open the right page".
4. **Quality filter.** Optional and off by default: skip games under a chosen rating, or of a chosen genre. A game without enough reviews is still added.
5. **Epic.** Read the store's catalogue filtered at -100 % instead of relying on GamerPower.
