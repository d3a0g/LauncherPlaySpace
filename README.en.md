![PlaySpace, a Windows game launcher](docs/media/brand/hero.webp)

# PlaySpace 2.4.1

**A free game launcher for Windows.** Bring your game library, mods, save backups, performance monitoring, and diagnostics into one place. Available in English and Russian.

[Official website](https://d3a0g.github.io/playspace-site/en/) · [Download for Windows](https://github.com/d3a0g/playspace-releases/releases/latest) · [Documentation](docs/README.md) · [Support](https://t.me/PlaySpaceSupport_bot) · [Русский](README.md)

![The PlaySpace 2.4.0 library](docs/screenshots/v2.4.0/library.webp)

## Features

| Area | What you can do |
| --- | --- |
| Library | Bring together Steam, Epic Games, Riot, and local EXEs. Customize covers, collections, filters, and launch profiles. |
| Workshop | Install supported mods, check Thunderstore dependencies, and compare or restore saved mod builds. |
| Performance | Monitor utilization, memory, and available sensors. Record sessions, compare runs, and export CSV or JSON. |
| PlaySpace Doctor | Check Windows and a selected game. Review findings, their evidence, and proposed fixes. |
| Saves and graphics | Back up saves, verify the backup, and configure supported graphics profiles with rollback. |
| Atmosphere | Follow the calendar or pick a theme, control snow and particles, and pause effects while playing. |
| Live Design | Apply a compatible signed package of backgrounds, banners, accents, and calendar rules without reinstalling. |

[Seasonal themes and showcase](docs/SHOWCASE.md) · [What's new in 2.4.1](docs/releases/2.4.1.md#english) · [Changelog](CHANGELOG.md)

## Installation and updates

PlaySpace requires **Windows 10/11 x64** and the **Microsoft Edge WebView2 Runtime**. Download `LauncherPlaySpace-<version>-Setup.exe` from the [latest release](https://github.com/d3a0g/playspace-releases/releases/latest), run the installer, and open PlaySpace.

**Already running 2.4.0?** Go to **Settings → General → Updates → Check for updates**. When 2.4.1 appears, close any running games and select **Download and install**. You can also close PlaySpace and run the new installer over your current installation.

Starting with 2.4.1, PlaySpace checks for updates on startup when online. When a newer version is available, a notification lets you install it or wait until the next launch.

For the ZIP edition, extract the entire archive into its own folder and run `LauncherPlaySpace.exe`. Your profile stays in your local Windows user directory.

[Installation](docs/2.0/INSTALLATION.md) · [Updates](docs/2.0/UPDATES.md) · [Compatibility](docs/2.4/COMPATIBILITY.md)

## Optional analytics

When you first open 2.4.1, you can allow usage statistics, decline, or decide later. All features remain available. Error reports require separate permission.

Open **Settings → Privacy → Analytics and diagnostics** to change your choice or delete uploaded data. The [official website](https://d3a0g.github.io/playspace-site/en/) has its own **Site analytics** control in the footer.

[Data fields, retention, and deletion](docs/2.4.1/PRIVACY_POLICY_EN.md)

## Support the project

PlaySpace is a completely free project built with the enthusiasm of its developers and the support of its community. If you enjoy the app, you can contribute voluntarily to its development. Every contribution helps us improve PlaySpace and create new features.

All features are free. Financial support is voluntary. PlaySpace has no required subscriptions, paid perks, or intrusive advertising.

[Support via Robokassa](https://auth.robokassa.ru/merchant/Invoice/KL10bltZtkCT1pfk7R0EVQ) · [Robokassa QR codes](docs/support/README.md#in-english) · [Terms and recipient details in Russian](docs/legal/README.md) · [Public offer in Russian](docs/legal/support-offer.md)

## Development and community

React, TypeScript, Vite, Rust, and Tauri. [Build](DEVELOPMENT.md) · [Architecture](docs/engineering/ARCHITECTURE.md) · [Contributing](CONTRIBUTING.md) · [Roadmap](docs/ROADMAP.md)

[GitHub Issues](https://github.com/d3a0g/LauncherPlaySpace/issues) · [Community](https://t.me/LauncherPlaySpace) · [Security](SECURITY.md) · [MIT](LICENSE) · [Third-party notices](THIRD_PARTY_NOTICES.md)
