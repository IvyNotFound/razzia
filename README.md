<p align="center">
  <img src="docs/design/icone/razzia-1024.png" alt="razzia: a raccoon asleep on its gamepad" width="180">
</p>

<h1 align="center">razzia</h1>

<p align="center">
  Never miss a free game again. razzia sleeps next to your clock and grabs paid games<br>
  while they are <b>free to keep</b> on Epic Games and GOG.
</p>

<p align="center"><a href="README.fr.md">Français</a></p>

## What it does

1. **Finds** paid games that are temporarily free to keep. No demos, DLC, free weekends or free-to-play.
2. **Checks** that the order total is exactly 0. Any doubt, and it stops.
3. **Adds** the game to your account, then confirms it in your library.
4. **Tells you**, only when there is something to say.

| Store | Finds games | Adds them |
|---|---|---|
| Epic Games | Yes | Automatically |
| GOG | Yes | Automatically |
| Steam | Yes | You do: Steam forbids automation |

## Safe by design

- **It never buys anything**, and never reads or enters a payment method.
- **It never sees your password.** You sign in on the store's real page. Your session stays on your PC.
- **It never bypasses a captcha.** It stops and hands over to you.
- **One final click per offer**, even after a crash.

## Light

Measured in CI with the window closed: about 3 MB of memory, no browser process, no CPU. The installer is under 4 MB.

## Install

Windows 11, no administrator rights needed. There is no published release yet: [build it from source](#build).

The app is not signed, so Windows may show a warning. Uninstalling offers to erase your sessions and data.

## Good to know

- **Terms of service.** Stores may restrict automation, and using razzia is at your own risk. Steam explicitly forbids it, so razzia only notifies you there.
- **What razzia confirms for you.** On Epic, in automatic mode: that you are over 18, the licence agreement and the waiver of the right of withdrawal, only at 0. On GOG, claiming a giveaway signs you up for marketing; razzia turns it off right after.
- **Region.** Offers and prices are read for France, in euros. Other countries are untested.
- **Unsure? Choose "Notify only"** for any store in Settings.

## Build

You need Rust, Node.js, and the Visual Studio C++ build tools.

```powershell
./scripts/installateur.ps1
```

The installer is written to `target/release/bundle/nsis/`.

## When a store changes its page

razzia refuses rather than guesses, so a change shows up as "not added". The log in `%LOCALAPPDATA%\io.github.ivynotfound.razzia\journaux` gives the reason, without any page content.

- Addresses and selectors: one file per store in [`crates/stores/src`](crates/stores/src).
- Offer sources: [`crates/discovery/src`](crates/discovery/src).
- What the real pages looked like: [`docs/sources.md`](docs/sources.md).
- To diagnose an Epic order without clicking: [`releve-epic.js`](crates/stores/examples/releve-epic.js).

Project status and decisions are in [`docs/STATUS.md`](docs/STATUS.md) (French).

## Credits

Giveaway cross-checking by [GamerPower.com](https://www.gamerpower.com/). The mascot was generated with FLUX 3 Image Klein. razzia is not affiliated with Epic Games, GOG or Valve.

## License

[MIT](LICENSE). A free fan-made tool. Store names and logos belong to their owners and are not covered by this license.
