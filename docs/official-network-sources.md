# Official network sources / 官方网络来源

[English](#english) | [简体中文](#简体中文)

## English

The source-controlled [official source policy](../crates/app-network/official-sources.json) defines the public assets and installer resources whose origins are verified as equivalent. Chinese interface requests prefer the listed official China origins; English requests prefer international origins, with the other region available for fallback. This is a language-based default preference, not location detection. Resources without a verified China equivalent retain their existing sources. The policy adds no static CDN IP override, paid accelerator, or third-party mirror. The inventory below also covers original-source and third-party integrations; inclusion does not mean a resource has a China CDN or passes through this policy.

Failed sources have a bounded cooldown. Among healthy equivalent sources, language preference comes before recent success; recent success only determines order within the same region. A prior international success therefore cannot indefinitely override the Chinese default. Changing language updates new requests and displayed media without restarting an ongoing installer. Public Workshop and news requests carry their own locale, so different LAN clients do not overwrite a shared language setting. A selected screenshot remains ahead of its fallback cover; regional ordering only applies to equivalent copies of the same resource.

The news panel keeps successful responses for ten minutes under separate game/language/count keys. Changing game or language starts the corresponding request without displaying the previous selection's state, and a failed read offers an explicit retry. News source preference does not translate publisher-authored announcements. Don't Starve Together world import and backup restore capture the request's interface language for the public Workshop metadata validation before preparing required Mods; assistant-initiated restore retains the language bound to its confirmed preview. Later language changes do not reroute that in-progress operation. These preferences do not change native SteamCMD content delivery.

| Resource | Configured delivery |
| --- | --- |
| ASTRONEER outbound IPv4 discovery | Before server updates, an empty `PublicIP` is resolved through `https://api.ipify.org` and, on recoverable failure, AWS's documented `https://checkip.amazonaws.com` service. Direct IPv4 HTTPS only, no proxy or redirects, one eight-second budget, 64-byte response limit and public-unicast validation. HTTP authorization, throttling, deferred retry and malformed responses stop discovery. An explicit address is retained. These queries do not verify inbound reachability or change the game's online registration requirements |
| Steam store images | Akamai, Fastly, and the official Steam China shared CDN; only the declared asset path prefixes |
| Steam description animations | WebM and MP4 under `/store_item_assets/steam/apps/` use the same verified shared CDN origins; image paths are not accepted as videos |
| Steam trailers | Akamai, Fastly, and the official Steam China video CDN; HLS manifests, child playlists and segments use the same source rules |
| Other catalog media | Existing original references, including Minecraft images at `store-images.s-microsoft.com` and trailers at `cdn.trailers.xboxservices.com`; resources outside the equivalence policy retain direct browser delivery without regional substitution |
| Workshop preview images | `images.steamusercontent.com` and `steamuserimages-a.akamaihd.net`; no verified China-specific UGC origin |
| Website Mod icons | ASA CurseForge avatars from `83374.media.forgecdn.net/avatars/` and Thunderstore icons from `ccdn.thunderstore.io/live/repository/icons/` or `gcdn.thunderstore.io/live/repository/icons/`; only declared image extensions, without query parameters. Each origin and image size/version retains its own cache identity; no equivalent origin is assumed |
| Anonymous Workshop search, localized details and item-type HTML | `steamcommunity.com` and the built-in Steam Akamai connection described below; two exact paths only, without a China-specific mirror |
| Public Workshop details, collections and Steam news | `api.steampowered.com` and `api.steamchina.com`, restricted to three exact read-only API paths and public parameters |
| Steam store full descriptions | Steam’s global catalog at `api.steampowered.com/IStoreBrowseService/GetItems/v1/` for both languages. AppDetails on `store.steampowered.com` provides bounded recovery |
| Steam review summaries | International `store.steampowered.com/appreviews/`; no verified China equivalent |
| SteamCMD Windows bootstrap ZIP | The exact installer URLs at Steam Akamai, Steam Fastly, and `media.steampowered.com`; the last URL has a different path |
| Managed SteamCMD initialization and self-update | Valve's signed win64 manifest and versioned packages at `client-update.steamstatic.com`, Fastly, Akamai, and the Steam media host; packages are size/SHA-256 checked before native SteamCMD applies them |
| Minecraft version metadata | `piston-meta.mojang.com` and `launchermeta.mojang.com`; version details must match the manifest's SHA-1 and selected version ID |
| Minecraft server objects | `piston-data.mojang.com` and `launcher.mojang.com`; upstream SHA-1 and declared size are checked before publication |
| Java prerequisite | Adoptium API, with the official Adoptium GitHub release API as metadata fallback for the same required Java major; Windows x64 HotSpot JRE GA identity, size and SHA-256 are mandatory. The ZIP still comes from the selected official GitHub release, not an independent China CDN |
| Minecraft Bedrock server archive | The Windows ZIP comes from the [official Bedrock download](https://www.minecraft.net/en-us/download/server/bedrock) on `www.minecraft.net`. The module pins the exact versioned URL, size and SHA-256. |
| Terraria server archive | The [publisher URL](https://terraria.org/api/download/pc-dedicated-server/terraria-server-1462.zip) and its [www alias](https://www.terraria.org/api/download/pc-dedicated-server/terraria-server-1462.zip) were verified against the same 1.4.6.2 archive. The two names may share infrastructure. Only these exact URLs are interchangeable. |
| RimWorld Together server archive | The module's pinned release URL, size and SHA-256. Retries use the same upstream release. |
| Terraria mod server (tModLoader) | Hosts set to mainland China try GH-Proxy first. Other regions try GitHub Releases first. Each can fall back to the other. Both must match the size and SHA-256 of the same pinned release before extraction. GH-Proxy is an independent accelerator with global nodes. The required .NET runtime comes from Microsoft. [Upstream release](https://github.com/tModLoader/tModLoader/releases/tag/v2026.10.3.1) · [GH-Proxy documentation](https://gh-proxy.com/docs/github-accelerator) |
| Modrinth and Thunderstore metadata and packages | The original provider APIs and their actual package URLs, with bounded retries; Modrinth verifies the metadata's byte size and SHA-512 (SHA-1 only when SHA-512 is absent); no verified alternate source |
| Valheim and V Rising BepInEx loaders | The [pinned profiles](../apps/desktop/src-tauri/assets/mod-loaders/) identify packages on Thunderstore’s official CDN at `ccdn.thunderstore.io/live/repository/packages/`. The archive size and SHA-256 must match before extraction. |
| Nexus Mods | Desktop website import reads the verified official project page and lets the user complete the site's normal login and manual download flow. Public project images under `staticdelivery.nexusmods.com/mods/` use the image cache without source substitution; author avatars and signed package URLs are outside the media policy. In-app API downloads remain unavailable; existing local file import remains supported |
| CurseForge project resolution | The desktop reads the official `www.curseforge.com/ark-survival-ascended/mods/` page in its bounded browser session, verifies the canonical project identity, and extracts public project metadata; no API key, third-party resolver or source substitution |
| ARK Server API extension preparation | Pinned ASE/ASA release archives in LanGame's GitCode release mirror and the extension maintainers' GitHub repositories; Chinese requests prefer GitCode, English requests prefer upstream, with bounded fallback. Archive size, SHA-256 and expected payload remain mandatory |
| ASA extension offset cache | Explicit preparation selects an executable-bound cache. Chinese requests prefer the reviewed GitCode mirror; international requests prefer the maintainer services at `cdn.pelayori.com`, `cdn.shadowhunter.co.za` and `cdn.shadowhunter-systems.co.za`. Known executables require the reviewed archive size and SHA-256 on every route; unknown executables use only the maintainer services. These third-party services are not Valve or the game's official CDN |
| Local knowledge embedding model | IBM Granite's pinned Hugging Face checkpoint and the explicitly allowed Hugging Face delivery hosts; file size/SHA-256, bounded retries and cancellation; no China-specific replacement model or mirror |
| Official knowledge synchronization | The reviewed publisher documentation sources and their approved paths, including scoped publisher help-center APIs; source, redirect and public-address checks remain enforced; no locale-based origin replacement |
| Remote AI and local model providers | The operator's configured endpoint; requests remain with that provider, and loopback endpoints bypass HTTP proxies; no CDN substitution or cross-origin redirect of credentials/context |
| Application updates | Disabled by default. Releases can check GitHub directly or first query `langame.cn/updates/server-manager/latest.json`. The regional service selects the project's GitCode attachment for APNIC CN source addresses and GitHub for others. The updater can fall back to GitHub and then `gh-proxy.org`. Every installer must pass signature verification. |
| WebView2 prerequisite during desktop installation | The default Tauri/NSIS `embedBootstrapper` package reuses installed WebView2 or runs the embedded Microsoft bootstrapper to download a missing runtime from Microsoft. The build acquires the bootstrapper from `https://go.microsoft.com/fwlink/p/?LinkId=2124703`. The separate `x64-offline-setup.exe` uses `offlineInstaller` and embeds Microsoft's Evergreen x64 standalone installer for disconnected installation. Neither mode uses a third-party runtime mirror; see the [release guide](desktop-release.md#webview2-delivery) |
| Steam game-server and Workshop content | SteamCMD's native SteamPipe/Workshop delivery; bootstrap URL alternatives do not replace the content protocol |
| Game-server control, LAN management and discovery | Instance endpoints, the authenticated LAN management service and local discovery protocols; these are not public interchangeable CDN resources |
| Websites opened in the system browser | The requested Steam, mod-provider, release or documentation website; browser routing remains under the user's environment |

Steam and Steam China serve different catalogs. StoreBrowse, storefront, account, login and review requests never switch catalogs. CurseForge project-page resolution remains a browser operation and receives no source substitution. Local game-control endpoints, user-configured AI providers, authenticated services and externally opened websites are not redirected. Application update endpoints and signature verification remain owned by the updater configuration; this policy does not add an update endpoint.

The [application updater](../apps/desktop/src-tauri/src/app_updates/sources.rs) and [update service](../deploy/desktop-updates/README.md) define a separate delivery path. The website serves only the small manifest. Installers and signature attachments come from the release hosts. Regional selection uses the requesting IP's APNIC allocation, independently of interface language. Downloads accept only the exact project, version and installer URLs supported by the updater. GitCode hosts the project's published release copy. The updater uses the third-party proxy `gh-proxy.org` only as a fallback for GitHub. An empty endpoint configuration remains disabled.

The [ARK extension installer](../apps/desktop/src-tauri/src/ark_tools_install.rs), [model downloader](../crates/app-knowledge/src/embedding_download.rs), [knowledge fetcher](../crates/app-knowledge/src/fetch.rs), [AI endpoint policy](../apps/desktop/src-tauri/src/assistant_http_client.rs), [desktop configuration](../apps/desktop/src-tauri/tauri.conf.json) and [release guide](desktop-release.md) define their respective routes. Third-party server processes may also contact their own account, master-server, telemetry or mod services; LanGame's public-source policy does not redirect those processes. A successful media or metadata request does not prove that game authentication, package acquisition or an extension's later downloads will succeed.

ARK framework delivery uses the [fixed dependency inventory](../modules/ark-tools/dependencies.json) shared with the [mirror publisher](../scripts/publish_ark_tools_dependencies.py). Its separate GitCode prerequisite release does not change the desktop update feed. Each connection has a 10-second timeout. Each source has up to 90 seconds to return response headers, including retries. Once the download starts, it can continue past three minutes as long as data keeps arriving. A read times out after 30 seconds without data. The installer reports the active source, actual bytes, verification and publication stages. An incomplete or checksum-invalid response is discarded before fallback; authentication/throttling responses and explicit retry windows stop the request.

ASA symbol caches use a separate [reviewed inventory](../modules/ark-tools/symbol-caches.json) and [publisher](../scripts/publish_ark_symbol_cache.py). The original ZIP for build 26564816 is available from the reviewed mirror. Explicit preparation selects sources through `SourcePreference` and uses the same connection, header and read timeouts as the framework download. Unknown executables do not use a generated mirror URL. Executable binding, archive size and members, both native maps and atomic generation selection are checked alongside the ZIP hash; failure preserves the previous cache. Startup and status checks do not download symbols. The content-addressed symbol release remains `pre` and does not promote the desktop application; see the [publication record](../modules/ark-tools/symbols-publication-2026-11-12.json) for anonymous download verification.

Build and catalog-maintenance traffic is separate from the installed application's runtime. Rust/npm dependency acquisition follows the repository's toolchain and lock files. The [ONNX Runtime build input](../crates/app-knowledge/runtime_build.rs) uses Microsoft’s pinned NuGet package from api.nuget.org with SHA-256 and size verification; a verified local archive can be supplied through `LANGAME_ORT_ARCHIVE`. The resulting runtime libraries are bundled, so end users do not repeat this build download. The [Rust license generator](../scripts/generate_rust_third_party_licenses.py) may retrieve missing checksum-locked crate archives from `static.crates.io`. [Catalog generation](../scripts/fetch_module_store_data.py) fetches its declared Steam inputs during maintenance; neither generator runs as an implicit startup network check. Build traffic, explicit source-audit probes and the WebView2 bootstrapper are outside the runtime source policy.

The global StoreBrowse request uses one positive 32-bit App ID, `schinese` with `CN` or `english` with `US`, and `include_full_description: true`. The response must contain exactly one visible, successful application with both `id` and `appid` matching the request. Conversion to escaped HTML preserves images and looping videos for the existing sanitizer and regional media loader.

StoreBrowse gets up to eight seconds of a 16-second budget. Missing copy or a recoverable transport, parsing or identity error can trigger AppDetails on the same global store. AppDetails checks `steam_appid` and may include publisher-supplied review quotes. An alternate language keeps the same country code. HTTP 401, 403 or 429, explicit retry deferrals and unavailable or hidden items stop the operation.

On 2026-12-14, read-only requests for Don't Starve Together, Palworld, Valheim, Project Zomboid and Factorio in both languages returned ten visible descriptions from the global API. Steam China returned `success=15`, `visible=false` and no description for all ten requests. Run `live_global_full_descriptions_resolve_in_both_languages` to verify the production request, identity checks and renderer. Set `LANGAME_STORY_PROBE_FILE` to an absolute path outside the repository to capture HTML for the browser media probe.

Successful descriptions are cached for ten minutes within the current frontend session, separately by game and requested language. Sanitized successful HTML also has a bounded, per-browser IndexedDB snapshot cache: at most 64 entries, 256 KiB of HTML per entry and 4 MiB of HTML in total; snapshots older than thirty days are not reused. On a failed or empty live read, a matching snapshot can supply the description with its saved time, an explicit historical-content notice and a retry action. No matching snapshot means the bundled local overview remains available. Failed or empty reads never erase a valid snapshot or update its saved time, and never become successful cache entries; storage denial, corruption or timeout does not prevent live requests or the local overview. This HTML cache is separate from the persistent media cache below and does not guarantee that its referenced images or videos remain available offline.

The description remains rich HTML, including images, GIFs and inline looping videos. Steam currently delivers many apparent GIFs as alternate WebM/MP4 `<source>` elements on its shared asset hosts. Sanitization retains their media types; playback preserves the declared format alternatives and tries another format when decoding fails, while CDN failures retain bounded same-resource fallback. HTML `muted` must be applied to the video property before autoplay. The optional `library-story-live-browser.test.cjs` probe reads descriptions through the selected running Windows service (`LANGAME_STEAM_RUNTIME_PID`) and verifies real image decoding and advancing video playback in Chromium under the desktop CSP. Its standalone browser uses direct CDN delivery; it does not expose or claim to verify the desktop's private cache protocol.

### Workshop HTML routing and connection failures

Public Workshop pages request gzip compression. Both the transferred and decompressed bodies are limited to 8 MiB. Archive downloads and byte ranges keep their original representation.

Batch and individual lookups share the same 45-second limit. The metadata API has up to 30 seconds to return the requested records. Type checks use the remaining time in selection order, followed by collection members. If type checks time out, verified results remain available and unverified items cannot be installed.

Anonymous Workshop search, localized details and item-type lookup use a built-in connection to Steam's Akamai endpoint as well as the Community origin. For the CDN candidate, the HTTPS URL and TLS SNI use `steamcommunity-a.akamaihd.net`, while the HTTP `Host` header remains `steamcommunity.com`. Certificate and hostname validation remain enabled for the HTTPS destination. Chinese requests try the CDN candidate first; English requests try the Community origin first. Fallback is finite and shares a 20-second total request budget and an 8 MiB response limit. This CDN route is not a China-specific mirror and does not guarantee availability on every network.

Community reads share one in-flight request across browsing and item verification. Concurrent verification of the same item shares its result, and verified types retain the bounded 15-minute cache. A 429 pauses both Community connections; a server `Retry-After` (seconds or HTTP date) determines the wait, with a 60-second local cooldown when no usable value is supplied. No automatic retry is scheduled. A failed item-type lookup retains public metadata as `unverified` / `unknown`, without authorizing a download or misclassifying the item as a guide. Other successfully verified items remain usable. Warnings and retry actions appear in the desktop's bottom activity bar.

These requests contact Steam's public services and its Akamai connection, without passing through a LanGame CDN. The metadata API can return HTTP 200 without a content type while the Community page returns HTTP 429; the item then remains pending verification. During a shared cooldown, another warning can be returned locally without sending another HTTP request. A later verified Mod catalog result for the same game clears an older root-item verification failure; collection-member verification still requires its own evidence.

Workshop warnings show one short summary of the impact with a retry action. A shared rate limit groups item verification and selected-language fallback into one notice; the original-text hint remains visible. Item IDs, service origins, HTTP status, retry windows and original payloads are available in the activity bar's message-details panel. Changes to item counts or retry diagnostics do not reopen a dismissed summary.

Item details request public API metadata and the selected-language Community page concurrently. When metadata succeeds but the page fails its network, parsing or identity checks, the details retain the API's original title, description and collection members. A visible warning identifies the text as the author's original content and offers a retry; a successful retry replaces it with localized content and clears the warning. That failed details request does not issue additional Community type lookups for the root item or its members. Only authoritative API/collection evidence or an existing valid type cache can establish their types: otherwise they remain unverified and cannot be downloaded. A missing or private item keeps the API's unavailable status even when a page response exists.

Searching an exact item ID or Steam item URL retains an unverified result when the public API confirms that it belongs to the selected game but Community type verification is unavailable. It is shown as pending verification, not as an empty search or an installable Mod. Confirmed other-game items, guides and items outside the selected Mod/collection category remain excluded.

The desktop workbench shares concurrent reads of the same item and language, and reuses up to 32 successfully verified individual Mod detail responses for 60 seconds. Collections still refresh their membership. Failures, unverified results and localization fallbacks are not cached as successful details. The explicit retry action invalidates both cached and pending entries before requesting fresh details. Changing the instance or module clears this cache; actual download validation remains fresh.

These two HTML connections have a separate, fixed-size failure cache. A failure eligible for source fallback puts that connection behind the other for 60 seconds, before applying the current request's language preference. Both connections remain available; equal health or an expired cooldown restores the language order. An HTTP 200 alone does not clear a failure because the caller must still validate the Workshop content. Authentication, throttling and deferred-retry responses neither switch connections nor create a cooldown that would bypass the same restriction on the next request.

The route is restricted to anonymous `GET` requests on two exact paths. `/workshop/browse/` accepts only `appid`, `section`, `browsesort`, `actualsort`, `p`, `numperpage`, `l`, `days` and `searchtext`; `/sharedfiles/filedetails/` accepts only `id` and `l`. Requests with authentication, cookies, unapproved parameters or other paths are not eligible. Redirects are disabled. The application does not modify system hosts, install certificates, pin CDN IP addresses, or introduce a third-party proxy. HTTP 401, 403, 429 and deferred `Retry-After` windows do not trigger a different source attempt.

Don't Starve Together Workshop browsing uses `/workshop/browse/`. Public item and collection metadata still use the two approved API origins. When the details API omits content type and no authoritative cached evidence exists, `/sharedfiles/filedetails/` supplies the type evidence needed to distinguish a Mod from a guide or other shared content. Entering an item ID can therefore still require a Community HTML response through either connection. This HTML route is independent of SteamCMD initialization and does not replace native SteamPipe/Workshop delivery for game-server packages or Mod payloads. Successful HTML lookup does not prove that those downloads or installation can complete.

The official [QueryFiles API](https://partner.steamgames.com/doc/webapi/IPublishedFileService#QueryFiles) requires a Steam Web API key; it is not an anonymous replacement for HTML search. Search results must contain a recognizable server-rendered catalog for the requested game; the parser preserves its ordered items rather than collecting arbitrary page links. Item-type evidence must identify the exact requested item. Login pages, challenges, guides, mismatched games and unrecognized HTML must not become installable Mods merely because the HTTP status is 200.

On the affected Windows computer, these read-only probes distinguish the relevant routes without installing anything:

```powershell
curl.exe --noproxy "*" --connect-timeout 8 --max-time 20 --silent --show-error --output NUL --write-out "SteamCMD HTTP %{http_code}\n" "https://client-update.steamstatic.com/steam_cmd_win64"
curl.exe --noproxy "*" --connect-timeout 8 --max-time 20 --silent --show-error --output NUL --write-out "Workshop browse HTTP %{http_code}\n" "https://steamcommunity.com/workshop/browse/?appid=322330&l=english"
curl.exe --noproxy "*" --connect-timeout 8 --max-time 20 --max-filesize 8388608 --silent --show-error --header "Host: steamcommunity.com" --output NUL --write-out "Workshop CDN browse HTTP %{http_code}\n" "https://steamcommunity-a.akamaihd.net/workshop/browse/?appid=322330&section=readytouseitems&browsesort=trend&actualsort=trend&p=1&numperpage=30&l=schinese&days=7"
curl.exe --noproxy "*" --connect-timeout 8 --max-time 20 --max-filesize 8388608 --silent --show-error --header "Host: steamcommunity.com" --output NUL --write-out "Workshop CDN item type HTTP %{http_code}\n" "https://steamcommunity-a.akamaihd.net/sharedfiles/filedetails/?id=378160973&l=english"
curl.exe --noproxy "*" --connect-timeout 8 --max-time 20 --silent --show-error --output NUL --write-out "China metadata HTTP %{http_code}\n" --data "itemcount=1&publishedfileids%5B0%5D=378160973" "https://api.steamchina.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/"
curl.exe --noproxy "*" --connect-timeout 8 --max-time 20 --silent --show-error --output NUL --write-out "International metadata HTTP %{http_code}\n" --data "itemcount=1&publishedfileids%5B0%5D=378160973" "https://api.steampowered.com/ISteamRemoteStorage/GetPublishedFileDetails/v1/"
```

`--noproxy "*"` disables curl's HTTP proxy use for the probe; it does not disable a VPN or change system settings. Repeat without that option to compare the proxy environment. HTTP 200 proves an HTTP response, not a successful Mod lookup or installation. Inspecting a saved response must confirm the search page's `window.SSR.renderContext` catalog and the requested game, or native item-type metadata such as `PublishedFileAward` for the exact requested ID; never execute page scripts to extract evidence. Preserve the failing stage, hostname and error category when reporting a problem; never include account credentials, proxy passwords or management tokens.

### Failure and data handling

Image candidates have bounded load time and end at the existing placeholder if all fail. Video loaders own cancellation and never combine partial responses from different sources. HLS uses the actual successful URL as the base for relative child resources. Public HTTP reads have a total time budget, response-size limits and finite retries. HTTP 401, 403, 429 and deferred retry windows do not trigger another source attempt. Signed URLs, credential headers, unknown public parameters and unrelated paths are not transferred to an alternate origin.

Installer metadata reads share a 45-second budget across headers, bodies, validation and source fallback. Metadata and file downloads reserve time for each remaining candidate. A source timeout can trigger a switch. Cancellation or expiry of the overall deadline ends the operation. Pending writes finish before cleanup.

For archives such as Terraria with a pinned size and SHA-256, approved mirrors can resume an interrupted download in the same installation. If a slow server supports byte ranges and supplies a version identifier, the manager can fetch up to eight ranges at once. It checks each range and version, writes contiguous data in order and verifies the entire archive before extraction. Incompatible responses fall back to a single stream. A failed digest invalidates the combined data.

Install downloads use unique temporary files, bounded streaming, and the existing verification and publication/rollback transactions. A restart truncates the temporary file before receiving a fresh complete response. A failed or cancelled download cannot publish a partial package. Archive contents still must pass the module's executable check. A source's presence in the policy does not promise that every resource or region is available or faster.

Archive modules can declare `[install.download_integrity_windows]` with a 64-digit hexadecimal `sha256` and a positive byte `size`. Both fields are required when the table is present; update them together with the pinned release URL. A mismatch rejects the download before extraction and leaves existing installation data intact. Minecraft Bedrock, Terraria and RimWorld Together currently pin both fields. Sources without a digest, including Thunderstore package metadata, retain their existing bounded download and installation checks without claiming digest verification.

Instance startup also prepares required runtimes. Minecraft reuses the bundled Temurin JRE when its recorded archive digest matches Adoptium’s current SHA-256 and the runtime passes the Java version check. A new download is verified against both size and SHA-256. Framework-dependent .NET uses Microsoft's `builds.dotnet.microsoft.com/dotnet/release-metadata/<channel>/releases.json` and `dotnetcli.blob.core.windows.net` metadata with the package SHA-512 checked before extraction. If the versioned runtime ZIP stalls on Microsoft's CDN, the downloader tries the same path on Microsoft's Blob Storage within the original deadline. Both sources must match the same SHA-512. Windows runtime installers come only from an allowlisted Microsoft Download Center / Visual C++ catalog (`download.microsoft.com`, `download.visualstudio.microsoft.com`, and `aka.ms/vc14/`). Microsoft Authenticode verification is required before execution, and XNA additionally pins SHA-256. The manager caches the rolling VC++ installer for 24 hours. When all required DLLs already load, the update download has a 60-second budget. After a timeout or network outage, startup continues only if the DLLs still load. Missing dependencies require installation. When the required DLLs load, an automatic upgrade requires a known installed version and a newer signed package. If a game-local DLL cannot be verified, startup identifies the file that needs attention. No runtime installer is selected from arbitrary game scripts. Offline reuse requires a successful installed-runtime probe and an explicit startup-log message; missing environments cannot bypass preparation.

Store catalog generation accepts HLS playlists or native MP4/WebM trailer files. It prefers HLS and selects a native file when HLS is unavailable; DASH-only entries are excluded. Unsupported entries do not consume the catalog's playable-trailer limit.

### Persistent media cache

The source registry and cache policy verify network origins and delivery behavior; they do not grant copyright permission. Display, caching, LAN delivery and redistribution require a basis under the relevant publisher's terms. See [third-party distribution boundaries](../THIRD_PARTY_NOTICES.md#distribution-boundaries). Runtime cache contents are not source or installer inputs.

Verified public images and videos use persistent caches under the application data directory: `cache/media` for the desktop adapter and `cache/media-service` for the runtime service. For new users, the base is `LanGame/app-data/ServerManager/<local-user-directory-id>` on the saved data drive; existing users retain their previous application data directory without automatic migration. See [data locations](desktop-release.md#data-locations-and-uninstallation). This media cache is separate from WebView's Windows profile and browser cache. Equivalent CDN origins share a key within a cache; the asset path and approved query parameters, including content versions and UGC transformations, remain part of that key. Changing interface language or restarting the application does not discard cached media. Changed asset URLs or version parameters create new entries.

Fresh hits require no upstream request. Cache freshness follows the origin's cache headers, defaults to seven days when unspecified, and is capped at thirty days. Expired objects use ETag or Last-Modified validation where available; an unchanged response renews the existing bytes. `no-store`, private responses and `Vary: *` are not persisted. A complete stale object may be used on a transport outage only when its cache directives allow it. This cache does not decide whether a publisher's change is a “major update.”

The cache holds up to 2 GiB of media payload and 4,096 entries, with an index limited to 8 MiB and temporary atomic publication requiring up to 16 MiB extra. Least recently used entries are removed from its dedicated, marked directory. Content hashes protect stored objects; temporary files are published atomically. Disk work runs outside the async executor, and accesses are coalesced per resource. Warm hits do not wait for network download slots. Native video uses 1 MiB blocks for Range playback and seeking. HLS explicit byte ranges are returned in full, up to 16 MiB, with the original remote playlist base preserved. Missing blocks require a strong ETag and remain pinned to one source; each native playback lease also retains its accepted source, ETag and total length independently of disk eviction. A representation change restarts playback instead of combining versions. Native no-store ranges, ranges without a strong ETag, full objects over 16 MiB and unsupported media use the existing bounded direct-source path.

The desktop uses an asynchronous `lgsm-media` protocol. Authenticated LAN clients register short-lived opaque media references and reuse the host's disk cache; management tokens never appear in media URLs. Media transfer has separate bounded admission so it does not occupy management request workers. The local adapter disables browser HTTP caching because the persistent cache owns validation. Pure frontend preview mode and sources outside the verified policy retain their original browser delivery.

The shared [media request policy](../crates/app-network/media-request-policy.json) gives a cache request a 20-second backend budget, including resource-lock and worker-admission waits, source fallback and cache storage. Images, posters, textures and native video allow this budget plus eight seconds for client delivery, for a maximum of 28 seconds per cache-proxy request. Direct-source attempts retain their eight-second limit. HLS preserves a caller's shorter direct timeout and adds only the backend budget when using the cache proxy, up to 28 seconds. Explicit failures fall back immediately; successful or cancelled requests clear their timers.

### Evidence and maintenance

The initial mapping was checked on 2026-09-13 against the [international Steam store](https://store.steampowered.com/app/322330/) and [Steam China](https://store.steamchina.com/) native page configuration, then with matching-resource responses. Three SteamCMD URLs returned identical 774,825-byte ZIPs and SHA-256 `7669b170dee42db8ee2273775ed7dfb2d173bdba1b849f70d2c7b379290bce13`; this is verification evidence, not a permanent version pin. Steam video manifests matched byte for byte, and China child-playlist/segment responses supported CORS and byte ranges. The three public API sample responses matched byte for byte. Publisher-authenticated APIs are outside that evidence; see [Steam Web API boundaries](https://partner.steamgames.com/doc/webapi_overview) and [Steam China](https://partner.steamgames.com/doc/store/china).

The Workshop CDN/Host connection method was investigated using the third-party [Steam Community Caddy configuration](https://github.com/linuxjinjin/steam-community/blob/main/steamcommunity_302.caddy.json) and [Steamcommunity 302 documentation](https://www.dogfight360.com/blog/knowledge-base/steamcommunity_302_13_manual/). These are method references, not Valve documentation or a supported-API guarantee. On 2026-09-21, read-only requests from a Windows host without a VPN returned HTTP 200 with the Workshop server-rendered catalog and item-type evidence through this CDN connection using normal TLS validation. Those samples establish the tested paths and content, not universal regional availability. LanGame implements only the bounded anonymous reads described above and does not install or run either reference tool.

Java metadata fallback reads only the public [Adoptium Temurin repositories](https://github.com/adoptium) and requires the [release asset SHA-256 digest](https://docs.github.com/en/rest/releases/assets) before accepting a package. The fallback can select a newer GA patch of the same required major while Adoptium indexing catches up; it cannot select a different major, early-access build, architecture or Java distribution.

The model downloader follows a fixed allowlist of HTTPS delivery hosts from Hugging Face's [official domain metadata](https://huggingface.co/.well-known/meta.json), including its declared AWS, GCP and LFS hosts. It follows the upstream redirect for the pinned object rather than constructing cross-region URLs. Header requests share the normal bounded retry policy; 401/403/429 and deferred retry responses do not restart the outer body-download loop. Completed files retain their pinned size/SHA-256 checks. The `huggingface.cn` and `hf.co` aliases redirect back to the same Hub delivery path in the checked samples and are not configured as independent mirrors.

Minecraft sources follow [Mojang's server download](https://www.minecraft.net/en-us/download/server) and version manifest. Java follows [Adoptium's API contract](https://github.com/adoptium/api.adoptium.net/blob/main/docs/cookbook.adoc). Mod packages use [Modrinth's version metadata](https://docs.modrinth.com/api/operations/getversions/) and [Thunderstore's publisher-maintained API implementation](https://github.com/thunderstore-io/Thunderstore).

Before adding or changing a group, establish publisher ownership, verify the same object and path semantics, and update the policy tests. Do not infer origin equivalence from a domain name alone. Keep automatic tests on controlled fixtures: source failures, body interruption, throttling, size/hash mismatch, cancellation, and successful fallback. Live availability checks are explicit diagnostics, not startup work or unconditional tests.

## 简体中文

来源清单与缓存策略核验网络来源和传输行为，不授予版权使用许可。展示、缓存、局域网提供及再分发须有相应发布者条款依据，见[第三方分发边界](../THIRD_PARTY_NOTICES.md#分发边界)。运行时缓存不作为源码或安装包输入。

已核实来源的图片、视频接入持久缓存：桌面适配器使用应用数据目录下的 `cache/media`，运行服务使用 `cache/media-service`。新用户的基础目录为已选数据盘上的 `LanGame/app-data/ServerManager/<本机用户的目录ID>`；已有用户保留原应用数据目录，不自动迁移，详见[数据位置说明](desktop-release.md#数据位置与卸载)。此媒体缓存与 WebView 的 Windows 配置和浏览器缓存分开。在同一缓存内，相同资源的国内外 CDN 共用副本；重启、切换语言不清空缓存。资源路径、内容版本和图片变换参数参与缓存标识，地址或版本改变后下载新资源。

新鲜缓存直接读取本地，不请求上游。有效期遵循官方缓存头，未声明时默认七天，最长三十天；到期优先用 ETag 或 Last-Modified 检查变化，未变化则继续复用原文件。官方要求禁止保存、私有响应或 `Vary: *` 时不落盘。网络传输故障时，只在缓存指令允许且内容完整的情况下使用过期副本，不依靠猜测“是否大更新”决定刷新。

媒体正文缓存上限为 2 GiB、4,096 个资源，索引最多 8 MiB，原子发布时另需最多 16 MiB 临时空间；满后清理较久未使用的条目，只操作有归属标记的专用目录。文件校验内容哈希并原子发布，磁盘操作在工作线程执行，同资源并发请求合并；本地命中不等待网络下载名额。普通视频按 1 MiB 分块，支持边播边缓存和拖动；HLS 显式字节范围完整返回，上限 16 MiB。分块要求强 ETag 并固定来源；每次普通视频播放还独立保留来源、ETag 与总长度，不受磁盘淘汰影响，检测变化后重新加载。禁止缓存的普通视频、缺少强 ETag 的分块、超过 16 MiB 的整对象及不支持的媒体保留现有直连路径。

桌面和局域网客户端都复用宿主的媒体缓存。局域网媒体使用已认证接口登记的不透明短期引用，管理令牌不写进图片或视频地址；媒体传输独立限流，不占管理请求的处理线程。纯前端预览和官方来源清单外的资源继续使用浏览器原有加载方式。

共用的[媒体请求策略](../crates/app-network/media-request-policy.json)为缓存请求提供 20 秒后端总预算，涵盖资源锁、工作名额等待、候选源回退与缓存存储。图片、封面、纹理及原生视频在客户端另外保留 8 秒传输时间，每次缓存代理请求最多 28 秒；直连候选仍为每源 8 秒。HLS 保留调用方更短的直连超时，仅缓存代理请求追加后端预算，上限同样为 28 秒。明确失败立即回退，不必等满超时；成功和取消均清理计时器。

[官方来源清单](../crates/app-network/official-sources.json)定义了已核实等价来源的公共素材与安装资源。同一资源只有经过核实才允许切换域名；中文界面优先清单中已核实的国内官方源，英文界面优先国际官方源，另一地区作为备用。这是根据语言设置默认偏好，不是检测所在地。没有国内等价源的资源继续使用现有来源，不固定 CDN IP，也不加入付费加速器或第三方镜像。下表同时覆盖原站与第三方集成；列入表中不代表拥有国内 CDN，也不代表经过该换源策略。

失败的来源会暂时冷却；其余候选先按语言偏好排序，再在同一地区优先复用近期成功的来源，避免历史国际成功记录长期压过中文的国内默认。切换语言后，新请求与当前媒体使用新顺序，正在安装的任务不会因此重启。工坊与新闻请求各自携带语言，局域网不同客户端互不覆盖偏好。截图始终优先于备用封面，仅同一资源的等价地址参与地区排序。

资讯面板将成功结果按游戏、语言和条数分别缓存十分钟；切换游戏或语言后发起对应请求，不显示上一选择的状态，读取失败时提供明确的重试入口。资讯来源偏好不会翻译发布者撰写的公告。饥荒联机版导入世界和恢复备份会捕获本次请求的界面语言，用于准备所需 Mod 前的公开工坊元数据校验；助手发起的恢复沿用已确认预览绑定的语言。随后切换界面语言不改写正在执行的操作，也不改变 SteamCMD 原生内容下载协议。

| 资源 | 已接入方式 |
| --- | --- |
| Steam 商店图片 | Akamai、Fastly、蒸汽平台官方国内图片 CDN，仅匹配已声明的资源路径 |
| Steam 简介动图 | `/store_item_assets/steam/apps/` 下的 WebM、MP4 使用同一组已核实的国内外共享 CDN；图片路径不作为视频接受 |
| Steam 视频 | Akamai、Fastly、蒸汽平台官方国内视频 CDN，覆盖 HLS 主清单、子清单与分片 |
| 其他目录媒体 | 保留已有原始引用，包括 `store-images.s-microsoft.com` 的 Minecraft 图片及 `cdn.trailers.xboxservices.com` 的预告片；等价来源策略以外的资源由浏览器直连，不按地区换源 |
| 工坊预览图 | Steam UGC 原域名与官方 Akamai 域名，未确认国内 UGC 专用等价源 |
| 网站 Mod 图标 | ASA CurseForge 的 `83374.media.forgecdn.net/avatars/` 与 Thunderstore 的 `ccdn.thunderstore.io/live/repository/icons/`、`gcdn.thunderstore.io/live/repository/icons/`；仅允许声明的图片后缀，不接受查询参数。不同来源、图片尺寸和版本分别缓存，不假定 CDN 等价 |
| 匿名工坊搜索、本地化详情与条目类型网页 | Steam 社区原站与内置 Steam Akamai CDN 连接，仅限下文两个精确路径，不是国内专用镜像 |
| 工坊详情、集合、Steam 新闻 | 国际与中国官方 API，仅允许三个公开只读接口的精确路径和公开参数 |
| Steam 商店完整简介 | 中英文均访问 Steam 全球商店的 `api.steampowered.com/IStoreBrowseService/GetItems/v1/`。必要时在剩余时限内尝试 `store.steampowered.com` 的 AppDetails |
| Steam 评价摘要 | 国际 `store.steampowered.com/appreviews/` 接口，未确认国内等价接口 |
| SteamCMD 引导包 | Akamai、Fastly、Steam 媒体站的三个精确安装包地址，按各自真实路径请求 |
| 托管 SteamCMD 初始化与自身更新 | Valve 签名 win64 清单和版本包，使用 `client-update.steamstatic.com`、Fastly、Akamai、Steam 媒体站；下载包校验大小与 SHA-256，再由原生 SteamCMD 应用更新 |
| Minecraft 版本元数据 | `piston-meta.mojang.com` 与 `launchermeta.mojang.com`；版本详情校验清单 SHA-1 与所选版本 ID |
| Minecraft 服务器文件 | `piston-data.mojang.com` 与 `launcher.mojang.com`；发布前校验上游 SHA-1 和声明大小 |
| Java 前置 | 优先 Adoptium API，同一所需 Java 主版本的官方 Adoptium GitHub 发行 API 作为元数据备用；必须匹配 Windows x64 HotSpot JRE 正式版身份、大小及 SHA-256。ZIP 仍来自所选官方 GitHub 发行，不是独立国内 CDN |
| Minecraft 基岩版专服 | 通过 [Minecraft 官网](https://www.minecraft.net/en-us/download/server/bedrock)的 `www.minecraft.net` 获取 Windows ZIP，模块固定版本地址、字节数和 SHA-256。 |
| 泰拉瑞亚专服 | 已核对 [主站](https://terraria.org/api/download/pc-dedicated-server/terraria-server-1462.zip)与 [www 站点](https://www.terraria.org/api/download/pc-dedicated-server/terraria-server-1462.zip)的 1.4.6.2 归档，大小和 SHA-256 一致。仅这两个精确地址可互换，可能共用基础设施。 |
| RimWorld Together 专服 | 模块固定发行地址、字节数和 SHA-256，发生中断时从同一来源重试。 |
| 泰拉瑞亚模组服务端（tModLoader） | 宿主地区设为中国大陆时优先使用 GH-Proxy，其他地区优先使用 GitHub Releases。两条线路可以互相回退，下载后必须与同一官方发行包的字节数和 SHA-256 一致才解压。GH-Proxy 是使用全球节点的第三方加速服务。所需的 .NET 运行时从微软下载。[官方发行版](https://github.com/tModLoader/tModLoader/releases/tag/v2026.10.3.1) · [GH-Proxy 说明](https://gh-proxy.com/docs/github-accelerator) |
| Modrinth、Thunderstore 元数据与模组包 | 原提供方 API 及其返回的实际下载地址，采用有限重试；Modrinth 校验元数据声明的字节数与 SHA-512，仅缺少 SHA-512 时使用 SHA-1；未确认备用等价源 |
| Valheim 和 V Rising 的 BepInEx 加载器 | 根据[版本清单](../apps/desktop/src-tauri/assets/mod-loaders/)从 Thunderstore 官方分发地址 `ccdn.thunderstore.io/live/repository/packages/` 获取，解压前核对压缩包大小和 SHA-256。 |
| Nexus Mods | 桌面网站导入读取身份已核对的官方项目页，由用户完成网站正常登录和手动下载流程。`staticdelivery.nexusmods.com/mods/` 下公开项目图片复用图片缓存，不换源；作者头像和带签名的包下载地址不进入媒体策略。应用内 API 下载仍不可用，保留现有本地文件导入 |
| CurseForge 项目解析 | 桌面在有界浏览器会话中读取官方 `www.curseforge.com/ark-survival-ascended/mods/` 页面，核对 canonical 项目身份并提取公开元数据；不需要 API key、不经过第三方解析服务、不换源 |
| ARK Server API 扩展准备 | LanGame GitCode 发布镜像与扩展维护者 GitHub 仓库中的固定 ASE/ASA 发行包；中文请求优先 GitCode、英文请求优先上游，失败时有界回退；必须核验归档大小、SHA-256 和预期文件 |
| ASA 扩展偏移缓存 | 已审核 EXE 的缓存使用 LanGame GitCode 固定附件与 `cdn.pelayori.com`、`cdn.shadowhunter.co.za`、`cdn.shadowhunter-systems.co.za`；中文请求国内优先，英文请求先上游后国内，均校验同一审核 ZIP 的大小和 SHA-256。未知 EXE 仍仅查询原三个维护者 CDN。仅显式扩展准备发送服务器 EXE 的 SHA-256，不上传程序或本地路径；这些服务不是 Valve 或游戏官方 CDN |
| 本地知识库向量模型 | IBM Granite 固定 Hugging Face checkpoint 及明确允许的 Hugging Face 分发域名，核验文件大小与 SHA-256，支持有限重试和取消；不换成国内其他模型或镜像 |
| 官方知识库同步 | 已审核的发布方文档来源及允许路径，包括限定范围的发布方帮助中心 API；保留来源、重定向与公网地址校验，不按语言替换域名 |
| 远程 AI 与本地模型服务 | 操作者配置的端点，请求保持在该提供方，回环地址绕过 HTTP 代理；不换 CDN，也不跨来源重定向凭据或上下文 |
| 应用更新 | 默认关闭。发行版可直接查询 GitHub，也可优先查询 `langame.cn/updates/server-manager/latest.json`。地区服务为 APNIC CN 来源地址选择本项目的 GitCode 发行附件，其余选择 GitHub。更新器可依次回退到 GitHub 和 `gh-proxy.org`。所有安装包均须通过签名验证。 |
| 桌面安装时的 WebView2 前置 | 默认 Tauri/NSIS `embedBootstrapper` 小包复用已有 WebView2，缺少时由内嵌微软引导器从微软下载运行时；构建时从 `https://go.microsoft.com/fwlink/p/?LinkId=2124703` 获取引导器。独立 `x64-offline-setup.exe` 使用 `offlineInstaller` 内置微软 Evergreen x64 完整安装程序，支持断网安装。两种模式均不使用第三方运行时镜像，详见[发行指南](desktop-release.md#webview2-delivery) |
| Steam 服务端与工坊 MOD 文件 | 继续由 SteamCMD 原生内容协议下载；引导包 CDN 不用于替换游戏内容地址 |
| 游戏服务器控制、局域网管理与发现 | 实例端点、已认证的局域网管理服务及本地发现协议，不属于可互换的公共 CDN 资源 |
| 系统浏览器打开的网站 | 请求的 Steam、模组提供方、发行或文档网站，连接继续由用户的浏览器环境管理 |

Steam 全球商店与蒸汽平台的游戏目录不同。StoreBrowse、商店页面、账号、登录和评价请求均不跨目录切换。CurseForge 项目页面仍由浏览器解析，不做换源。局域网游戏控制、用户配置的 AI 服务、需要认证的接口和外部浏览器网站不做域名替换。应用更新地址与签名验证仍由现有更新配置负责，不自行新增发行地址。

[应用更新器](../apps/desktop/src-tauri/src/app_updates/sources.rs)和[更新服务](../deploy/desktop-updates/README.md)定义独立的分发路径。官网只提供小型清单，安装包和签名附件由发行托管站点提供。区域选择依据请求来源 IP 的 APNIC 分配信息，与界面语言无关。下载仅接受更新器支持的精确项目、版本和安装包地址。GitCode 托管本项目发布的发行副本。第三方代理 `gh-proxy.org` 仅作为 GitHub 的备用线路。更新地址为空时仍保持关闭。

[ARK 扩展安装器](../apps/desktop/src-tauri/src/ark_tools_install.rs)、[模型下载器](../crates/app-knowledge/src/embedding_download.rs)、[知识库抓取器](../crates/app-knowledge/src/fetch.rs)、[AI 端点策略](../apps/desktop/src-tauri/src/assistant_http_client.rs)、[桌面配置](../apps/desktop/src-tauri/tauri.conf.json)及[发行指南](desktop-release.md)分别定义各自的链路。第三方游戏服务端进程还可能访问自己的账号、主服务器、遥测或模组服务；LanGame 的公共来源策略不改写这些进程。媒体或元数据读取成功，不代表游戏认证、安装包获取或扩展后续下载也能成功。

ARK 框架下载与[镜像发布器](../scripts/publish_ark_tools_dependencies.py)共用[固定依赖清单](../modules/ark-tools/dependencies.json)。GitCode 中使用独立的依赖发行，不改动桌面更新清单。每次连接限时 10 秒，每个来源等待响应头及重试合计最多 90 秒。开始接收文件后，只要持续收到数据，传输就可以超过 3 分钟。连续 30 秒未收到数据才触发读取超时。安装界面显示当前来源、实际下载字节以及校验、安装阶段；不完整或校验失败的响应丢弃后再尝试备用源。鉴权、限流及服务器明确要求延后重试时停止请求。

ASA 符号缓存使用独立的[审核清单](../modules/ark-tools/symbol-caches.json)与[发布脚本](../scripts/publish_ark_symbol_cache.py)，当前已发布 build 26564816 对应的完整原始 ZIP。显式准备按 `SourcePreference` 选择来源，连接、等待响应头与读取数据的时限同 ARK 框架。国内镜像仅用于已审核的 EXE。完整 ZIP 哈希之外仍验证 EXE 绑定、归档尺寸和成员、两张原生映射及原子代际选择，失败不覆盖旧缓存。启动与状态检查不隐式联网。符号发行保持 `pre`，匿名回读证据见[发布记录](../modules/ark-tools/symbols-publication-2026-11-12.json)；它不属于桌面版本发布。

构建及目录维护联网与已安装应用的运行时分开：Rust/npm 依赖获取遵循仓库工具链与锁文件；[ONNX Runtime 构建输入](../crates/app-knowledge/runtime_build.rs)从 api.nuget.org 下载固定版本的微软官方 NuGet 包，并验证 SHA-256 和大小，也可通过 `LANGAME_ORT_ARCHIVE` 提供经过校验的本地归档。生成的运行时库随应用打包，终端用户不重复此构建下载。[Rust 许可证生成器](../scripts/generate_rust_third_party_licenses.py)可从 `static.crates.io` 补取受锁文件校验和约束的缺失 crate 归档；[目录生成器](../scripts/fetch_module_store_data.py)仅在维护时读取声明的 Steam 来源，二者都不作为隐式启动联网检查。构建流量、显式来源审计探针及 WebView2 引导程序均在运行时来源策略之外。

全球商店的 StoreBrowse 请求只包含一个正数 32 位 App ID、`schinese` 搭配 `CN` 或 `english` 搭配 `US` 的语言地区参数，以及 `include_full_description: true`。响应必须只有一个成功且可见的应用条目，`id` 和 `appid` 都要与请求一致。完整 BBCode 转成经过转义的 HTML，保留图片和循环视频，再由前端清洗并按地区选择媒体来源。

请求总时限为 16 秒，其中 StoreBrowse 最多用 8 秒。缺少正文或遇到可恢复的传输、解析或身份校验错误时，可在剩余时间内尝试全球商店的 AppDetails。该接口校验 `steam_appid`，可能附带发行方提供的媒体评价引文。尝试另一种语言时保留原地区。遇到 HTTP 401、403、429、服务端要求延后重试，或商品明确不可用、不可见时，立即停止。

2026-12-14 对饥荒联机版、幻兽帕鲁、英灵神殿、僵尸毁灭工程和异星工厂分别发起中英文只读请求，全球 API 的 10 次响应均返回可见的完整简介，蒸汽平台的 10 次响应均为 `success=15`、`visible=false` 且没有正文。运行 `live_global_full_descriptions_resolve_in_both_languages` 可验证实际请求、身份校验和渲染。将 `LANGAME_STORY_PROBE_FILE` 设为仓库外的绝对路径可保存真实 HTML，供浏览器媒体探针使用。

成功简介按游戏和请求语言在当前前端会话中缓存十分钟。清洗后的成功 HTML 另存入当前浏览器的有界 IndexedDB 快照：最多 64 条，每条 HTML 上限 256 KiB，总 HTML 上限 4 MiB，超过三十天的快照不再复用。实时读取失败或返回空内容时，可显示匹配快照，并明确标示保存时间、历史内容提示及重试入口；没有匹配快照时继续显示内置本地概览。失败或空读取不删除有效历史快照、不刷新保存时间，也不作为成功结果缓存；存储被禁用、损坏或超时不会阻止实时请求与本地概览。该 HTML 缓存独立于媒体持久缓存，不保证正文引用的图片或视频离线可用。

简介继续完整保留图片、GIF 和内嵌循环视频。Steam 目前把不少视觉上的动图作为共享资源域名下的 WebM／MP4 多个 `<source>` 返回。清洗保留媒体类型，播放器保留备用格式，解码失败可换格式，CDN 故障仍按同一资源有界切换；自动播放前把 HTML 的 `muted` 属性同步到视频对象。显式设置 `LANGAME_STEAM_RUNTIME_PID` 后，`library-story-live-browser.test.cjs` 会从指定的当前 Windows 后台服务读取真实简介，在应用同一 CSP 下检查 Chromium 图片解码和视频时间推进。该独立浏览器走真实 CDN 直连，不暴露桌面私有缓存协议，也不把它作为桌面缓存协议已验证的证据。

### 工坊网页连接与故障排查

公开工坊页面请求 gzip 压缩，传输内容和解压结果分别限制为 8 MiB。游戏安装包和分段下载继续使用原始字节。

批量查询和单项详情查询各限时 45 秒，元数据接口须在 30 秒内返回。类型核验使用剩余时间，先按选择顺序处理条目，再处理合集成员。核验超时会保留已确认的结果，未核实的条目不能安装。

匿名工坊搜索、本地化详情与条目类型查询内置 Steam Akamai CDN 和社区原站两个连接候选。CDN 候选的 HTTPS URL 与 TLS SNI 使用 `steamcommunity-a.akamaihd.net`，HTTP `Host` 保持 `steamcommunity.com`，仍严格校验 HTTPS 目标的证书与主机名。中文请求先尝试 CDN，英文请求先尝试社区原站；失败后有限回退，共享每次请求总计 20 秒预算与 8 MiB 响应上限。该线路不是国内专用镜像，也不保证所有网络始终可用。

这两个网页连接使用独立、固定容量的失败缓存。可换源的故障会让对应连接冷却 60 秒，先尝试另一连接，再按本次请求的语言偏好排序；两个候选始终保留，健康状态相同或冷却到期后恢复语言顺序。单凭 HTTP 200 不清除失败记录，因为调用方还需校验工坊内容。认证、限流与要求延后重试的响应既不触发换源，也不建立会让下一次请求绕过同类限制的冷却记录。

此连接仅允许两个精确路径的匿名 `GET` 请求：`/workshop/browse/` 的参数白名单为 `appid`、`section`、`browsesort`、`actualsort`、`p`、`numperpage`、`l`、`days`、`searchtext`；`/sharedfiles/filedetails/` 仅允许 `id`、`l`。含认证信息、Cookie、其他参数或其他路径的请求不进入该线路，禁止跟随重定向。不修改系统 hosts、不安装证书、不固定 CDN IP，也不引入第三方代理。HTTP 401、403、429 或要求延后重试的 `Retry-After` 不会触发换源绕过。

浏览与类型核验共用一个正在执行的社区请求；同一条目的并发核验共享结果，已核验类型继续使用有界的 15 分钟缓存。收到 429 后，两条社区连接共同暂停：按服务端 `Retry-After`（秒数或 HTTP 日期）等待，没有可用值时采用 60 秒本地冷却，不安排自动重试。单项类型核验失败时保留已取得的公开资料，以 `unverified` / `unknown` 表示待核验，不放行下载，也不误判成指南；其他核验成功的条目仍可使用。警告和重试入口统一显示在桌面底部动态栏。

这些请求直接访问 Steam 官方服务及其 Akamai 连接，不经过 LanGame CDN。元数据 API 可能返回 HTTP 200 但缺少内容类型，同时社区网页返回 HTTP 429，此时条目保持待核验。共用冷却期内再次显示警告，可能只是在本地返回等待状态，并未再次发送 HTTP 请求。后续工坊列表成功确认同一游戏中的 Mod 类型后，会清除该根条目此前的核验失败；集合成员仍需各自的核验证据。

工坊警告只显示简短的影响说明和重试入口。同一限流引起的条目核验失败及当前语言回退合并为一条，仍保留显示作者原文的提示。条目 ID、服务域名、HTTP 状态、等待时间及原始响应放在动态栏的“消息详情”中；条目数量或等待诊断变化不会让已关闭的摘要重新出现。

桌面工作区合并同一条目、同一语言的并发详情请求，并在 60 秒内复用最多 32 个已成功核验的单项 Mod 详情；集合仍重新读取成员。失败、待核验和回退到原始语言的结果不会作为成功详情缓存。“重试”会先清除对应缓存及等待记录，再重新读取；切换实例或模块会清空缓存，实际下载前仍重新验证。

条目详情并行读取公开 API 元数据与当前语言的社区网页。元数据成功但网页联网、解析或身份校验失败时，详情保留 API 返回的原始标题、说明和集合成员；界面明确提示正在显示作者原始内容，并提供重试，成功重试后替换为本地化内容并清除警告。该次失败的详情请求不再为根条目或成员追加社区类型查询；只有可信 API/集合证据或已有有效类型缓存可以确定类型，其余保持待核验且不能下载。缺失或私有条目仍按 API 标记为不可用，不因收到网页而改成成功。

搜索精确条目 ID 或 Steam 条目 URL 时，若公开 API 已确认条目属于当前游戏，但社区类型核验不可用，会保留待核验结果，不显示成空搜索，也不当作可安装 Mod。已经确认属于其他游戏、指南或不符合当前 Mod/合集分类的条目仍被排除。

饥荒联机版工坊搜索通过 `/workshop/browse/` 获取列表。条目与集合元数据仍使用国内外两个已核实的官方 API；详情 API 缺少内容类型且没有可信缓存证据时，使用 `/sharedfiles/filedetails/` 区分 Mod、指南和其他内容。因此，粘贴工坊 ID 仍可能需要经上述任一连接读取社区网页。此网页连接独立于 SteamCMD 初始化，也不替换游戏服务器包和 Mod 内容所用的原生 SteamPipe/Workshop 下载协议。网页查询成功不代表下载与安装也能完成。

Java 元数据备用入口只读取公开的 [Adoptium Temurin 官方仓库](https://github.com/adoptium)，要求发行资产提供有效 SHA-256。Adoptium 索引同步期间，备用入口可能选中同一所需主版本的较新正式补丁，不允许换主版本、预览版、架构或 Java 发行版。

模型下载器按 Hugging Face [官方域名元数据](https://huggingface.co/.well-known/meta.json)维护固定 HTTPS 分发白名单，包含其声明的 AWS、GCP 与 LFS 主机；跟随固定对象的官方重定向，不自行拼接跨地区对象地址。响应头请求复用有界重试策略，401/403/429 和要求延后重试的响应不会被外层正文下载循环重新请求；完整文件仍按固定大小及 SHA-256 校验。已检查样本中的 `huggingface.cn`、`hf.co` 会返回同一 Hub 分发链路，因此未将其配置为独立镜像。

官方 [QueryFiles 接口](https://partner.steamgames.com/doc/webapi/IPublishedFileService#QueryFiles)要求 Steam Web API 密钥，不能直接替代匿名网页搜索。搜索响应必须含所请求游戏的可识别服务端渲染目录，保留其真实条目顺序，不能把页面上任意链接当作搜索结果；条目类型证据必须匹配请求 ID。登录页、验证页、指南、其他游戏内容或无法识别的 HTML，不能因为 HTTP 200 就成为可安装 Mod。

在发生故障的 Windows 电脑上执行英文部分的只读命令，可分别检查 SteamCMD 更新清单、社区原站搜索、CDN 搜索与条目类型页面、两个元数据 API，不会安装任何文件。`--noproxy "*"` 只让本次 curl 请求不使用 HTTP 代理，不会关闭 VPN 或更改系统设置；去掉该选项可比较代理环境。HTTP 200 仅证明收到 HTTP 响应；进一步检查响应时，应核对 `window.SSR.renderContext` 中的搜索目录与游戏归属，或与指定 ID 匹配的 `PublishedFileAward` 等原生类型证据，不执行网页脚本。报告问题时保留失败阶段、域名与错误类别，勿附带账号凭据、代理密码或管理令牌。

该 CDN 与 Host 连接方法参考了第三方 [Steam Community Caddy 配置](https://github.com/linuxjinjin/steam-community/blob/main/steamcommunity_302.caddy.json)和 [Steamcommunity 302 使用说明](https://www.dogfight360.com/blog/knowledge-base/steamcommunity_302_13_manual/)，二者均不是 Valve 官方文档或稳定 API 承诺。2026-09-21 在未使用 VPN 的 Windows 主机上，以正常 TLS 校验完成只读请求，CDN 路径返回 HTTP 200、工坊服务端渲染目录及条目类型证据。样本证明的是所测路径和内容，不代表所有地区始终可用；应用仅内置上述有界匿名读取，不安装或运行这些参考工具。

图片和视频有有限的候选源与超时，全部失败后显示既有占位内容。视频取消时会清理请求，不混合不同来源的残缺分片。HTTP 请求预算覆盖响应头与正文；遇到权限错误、限流或服务器要求延后重试时停止当前逻辑请求。签名 URL、认证头、未获准的参数和无关路径不会转移到备用来源。

安装元数据的响应头、正文、校验与来源回退共用 45 秒。元数据与文件下载会为各个备用源预留时间。单个来源超时可换源，取消或整个操作超时则终止。文件写入完成后才清理暂存文件。

《泰拉瑞亚》等已固定大小和 SHA-256 的归档，在同一次安装中可以从认可的等价来源续传。下载慢且服务器支持字节范围、提供版本标识时，管理器最多并行下载八段。每段都要核对范围和版本，连续的数据按顺序写入，解压前再校验整包。分段响应不兼容时退回单路下载，整包摘要不符时弃用拼接数据。

每次安装使用独立临时文件，保留原子替换和回滚流程。下载失败或取消不会发布半成品，解压后仍检查模块声明的服务器文件。各地区的可用性与速度取决于实际网络。来源依据和维护要求见英文部分，程序启动时不会自动运行这些探测。

归档模块可通过 `[install.download_integrity_windows]` 声明 64 位十六进制 `sha256` 与正整数的字节数 `size`；声明此表时两个字段均必需。Minecraft 基岩版、Terraria 与 RimWorld Together 已固定官方发行包的摘要与大小，更新发行 URL 时同步更新这两个值。校验失败会在解压前拒绝下载，保留已有安装数据。Thunderstore 等未提供摘要的来源仍采用既有有界下载与安装检查，不宣称具备摘要验证。

实例启动还会检查并准备所需运行库。Minecraft 随包的 Temurin JRE 在安装记录的压缩包摘要与 Adoptium 当前 SHA-256 一致且通过版本探测时可直接复用。新下载的包仍校验大小与 SHA-256。.NET 使用微软对应版本通道的发布元数据。如果微软 CDN 的带版本号运行库下载超时，管理器会在原时限内尝试微软 Blob 存储上的同一路径。两处来源的包都必须在解压前通过同一 SHA-512 校验。Windows 运行库安装器仅从固定微软目录选择，执行前必须通过 Microsoft Authenticode 签名校验，XNA 另外固定 SHA-256。VC++ 滚动更新安装包缓存 24 小时。如果所需 DLL 均可加载，更新包下载最多等待 60 秒。超时或网络中断时，管理器会重新检查 DLL，通过后才继续启动。缺失的依赖仍须安装。所需 DLL 能正常加载时，管理器仅在已知本机版本且签名有效的官方包版本更高时升级。游戏目录中的 DLL 无法通过校验时，启动日志会指出需要检查的文件。不会执行游戏包内的任意安装脚本。离线复用必须通过实际运行库探针并记录到启动日志，缺失环境不能跳过准备。

商店素材采集只接受 HLS 清单及原生 MP4/WebM 文件，优先 HLS，不可用时选择原生视频；只有 DASH 的条目不会进入目录。不支持的条目不占用可播放视频数量上限。
