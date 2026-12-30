<p align="center">
  <img src="docs/design/icon/razzia-1024.png" alt="Razzia: a raccoon asleep on its gamepad" width="180">
</p>

<h1 align="center">Razzia</h1>

<p align="center">
  Never miss a free game again. Razzia sleeps next to your clock and grabs paid games<br>
  while they are <b>free to keep</b> on Epic Games, GOG and Steam.
</p>

<p align="center"><a href="https://github.com/IvyNotFound/razzia/releases/latest"><b>Download for Windows 11</b></a> · <a href="README.fr.md">Français</a></p>

<p align="center"><img src="docs/captures/accueil-en.png" alt="Home screen: current free games, with store and genre filters" width="800"></p>

## What it does

1. **Finds** paid games that are temporarily free to keep. No demos, free weekends or free-to-play.
2. **Checks** that the total is exactly 0. Any doubt, and it stops.
3. **Adds** the game to your account, then confirms it in your library.
4. **Tells you**, only when there is something to say.

| Store | By default | Automatic adding |
|---|---|---|
| Epic Games | Adds games | Yes |
| GOG | Adds games | Yes |
| Steam | Only tells you | Optional, [at your own risk](#good-to-know). Free DLC too, if you want |

You also get a page for each game with screenshots and, when the store has one, a trailer; your history and what you saved; filters by store and genre; and a button that opens the game in Steam, Epic Games or GOG Galaxy.

<p align="center"><img src="docs/captures/fiche-en.png" alt="Game page" width="400"> <img src="docs/captures/historique-en.png" alt="History" width="400"></p>

## So light you can leave it running

With its window closed, which is most of the time, Razzia uses less than **10 MB of memory** and almost no CPU: 0.2 ms over 30 seconds. So let it start with Windows and forget about it.

The display uses WebView2, already part of Windows 11, and only while the window is open (about 150 MB on the author's PC) or while adding a game. The installer is under 5 MB. Automated tests reject any version that exceeds the memory, CPU or size limits.

## Safe by design

- **It never buys anything**, and never reads or enters a payment method.
- **It never sees your password.** You sign in on the store's real page. Your session stays on your PC.
- **It never bypasses a captcha.** It stops and hands over to you.
- **One final click per offer**, even after a crash.
- **No account, no tracking.** Razzia talks only to the stores, GamerPower and GitHub. A GOG trailer is a YouTube video, loaded only if you press play. [Privacy](PRIVACY.md).

## Install

Windows 11, no administrator rights needed. [Download the latest version](https://github.com/IvyNotFound/razzia/releases/latest), open it, and follow the short tutorial.

The app is not signed with a Windows certificate, so Windows may show a warning. Uninstalling offers to erase your sessions and data.

**Updates.** Razzia looks for a new version on GitHub at startup, then once a day. The one found at startup is installed by itself, once Razzia has nothing else to do; one found later waits for your click. Each update carries the author's signature, and Razzia refuses any other. Settings let you turn off the automatic installation, or the search itself.

## Languages

32 languages, following Windows, with English for all others. Most translations have not been reviewed by a native speaker: corrections are welcome.

## Good to know

- **Terms of service.** Stores may restrict automation, and using Razzia is at your own risk. **Steam explicitly forbids it**: automatic adding is off by default, and your account could be restricted if you turn it on.
- **What Razzia confirms for you.** On Epic, in automatic mode: that you are over 18, the licence agreement and the waiver of the right of withdrawal, only at 0. On GOG, claiming a giveaway signs you up for marketing; Razzia turns it off right after.
- **Staying signed in to Epic.** Epic closes its session often. If it only asks to confirm the single account it remembers, Razzia clicks it for you in the background. It never types a password.
- **Region.** Offers and prices are read for France, in euros. Other countries are untested.
- **DLC.** Steam sometimes refuses a free DLC without saying why. Razzia tries once and tells you.
- **Unsure? Choose "Notify only"** for any store in Settings.

Found a bug? Use **Report a bug** in Settings, or [open an issue](https://github.com/IvyNotFound/razzia/issues/new/choose). Never post a password, a key or an order page.

## Code signing policy

Releases do not carry a Windows certificate yet. Razzia has applied to the SignPath Foundation; if accepted, the following will apply: Free code signing provided by [SignPath.io](https://about.signpath.io/), certificate by [SignPath Foundation](https://signpath.org/).

- Committer, reviewer and approver: [IvyNotFound](https://github.com/IvyNotFound). Every release is approved by hand.
- Privacy: see [PRIVACY.md](PRIVACY.md).

## Build

You need Rust, Node.js, and the Visual Studio C++ build tools.

```powershell
./scripts/build-installer.ps1
```

The installer is written to `target/release/bundle/nsis/`.

## When a store changes its page

Razzia refuses rather than guesses, so a change shows up as "not added". The log in `%LOCALAPPDATA%\io.github.ivynotfound.razzia\logs` gives the reason, without any page content.

- Addresses and selectors: one file per store in [`crates/stores/src`](crates/stores/src).
- Offer sources: [`crates/discovery/src`](crates/discovery/src).
- What the real pages looked like: [`docs/sources.md`](docs/sources.md).
- To diagnose an Epic order without clicking: [`probe-epic.js`](crates/stores/examples/probe-epic.js).

Rules, layout and release steps are in [CONTRIBUTING.md](CONTRIBUTING.md); decisions and open points in [docs/STATUS.md](docs/STATUS.md).

## Credits

Giveaway cross-checking by [GamerPower.com](https://www.gamerpower.com/). The mascot was generated with FLUX 3 Image Klein. Razzia is not affiliated with Epic Games, GOG or Valve.

## License

[MIT](LICENSE). A free fan-made tool. Store names and logos belong to their owners and are not covered by this license.
