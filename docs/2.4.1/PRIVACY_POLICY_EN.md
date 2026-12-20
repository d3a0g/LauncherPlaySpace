# Privacy in PlaySpace Analytics 2.4.1

**Revised December 20, 2026.** This policy covers optional statistics in PlaySpace 2.4.1 and on the [official website](https://d3a0g.github.io/playspace-site/en/), as well as administrator access to the private dashboard. Contact [PlaySpace support](https://t.me/PlaySpaceSupport_bot) about data use or deletion.

[Русский](PRIVACY_POLICY_RU.md)

## You decide

Statistics help us understand which features people use, how quickly the launcher starts and where problems occur. The launcher and the website ask for **two separate permissions**. Each analytics module sends no events until you select “Allow”. Declining keeps every feature available, including downloads and updates. Closing the prompt without choosing does not start collection. The prompt may appear again.

In the launcher, open **Settings → Privacy → Analytics and diagnostics**. “Usage statistics” controls the main collection. “Error reports” is off by default and requires separate permission while usage statistics is on. You can read “Data fields and privacy policy” before deciding.

## What the launcher sends

After you agree, the launcher creates a random UUIDv4 installation ID on your device. It links events from one installation, so the data is **pseudonymous**. An installation count cannot tell us how many people use PlaySpace. Several people might share an installation, and one person may have multiple installations.

| Data | Purpose |
| --- | --- |
| Random installation, session and event IDs, UTC time, event type and version, PlaySpace version | Measure activity, compare versions and discard duplicate batches. |
| First observation and installation category — new, existing or unknown | Distinguish new installations from updates and later opt-ins. The launcher checks local profile indicators and an installer marker. Only the category is transmitted. |
| App startup, readiness and exit, startup time, session start and duration, diagnostics permission for that session, activity signals | Measure usage time and stability. After recent interaction with the window, an activity signal is generated every two minutes by default. Keystrokes, typed text and pointer coordinates are excluded. |
| Sections opened, game imports and launch outcomes, mod installation, build sharing, performance recording started, session comparisons, Doctor checks, backups, appearance and updates | Measure feature use. Even with error reports disabled, usage statistics can record a failed game launch, mod installation or update. The details of the operation are excluded. |
| Only with diagnostic permission — error or crash type, code and component from a fixed list | Group technical issues, such as a failure to write to the library. Exception messages, logs and memory dumps are excluded. |

Batches also include a hash of a separate random deletion key. The key itself is sent only in the authorization header of a deletion request over HTTPS. The installation ID alone is insufficient to delete records.

**Limits of collection.** Launcher analytics excludes names, email addresses, account credentials, other services’ tokens, hardware identifiers, MAC addresses, precise locations, browsing history, software and game lists, titles of launched games, paths, files, saves, hardware measurements, payment details and support correspondence. It does not fingerprint your device. Requests to gaming services, updates, online design resources and manually shared reports operate separately. Review files before sending them to support.

## Local storage and offline use

Your preference is stored in your Windows profile. Windows DPAPI protects the analytics state, including the queue, ID and key if present, for the current Windows user. Before consent, local version and lock files may be created without an analytics ID.

The app sends batches of up to 25 events in the background. Offline mode pauses transmission. After failures, retries become less frequent. The queue holds up to 512 events. The protected state file is limited to 512 KB (524,288 bytes). Events older than seven days are excluded at startup and during queue checks, including before transmission. If the launcher is closed, the file can remain on disk until the next launch.

In builds with no server configured, events stay on the device. Switching to a connected build does not automatically upload this local queue. A new approval is required.

If the server rejects an invalid entry, the client splits the batch and skips the affected event. An identity conflict stops collection and clears the queue. The ID and key stay on the device so you can attempt deletion. Resetting the ID removes the launcher’s ability to delete earlier records.

## Changing your preferences and deleting data

- **Clear queue** removes pending events. If you keep usage statistics enabled, new events can enter the queue.
- **Turn off error reports** to stop collecting diagnostic events and remove pending diagnostics. Usage statistics stay on.
- **Turn off usage statistics** to stop both types of collection and clear the queue. The client cancels an active upload, but a batch already received by the server may remain. The local ID and key remain available for deletion. If you opt back in, the same ID is used.
- **Delete data** turns off collection and clears the queue. In a connected build, leave offline mode, confirm the request and wait for confirmation. The server deletes the installation record and linked events from the active database. After success, the launcher removes the local ID and key. If the request fails, the key is kept so you can retry. A connection failure does not confirm deletion.
- **Reset ID** discards the old key and queue. If collection is enabled, the launcher creates a new ID. Old server records remain until automatic cleanup and can no longer be deleted from this profile. **Delete server data first** if you plan to reset the ID, reinstall with a clean profile or remove your Windows profile.

## Website and downloads

Open “Site analytics” at the bottom of the official website. After you agree, the site counts visits, download clicks and clicks leading to the installer. Your browser classifies UTM tags or a referring domain into allowed categories. Only the action type, source category and campaign code are sent. The analytics request omits full URLs, raw query parameters, the referring page address, visitor IDs and cookies. The server increments a counter for that UTC minute.

Your choice stays in local browser storage until changed or cleared. Source and campaign categories are stored for the tab session. Selecting “Decline” stops new submissions and clears those categories in the current tab. Earlier counts have no individual visitor record that could be removed separately.

GitHub Pages hosts the website. GitHub provides public download counters for installers and ZIP files. Repeat and automated downloads can affect these totals. PlaySpace does not link download counts, site visits and installations through IP addresses, device fingerprints or a shared ID. Clicking the installer link does not confirm installation.

## Data access and Telegram

- The launcher and the website send statistics to the PlaySpace server at `https://31.77.77.13`. The launcher uses `/api/v1/events` and the website uses `/api/v1/web`. Network infrastructure processes the IP address during a connection. The API limits request rates with temporary in-memory codes. The analytics database does not store IP addresses. Hosting providers and external services may keep their own technical logs.
- The private dashboard is for the owner and authorized administrators. The dashboard and exports present aggregate metrics. The active database and its backups also contain individual pseudonymous events. Access to these files must be restricted on the server.
- The production dashboard requires sign-in through `@PlaySpaceSupport_bot` with an authorized role. A separate Cloudflare Worker uses a Telegram ID to verify access and stores a mapping to a random alias in D1. The dashboard receives the alias and the owner or administrator role. It does not receive the Telegram ID or name during this sign-in. The alias is checked for current access on every request for protected data. These records are separate from launcher installations.
- The sign-in link includes a random challenge. The `__Host-pslogin` cookie binds this request to the browser. The site stores a hash of the cookie value, the challenge, its expiry time, a retry counter and, when needed, the alias. The eight-digit code from the bot goes to the Worker for verification. The code can be used once within five minutes of starting sign-in. Expired requests are rejected immediately. The dashboard cleans expired entries at the next sign-in attempt and daily. Never share the code or link.
- D1 stores a cryptographic verification value for the code, the attempt count and the request status. Daily cleanup clears verification values for expired codes and deletes request records that expired more than a day ago. Revoking the administrator role through the bot dashboard removes the mapping between the administrator’s alias and Telegram ID.
- Isolated local builds allow password sign-in with an Argon2id hash. If two-factor authentication is configured, the TOTP secret is stored encrypted. The `__Host-playspace` cookie maintains the session. Both essential cookies use Secure, HttpOnly and SameSite Strict. Sessions expire after 30 minutes of inactivity or 12 hours from sign-in. The access audit records sign-in times and outcomes, sign-outs and dashboard actions including report exports. Actions performed after Telegram sign-in use a shortened alias.
- Owner notifications and bot sign-in are configured separately. Reports default to preview only. If delivery is specifically enabled, Telegram receives aggregate metrics and service alerts for the approved private owner chat. Delivery requires that chat’s ID. Public channels are excluded. Telegram processes bot messages as part of its service.

## Retention and effects of deletion

| Records | Cleanup rule |
| --- | --- |
| Raw events and dashboard audit records | Cleanup threshold of 90 days. |
| Installation record, first and last event times, version and deletion key hash | While active, then for 90 days after the last event. Earlier deletion is available on request. |
| Daily summaries, website counters and GitHub snapshots | Up to 24 months. Stored aggregates contain no installation IDs. They may remain after an installation is deleted. |
| Revocation marker after deletion | A server-derived code with no original events is retained for 120 days to reject late uploads. |
| Backups of the active database | Daily. Rotation retains up to seven recent backups no older than seven days. |

A background job runs cleanup daily. An interruption can delay cleanup and backup rotation. Deletion does not rewrite existing backups. Restoring a backup requires applying up-to-date deletion records. Previously exported summaries and delivered messages are not recalled automatically. The table covers PlaySpace’s analytics database. External services set their own retention periods for technical logs.

## Questions about your data

If you cannot change a preference or delete data, message [@PlaySpaceSupport_bot](https://t.me/PlaySpaceSupport_bot) privately. Describe where the issue occurred, the launcher or browser version, and what happened. Keep your deletion key, profile files, sign-in links, and one-time codes private.
