<div align="center">

# TennoScope

**A free and open-source, Rust-based Warframe companion for Linux, Windows and the Steam Deck.
No Overwolf, no account, no telemetry.**

[![CI](https://github.com/Deftera186/tennoscope/actions/workflows/ci.yml/badge.svg)](https://github.com/Deftera186/tennoscope/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/Deftera186/tennoscope)](https://github.com/Deftera186/tennoscope/releases/latest)
[![License: GPL-3.0-only](https://img.shields.io/badge/license-GPL--3.0--only-blue.svg)](LICENSE)
[![Platform: Linux | Windows | Steam Deck](https://img.shields.io/badge/platform-Linux%20%7C%20Windows%20%7C%20Steam%20Deck-informational.svg)](#install)
[![Built with Rust](https://img.shields.io/badge/built%20with-Rust-dea584)](https://www.rust-lang.org/)

</div>

<div align="center">

## Reward overlay

</div>

See platinum and ducats under each reward the moment it appears. TennoScope sees the
reward arrive in `EE.log`, reads the cards with Tesseract and draws the values under the
row. With Full access it also marks what you own, what you are missing and what you still
need for mastery. It prices the whole squad's relic pool using sellers who are in game
right now, without taking focus from the game.

![The reward overlay on a Warframe Void Fissure reward screen, with platinum and ducat values and a mastery or ownership mark under each card](docs/screenshots/reward-overlay.png)

<div align="center">

## Ducat Kiosk overlay

</div>

Before you trade a Prime part for ducats, check what it is worth in platinum. TennoScope
puts a platinum figure on every tile of the grid, carries each pick into the sell list, and
totals the sell list as it fills. With Full access, tiles for parts of items you have not
mastered, built or started building read Unmastered beside the price.

![The Ducat Kiosk overlay, with a platinum figure or an Unmastered strip on every Prime part tile, the picked items and their values in a sell list on the right, and a running total at the bottom](docs/screenshots/ducat-kiosk.png)

## Planner cards on Wayland

On Hyprland and Sway, TennoScope shows planner cards above fullscreen Warframe in Overlay and
Full access modes. The cards stay on the game's monitor, hide when the game loses focus, and
pass clicks through to the game. The native Rust drawer starts with the feed and needs no Python
helper, extra system libraries, or bundled fonts. See the [card placements and preview command](packaging/hyprland/README.md).

<div align="center">

## Collection

</div>

Open one screen for gear, Prime parts, relics, resources, blueprints, mods and arcanes.
Search by name, or filter to owned, mastered or missing gear, to rows you hold more than
one copy of, to unequipped or unranked copies, or to a minimum price. Full mode synchronizes
when the game starts; Companion and Overlay keep the last collection visible as a timestamped
saved snapshot.

![The collection browser, with tracked, mastered and missing counts, a collection worth in platinum and ducats at stake across the top, and platinum and ducat values on every item card](docs/screenshots/collection.png)

See platinum and ducat values side by side, per item and across your collection. Market
prices come from a daily warframe.market trade summary, served by relics.run, with mods and
arcanes priced at their actual rank.

Prime parts use Baro Ki'Teer's posted ducat values. Sort by either currency or hide the
ducat figures when you only care about platinum.

<div align="center">

## warframe.market integration

</div>

Connect warframe.market only if you want to. Once linked, TennoScope flags listings for
items you no longer own or that oversell what you hold. You can also list, delist and change
your online status without leaving the app.

The planner's economy view reads public warframe.market data at `api.warframe.market`: the
lowest live orders and order books of items you might buy or sell (v2), and riven auction prices
from `api.warframe.market/v1/auctions/search` (v1, which warframe.market has deprecated; when it
stops answering, rivens fall back to the last cached sample or daily prices). Use **Refresh market
data** in Economy to check a batch. No account is needed for these reads, and no other player's
name or ID is kept from them.

![The warframe.market orders page, with the listed platinum total, a count needing attention, the online status buttons, and each sell order with a remove button](docs/screenshots/market-orders.png)

<div align="center">

## You decide what it may touch

</div>

Worried about third-party tools and your Warframe account? Fair. TennoScope asks
up front: run as a Companion that never looks at the game, add Overlay screen
reading for the reward advisor, or go Full for automatic inventory sync. Nothing
starts until you confirm, and no mode ever writes to the game, automates input,
or sends telemetry. Change your mind later and the lower mode retires everything it
no longer permits before the switch completes.

![The one-time setup screen, with Companion, Overlay and Full as the three access levels, Full selected, and the list of what Full adds](docs/screenshots/warframe-access.png)

The Now feed reads the live worldstate (fissures, Baro, Varzia, invasions and the weekly
rotations) from `api.warframestat.us` at most every 5 minutes, in every access mode, and keeps
the last copy for offline use. It never contacts the game.

> [!IMPORTANT]
> **Choose the access you want before TennoScope observes Warframe.** First run
> preselects Full and starts no running-game access until you confirm one. Full reads an
> account ID and a nonce from the Warframe process and sends them to
> `mobile.warframe.com`'s inventory endpoint and nowhere else. Overlay does not read process
> memory. TennoScope never writes to the game or automates an action. It is an unofficial
> project and is not endorsed by Digital Extremes.

TennoScope contacts these hosts and no others. The access screen shows the same list.

| Host | Why | Feature |
| --- | --- | --- |
| `mobile.warframe.com` | Your inventory, with the account ID and nonce read from the game (Full only) | Inventory sync |
| `api.warframestat.us` | WFCD item catalog | Collection |
| `api.warframestat.us` | Live worldstate (fissures, Baro, Varzia, invasions, weekly rotations), every 5 min at most | Now feed |
| `raw.githubusercontent.com` | WFCD relic table and item images | Collection, reward overlay |
| `relics.run` | Daily warframe.market price summary | Prices |
| `api.warframe.market` | Live orders, and your listings once you link an account; for Economy, order books, the riven tables and riven auctions (v1 /auctions/search, deprecated) | warframe.market, Economy |
| `github.com` | Update checks | Updates |
| `content.warframe.com` | DE's public recipe export: credits and build times, at most daily | Item graph |
| `drops.warframestat.us` | Official drop tables: bounty stages, standing prices, which relics are vaulted; at most daily | Item graph |
| `cdn.jsdelivr.net` | Syndicate offerings, rank ladders and vendor stock from warframe-public-export-plus (MIT), one pinned version, at most weekly | Resets |
| `wiki.warframe.com` | On-request acquisition text where no structured source exists (CC BY-NC-SA 3.0); cached locally and credited | Planner routes, Mods |
| `wiki.warframe.com` | The Circuit's reward rotations and Ergo Glast's reroll timer (CC BY-NC-SA 3.0), fetched on your machine and credited, never bundled; at most daily | Resets |

In Routes or Mods, use **Look up missing sources on wiki** to check a batch of items with no
structured source. TennoScope fetches the text on your device, caches it for offline use, and
shows it with a credit and a link to the page. The app never ships wiki text.

The Resets view fetches its reference data at every access level and sends nothing about your
account. Its export data comes from
[warframe-public-export-plus](https://github.com/calamity-inc/warframe-public-export-plus).

<div align="center">

## Install

</div>

| System | How |
| --- | --- |
| Windows 10 or 11 | [Installer](https://github.com/Deftera186/tennoscope/releases/latest) |
| Debian, Ubuntu | `sudo apt install tenno-scope` from this project's [APT repository](docs/install.md#debian-ubuntu-fedora) |
| Fedora | `sudo dnf copr enable deftera/tennoscope && sudo dnf install tennoscope` |
| Arch-based, incl. Steam Deck | `curl -O https://raw.githubusercontent.com/Deftera186/tennoscope/main/packaging/arch-bin/PKGBUILD && makepkg -si` |
| Gentoo | `games-util/tennoscope-bin` from the [`deftera`](https://github.com/Deftera186/deftera-overlay) overlay |
| Any other Linux | [AppImage](https://github.com/Deftera186/tennoscope/releases/latest) |

- **Windows:** use Borderless display mode in Warframe. Exclusive fullscreen prevents
  the overlay from appearing. SmartScreen will warn about the unsigned installer; choose
  "More info", then "Run anyway".
- **Linux:** Warframe runs through Wine or Proton. The overlays need `tesseract` with
  English language data, and Wine virtual-desktop mode also needs `xwininfo`. The
  collection works without either.
- **Screens:** both readers match the English item names in the catalog, so a
  non-English Warframe client is not read.

Need help with a particular distribution, building from source or process permissions?
See the [full install guide](docs/install.md).

<div align="center">

## License

</div>

[GPL-3.0-only](LICENSE). TennoScope is an unofficial project and is not endorsed by
Digital Extremes. Warframe and its artwork belong to Digital Extremes; see
[THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

<p align="center">

[Install guide](docs/install.md) · [Docs](docs/README.md) · [Contributing](CONTRIBUTING.md) · [Changelog](CHANGELOG.md) · [Security](SECURITY.md)

</p>
