# Desktop release preparation

Local builds disable update checks and do not require an updater signing key. The release script prepares or builds artifacts; publishing is a separate step after acceptance.

The supported release target is Windows x86_64 with a stable `major.minor.patch` version. Keep `Cargo.toml` (`workspace.package.version`), `apps/desktop/package.json`, and `apps/desktop/src-tauri/tauri.conf.json` aligned. The desktop crate inherits the workspace version. Change the corresponding lockfile package version when bumping a version. Release builds statically link the Visual C++ runtime and use the UCRT provided by supported Windows systems, so a separate Visual C++ Redistributable is not required.

## Automated pre-release regression

Candidate builds and CI may run in parallel. Before publication, require a successful complete-tier result for the exact release candidate and acceptance of its actual packages. An automatic push run that already selected and passed the full frontend, Rust and native checks provides that CI result; retain its run URL and acceptance artifacts instead of dispatching the same checks again. Otherwise run the shared complete tier locally or dispatch the GitHub `CI` workflow with `tier: full`. Reuse requires the same clean source revision, locked dependencies and verification rules; a partial run or later source change does not qualify. The daily regression invokes the same checks; it is not an independent certification of a later commit.

```powershell
python -B scripts/verify_project.py --tier full --output 'C:\Verification\LanGame-release-candidate'
```

The complete tier includes all frontend and Rust tests, synthetic Windows process lifecycle checks and an isolated Tauri/WebView2 acceptance host. Supply `--nsis-root` to run the disposable installer guard and language fixtures. Managed hosts use the explicit wrapper, external frontend and receipted native-executable options documented in [Development](development.md#改动与验证). Evidence reports stay outside the repository. Automated success does not certify the signed installer, a real upgrade, preserved saves or a live game-server start: complete the clean-machine acceptance below with the actual package before publication.

### Verify an unpublished update

On the Windows test host, set `LGSM_RELEASE_ASSETS` to the directory containing `latest.json` and the signed small installer. Set `LGSM_RELEASE_FROM` to the installed client's version. Optionally set `LGSM_RELEASE_DOWNLOAD_DIR` to a separate empty directory to retain the verified download for the upgrade test.

```powershell
cargo test --locked -p langame-desktop --bin langame-desktop signed_desktop_release_round_trip -- --ignored --test-threads=1
```

This test uses the previous version in a Tauri test host, the production update reader and public key, and a loopback HTTP server. It checks the official URL, release notes, rejection of a modified package and byte equality after verification. It leaves installation and public channel checks to the acceptance steps below.

## WebView2 delivery

The default NSIS installer uses Tauri's `embedBootstrapper` mode with `silent: true`. It embeds Microsoft's small Evergreen bootstrapper and reuses an installed WebView2 runtime. When WebView2 is missing, the bootstrapper downloads and installs it from Microsoft; this requires internet access. The same behavior applies to both installer languages. In-app updates use this smaller package.

Pass `-OfflineInstaller` to produce the separate `x64-offline-setup.exe` with `offlineInstaller` and `silent: true`. It embeds Microsoft's full x64 Evergreen Standalone Installer, allowing a missing runtime to be installed without networking. Both packages install the same application and reuse an existing runtime. The offline package is larger and does not contain game server downloads. Evergreen remains serviced by Microsoft when connectivity is available.

The build machine needs Microsoft's official downloads and Tauri's packaging tools. The pinned Tauri CLI 2.13.1 acquires the embedded bootstrapper from [Microsoft's bootstrapper endpoint](https://go.microsoft.com/fwlink/p/?LinkId=2124703) and caches it. On a user's machine, that bootstrapper obtains the runtime through Microsoft's delivery service; this repository does not pin its internal runtime URL. For the offline package, the bundler resolves Microsoft's [x64 download endpoint](https://go.microsoft.com/fwlink/?linkid=2124701), requires its HEAD redirect under `https://msedge.sf.dl.delivery.mp.microsoft.com/filestreamingservice/files/`, and caches by the resolved identifier; resolution still occurs for a cached offline payload. There is no third-party mirror or language-dependent source. See the [pinned bundler implementation](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.13.1/crates/tauri-bundler/src/bundle/windows/util.rs), [Tauri installation modes](https://v2.tauri.app/distribute/windows-installer/#webview2-installation-options), and [Microsoft runtime distribution](https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/distribution).

Those bundler downloads do not verify Authenticode or compare a pinned digest. Before distribution, inspect the actual embedded bootstrapper or standalone installer without executing it, require `Get-AuthenticodeSignature` to report `Valid` with a Microsoft publisher, and record its SHA-256. The setup's own publisher signature and updater `.sig` are separate checks. Configuration tests and build receipts do not replace this payload inspection or clean-machine acceptance.

## Prepare a configuration without building

From the repository root, choose a new directory outside the repository:

```powershell
$releaseOutput = 'C:\ReleaseStaging\LanGame-0.0.1-plan'
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build_desktop_update_artifacts.ps1 `
    -OutputRoot $releaseOutput
```

The default mode, also available as `-DryRun`, needs no private key and makes no network requests. It writes only:

- `tauri.release.conf.json`: a Tauri merge configuration for signed NSIS artifacts, carrying the selected WebView2 mode and keeping update checks disabled by default.
- `desktop-release-plan.json`: the requested configuration, original Tauri `source_artifact_name`, public `artifact_name`, and future versioned download URL. `requested_updates_enabled` and `requested_webview_install_mode` are intentions, not evidence about an executable. `artifact_build_configuration` remains `not-inspected`.

Use `-EnableGitHubUpdates` only when preparing a build that should check GitHub for updates:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build_desktop_update_artifacts.ps1 `
    -OutputRoot 'C:\ReleaseStaging\LanGame-0.0.1-update-plan' -EnableGitHubUpdates
```

That merge configuration points to `https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/latest/download/latest.json` and sets `VITE_LANGAME_DESKTOP_UPDATES_ENABLED=true` in the frontend build command. The checked-in default remains disabled. Update feeds and artifacts must be anonymously accessible; credentials never belong in the app or URLs.

Use `-EnableRegionalUpdates` for either installer after deploying and verifying the [regional metadata service](../deploy/desktop-updates/README.md). Clients check `https://langame.cn/updates/server-manager/latest.json` first. If that feed fails or offers no newer version, they check GitHub because the regional mirror may still be synchronizing. A GitHub response confirming the app is current ends the check. Clients check through `gh-proxy.org` only if GitHub fails to provide a usable response. Each source has a 12-second budget within a 60-second overall deadline. Builds without configured endpoints skip all checks.

The regional service returns a manifest and never relays installers. It directs China-allocated IP addresses to the verified GitCode attachment and other addresses to GitHub. Address allocation only approximates the client's location.

Installer downloads have a separate fallback order. The client tries the selected attachment, its exact GitHub counterpart and then `gh-proxy.org`, skipping duplicates. Every attempt retains the same version and signature and resets progress. A source transferring less than 1 MiB in 30 seconds gives way to the next source. A second pass retries eligible transport failures and slow transfers, allowing slower progress but still rejecting a 30-second stall. The total download deadline is 30 minutes.

Treat the public proxy as an untrusted third party and review its policies. Before shutdown or installation, Tauri verifies the full installer with the configured public key and checks that the signed version matches the selected version.

The updater requires the trusted signature comment to contain the advertised version. Do not disable `requireSignedVersion` for a mirror: an old, validly signed binary must not be relabeled as a newer update. The pinned Tauri bundler writes the version into its signed comment; exported artifacts retain those signature bytes unchanged.

Automatic updates reject small installers exceeding 256 MiB. An oversized body or advertised length cancels that source before installation. The limit applies to response bytes. The plugin may allocate the current chunk and extra buffer capacity before cancellation. The mirror publisher enforces the same limit. Offline packages remain manual downloads.

The scheduled publisher checks GitHub every five minutes, verifies all seven attachments and commits the release pointer to GitCode. The regional service checks the public Git branch over HTTPS and retrieves the pointer when the commit or the verified local release changes. This keeps the shared anonymous raw API quota out of the refresh path. Keep the GitHub mirror workflow disabled while the external publisher is active. Follow the [service guide](../deploy/desktop-updates/README.md) to verify both download routes and the live manifests before enabling regional builds.

## Build signed installers on a portable Windows build host

Install the locked project prerequisites and Tauri CLI version described in the [README](../README.en.md). Supply `TAURI_SIGNING_PRIVATE_KEY` and, if required, `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` through the release environment. The private key must match the existing updater public key; never place private keys or passwords in this repository, release assets, or command logs. Preserve the existing key for installed clients.

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build_desktop_update_artifacts.ps1 `
    -OutputRoot 'C:\ReleaseStaging\LanGame-0.0.1-signed' `
    -BuildPortable -EnableGitHubUpdates -NotesFile 'C:\ReleaseStaging\release-notes.txt'
```

`-BuildPortable` is explicit. It runs Tauri from `apps/desktop`, pins `x86_64-pc-windows-msvc` and NSIS, forwards Cargo `--locked`, applies the generated merge configuration, and restores the caller's frontend and static-runtime environment settings afterward. Both the exact current-version installer and its `.exe.sig` must be freshly generated. Omitting both `-EnableGitHubUpdates` and `-EnableRegionalUpdates` produces a signed build whose update checks remain disabled.

Managed build environments supply an external PowerShell script through `-ManagedBuildAdapter` or `LGSM_DESKTOP_BUILD_ADAPTER` and select `-BuildManaged`. With an adapter configured, `-BuildPortable` is rejected. The repository does not auto-discover external scripts or import private build modules.

On provisioned Windows release hosts, check for the local launcher at `%LOCALAPPDATA%\LanGame\ReleaseSigning\Build-LgsmRelease.ps1`. Run it with `-CheckOnly` to compare the installed public key with the repository before building. It accepts `-OutputRoot`, `-EvidenceRoot`, `-NotesFile` and optionally `-OfflineInstaller`. The launcher stays outside this checkout and does not publish anything.

The adapter runs in a separate Windows PowerShell process and supports two actions:

- `-Action Build` receives `-Project LanGameServerManager`, `-CargoCommand build`, `-SourceSnapshot`, `-DesktopBundle LanGameServerManager`, `-BundleConfigPath`, `-SnapshotReceiptPath`, the comma-separated `-SnapshotArtifacts`, and `-WaitTimeoutSeconds`. It also receives requested `-FreshTarget`, `-PreferVolume` and `-DesktopUpdatesEnabled` options, followed by `--locked`. The adapter owns resource admission, source capture, compilation and artifact receipts.
- `-Action ReadReceipt -ReceiptPath <path>` verifies the captured source and artifact hashes, then emits only the verified JSON object on standard output. That object contains `receipt` (project, static-runtime setting, source identity and artifacts), `source.source.files` (captured paths and hashes), and `desktopBundle` (kind, input configuration hash, update setting and signing setting). Verification failures must return a nonzero exit code. The release script independently checks the requested configuration, main executable imports and exported installer hash.

If the managed host cannot safely reuse a target directory, `-BuildManaged -FreshTarget` requests a new isolated target through the same resource manager. It retains memory admission, storage limits, source snapshots and artifact receipts; it does not stop another build or remove its cache. Use the default reusable target for ordinary builds.

Build the offline companion from the same source version with `-OfflineInstaller`, a separate new `-OutputRoot`, the same signing key, and the same `-EnableGitHubUpdates` setting. This flag changes WebView2 delivery and export names, not the installed application's update channel. An update-enabled offline installation subsequently updates through the small package. Managed builds use `-BuildManaged -SignUpdates` (or `-EnableGitHubUpdates`) and retain a separate immutable configuration receipt for each package; the wrapper can reuse its compilation cache. Do not reuse a receipt for a different bundle configuration or repackage a released target directory outside its managed session.

`build.windows.staticVCRuntime=true` in `tauri.conf.json` is the release CRT policy. The release entry copies this explicit boolean into the captured merge configuration and temporarily clears Tauri's deprecated `STATIC_VCRUNTIME` environment override, restoring the caller's environment on success or failure. New managed receipts bind their CRT setting to that hashed configuration; this records the build input, not proof of the binary's imports.

The managed build entry checks static-runtime evidence in the build receipt and reads the exported main executable's PE imports; the portable entry checks both `langame-desktop.exe` and `install_catalog.exe`. Before publication, also check both executables from the actual NSIS payload or installation, since the managed receipt exports only the main executable:

```powershell
python -B scripts/verify_desktop_runtime_dependencies.py `
    'C:\ReleaseStaging\installed\langame-desktop.exe' `
    'C:\ReleaseStaging\installed\install_catalog.exe'
```

This rejects separate Visual C++ runtime dependencies in normal and delayed imports without executing either file; Windows system UCRT imports remain permitted.

## Export an existing signed installer

Use a new output directory and an existing, repository-external NSIS bundle directory:

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File scripts/build_desktop_update_artifacts.ps1 `
    -OutputRoot 'C:\ReleaseStaging\LanGame-0.0.1-export' `
    -ArtifactRoot 'C:\ReleaseStaging\approved-nsis-bundle' `
    -NotesFile 'C:\ReleaseStaging\release-notes.txt'
```

The export selects only the Tauri inputs `LanGame Server Manager_<version>_x64-setup.exe` and the matching `.exe.sig`. It copies their bytes unchanged to `LanGame.Server.Manager_<version>_x64-setup.exe` and `.exe.sig`, then generates `latest.json`, `SHA256SUMS`, and `desktop-update-artifacts.json` using those public names. Other versions and legacy `.nsis.zip` files are not selected. Existing output files are never overwritten. Use a new output directory for each attempt.

For an already verified offline build, add `-OfflineInstaller`. Its original Tauri input names are unchanged, but export names become `LanGame.Server.Manager_<version>_x64-offline-setup.exe` and `.exe.sig`. The signed export writes `SHA256SUMS.offline` and the local `desktop-offline-artifacts.json` inventory; it never writes `latest.json` or the small package's `SHA256SUMS`. Keep the inventories and build receipts local. The flag cannot turn an imported small installer into an offline installer: check the source receipt and extracted WebView2 payload before export. Update notes belong to the small package's manifest and are not exported for the offline companion.

GitHub can [rename uploaded asset filenames](https://docs.github.com/en/rest/releases/assets#upload-a-release-asset). Public export names replace spaces with dots and reject characters outside ASCII letters, digits, dots, underscores and hyphens. For version `0.0.1`, the manifest therefore uses `https://github.com/SZSLGJCOM/LanGame-Server-Manager/releases/download/v0.0.1/LanGame.Server.Manager_0.0.1_x64-setup.exe`. Upload the exported names unchanged and compare GitHub's returned asset names and download URLs with the manifest before publishing. Renaming the exported files does not alter the installer or signature bytes; retain the original build receipt for their source identity.

Exporting does not rebuild or inspect the executable's embedded update configuration or WebView2 payload. Even with `-EnableGitHubUpdates`, the generated configuration cannot change an imported installer. Preserve its original build evidence and verify the installed app's update behavior separately.

The manifest generator rejects invalid versions, unsafe/non-HTTPS URLs, incorrect filenames, empty or malformed signatures, and signature key IDs that disagree with the configured public key. It compares copied files with their source hashes and checks that the exported signature equals the manifest signature; a concurrent input change fails the export and removes only files created by that export. `SHA256SUMS` covers the installer, signature, and manifest.

These checks validate format, key identity, and copy consistency. They are **not cryptographic signature verification**, proof that the private key is available, or proof that the installer contains the expected version. Tauri verifies update signatures before installation. Windows Authenticode signing is separate and optional for the application's installer; a Tauri `.sig` is not a Windows publisher certificate. The existing release channel uses updater-signed installers without an application publisher certificate. No valid private key or Windows signing certificate is generated by these scripts. Embedded Microsoft runtime installers must still have valid Microsoft signatures.

## Update notes and delivery

Write the user-facing changes in a UTF-8 text file and pass it with `-NotesFile` when building or exporting. The script copies this text into `latest.json.notes`; Tauri exposes it as the update body and the prompt displays it as plain text with line breaks. Empty notes are omitted from the prompt. Use the same text for the GitHub Release description: the current preparation scripts do not create Releases or synchronize their descriptions. Editing only the GitHub page does not update the in-app notes.

An enabled desktop build checks for updates once after initialization and then every four hours while no update is available, downloading or installing. A higher version shows a download button in the top-right header. Update details open only when requested. A pending version remains selected until installation, another explicit check or a restart. Editing its release notes does not interrupt the current prompt.

Publish the incremented version's installer, signature and matching manifest together. The release description and `latest.json.notes` use the same release notes. The feed, artifact URLs and frontend download-page URL must refer to the same repository and version.

## Installer and update acceptance

To test both installer variants, dispatch CI on `master` with `check_installation` selected. Separate Windows runners build the online and offline NSIS packages and verify the embedded Microsoft WebView2 installer. Each runner tests a clean install and an upgrade from 0.3.2, including Windows registration, installed modules, runtime startup, shutdown and data retention after uninstall. The jobs use no signing key and upload no installer. Verify the actual distribution packages separately.

The installer and uninstaller guard against a running desktop or runtime. Exit LGSM through its coordinated shutdown action before manually upgrading or uninstalling; closing the window to the tray does not stop the application. The guard must not force-kill an active game server. Application updates download before coordinating runtime shutdown and installation.

During an application update, the same ten-second handoff budget also waits for an existing executable to become writable. The probe never truncates or changes the file; a persistent lock or permission error stops installation before replacement.

Passive updates reuse the saved installer language, or use the system language when none was saved. They never open a language selection dialog; interactive manual installation still offers the language selector. The installer guard test entry also runs eight isolated language-initialization cases, including the old updater's `/P /UPDATE /R /ARGS` invocation.

An enabled build keeps the header download button visible while an update is available. Clicking it opens the update details. Download opens that version's official GitHub Release page; Update in app starts the existing updater after the prompt explains saving, stopping and restarting. Dismissing the prompt leaves the header entry available to reopen the details, download progress or failure. Background checks do not open the prompt or start installation.

### Data locations and uninstallation

The application installation directory is independent of its data location. On first use without existing settings or a database, LGSM tries writable local fixed non-system drives in descending order of available space, then the Windows system drive. A missing or empty `LanGame` directory at a candidate drive root is initialized. A nonempty directory can be reused only with a valid LGSM marker bound to that actual directory and a complete expected layout; unrecognized directories are skipped without adopting their contents. If every automatic candidate is unavailable, first startup lets you select another local parent directory for `LanGame` or an empty `LanGame` directory, subject to the same checks, or cancel startup. The selected location is saved and is not recalculated when free space changes. An unavailable saved location must be restored; it does not offer selection of another drive.

New installations use `LanGame/server-files` for game programs, `LanGame/instances` for instances and `LanGame/cmd/steamcmd` for SteamCMD. Server path settings, the database, logs, knowledge and media caches reside under `LanGame/app-data/ServerManager/<local-user-directory-id>`, in `settings.json`, `db`, `logs`, `knowledge` and `cache` respectively; each Windows account has a separate database. Windows keeps the small location record at `%LOCALAPPDATA%\LanGame\ServerManager\storage-location.json`. Already registered locations do not require the new directory marker. Existing backend settings or databases in the previous user data directory remain there without automatic migration, including their existing local runtime and configured game directories.

WebView's Windows profile, browser storage and browser cache are separate from these directories and remain under `%LOCALAPPDATA%\cn.langame.servermanager`. Uninstallation removes the application but preserves game data, server settings, the backend `settings.json`, databases, previously used data directories and the location record, so reinstallation can find them. The optional interface-data cleanup targets the application-identifier/WebView directories and resets interface settings stored in localStorage, including language, theme and model-service configuration. It does not erase the retained server data or backend files.

The publisher is Entro Genesis. Installers retain the previous LanGame Team installation directory and language by copying missing settings before Tauri initializes its pages. Existing Entro Genesis settings and an explicit `/D` installation directory take precedence. Only a successful installation retires the old known values, and records for another installation path are preserved. The product name, application identifier, data locations and update signing identity remain stable.

Tauri's in-app update replaces the uninstaller's resource list without removing files retired by an earlier package. `apps/desktop/src-tauri/installer/retired-resources.nsh` records those exact paths and original SHA256 values, including distributed line endings. Installation and uninstallation remove only matching files; edited files, additional files and directory links are preserved. When retiring another bundled resource, add its original identity to this list and exercise it through the same installer fixture. Never replace this with recursive removal of the modules directory.

The disposable NSIS guard fixture exercises process guards, installer languages and retired-resource cleanup without using real server data:

```powershell
pwsh -NoProfile -File scripts/tests/test_desktop_installer_guard.ps1 `
    -NsisRoot 'C:\BuildTools\NSIS'
```

`-NsisRoot` must contain `makensis.exe` and the Tauri NSIS plugins expected by the test. `-CompileOnly` verifies compilation only; omit it to execute the install/uninstall scenarios, including modified-file preservation and a failed deletion followed by retry. Run the full fixture on a supported Windows test machine whose application-control policy permits the test executables. Compilation alone does not establish runtime behavior.

The Windows native CI job prepares the Tauri-pinned NSIS tools with `scripts/prepare_desktop_installer_tools.ps1`, verifies the downloaded assets, and runs this same fixture entry point.

Before public distribution, use disposable data on a supported Windows test machine to verify:

1. On a disposable Windows image without WebView2, verify small-package installation with Microsoft connectivity, and verify a blocked runtime download reports failure instead of claiming a usable installation. Disconnect networking and verify the offline package installs and launches in both installer languages, plus Windows uninstall registration. Verify both packages reuse an existing runtime without downloading one. Do not remove the development machine's runtime to simulate these tests.
2. Manual upgrade/uninstall while LGSM or its runtime is running: the operation waits or refuses safely without killing processes. Retry after coordinated shutdown.
3. Upgrade and uninstall with the application stopped, including retained configuration, instances, saves, archives, and backups; reinstall and read back retained data.
4. An older signed build discovers a higher version, displays notes, downloads, verifies the real signature, stops servers safely, installs, and restarts with data intact.
5. Interrupted download, unavailable feed, incorrect signatures, and installation failure report actionable errors; an unsuccessful download does not stop running servers.
6. Record the final installer's Windows signature status. If application publisher signing is configured, verify its intended publisher and certificate chain. Verify both a trusted update and a tampered update through the actual Tauri updater regardless of Windows publisher signing.

## Publish a verified release

After CI and package acceptance pass for the release candidate, create the stable `v<version>` tag and release. Upload exactly seven public assets:

- Small installer and its `.exe.sig`.
- Offline installer and its `.exe.sig`.
- `latest.json`, `SHA256SUMS`, and `SHA256SUMS.offline`.

Keep plans, inventories and build receipts local. Verify both updater signatures against the established public key and compare uploaded bytes with the checksum inventories. Only the small installer belongs in `latest.json`; the offline companion is a manual download. Clients consume signed NSIS executables directly through the stable `releases/latest/download/latest.json` feed, whose manifest names an exact versioned asset URL. Drafts and prereleases do not update the stable channel. Never replace a distributed installer under the same version.

A build distributed with update checks disabled needs one manual installation of an update-enabled build.

References: [Tauri updater and static JSON](https://v2.tauri.app/plugin/updater/), [Windows code signing](https://v2.tauri.app/distribute/sign/windows/), [GitHub Releases](https://docs.github.com/en/repositories/releasing-projects-on-github/about-releases).

## 简体中文操作摘要

完整参数与验收要求见上文；以下按实际发布顺序执行：

1. 将 Cargo、npm、Tauri 及对应锁文件版本统一为待发布版本。保留精确候选提交的完整 CI 结果；同一候选已通过完整检查时无需重复运行。
2. 在仓库外的新目录准备 UTF-8 更新说明。普通 Windows 主机使用 `-BuildPortable`；受管主机通过 `-ManagedBuildAdapter` 或 `LGSM_DESKTOP_BUILD_ADAPTER` 指定仓库外 PowerShell 适配器并使用 `-BuildManaged`；适配器执行构建及回执验证，签名和更新选项保持一致。无法安全复用构建目录时，可加 `-FreshTarget` 申请受管独立目录，仍遵守资源准入与容量限制。私钥通过发行环境传入，保留现有 updater 公钥。
   已配置的发行机可从 `%LOCALAPPDATA%\LanGame\ReleaseSigning\Build-LgsmRelease.ps1` 进入。先用 `-CheckOnly` 核对公钥，构建时指定 `-OutputRoot`、`-EvidenceRoot` 和 `-NotesFile`，离线包另加 `-OfflineInstaller`。此入口只构建，不发布。
3. 小包使用 `embedBootstrapper`，缺 WebView2 时从微软联网安装。用独立输出目录加 `-OfflineInstaller` 构建内嵌完整 WebView2 的离线包；两包版本、更新通道与签名密钥一致。
4. `-EnableGitHubUpdates` 启用 GitHub 更新。`-EnableRegionalUpdates` 优先查询官网地区清单，地区清单不可用或未发现新版本时再查 GitHub。GitHub 确认已是最新版即停止检查，只有未能取得有效结果时才通过公共代理 `gh-proxy.org` 查询。未配置更新源时不发起检查。地区服务通过 HTTPS Git 匿名读取 GitCode 已发布的版本指针。首次启用前须验证指针、两地清单和附件，见[部署验收](../deploy/desktop-updates/README.md)。
5. 检查实际安装包、两份 updater 签名、微软 WebView2 载荷签名和两个应用可执行文件的运行库依赖。在隔离 Windows 环境执行安装、升级、卸载、数据保留、真实开服和旧版在线更新验收。编译测试或配置回执不能替代实际安装。
6. 创建正式 `v<version>` Release，上传两包、两份 `.exe.sig`、`latest.json`、`SHA256SUMS` 和 `SHA256SUMS.offline`。核对上传后文件名、版本、哈希与匿名下载；本地计划和回执不上传。
7. 核实镜像发布器的该版本记录为 `succeeded`，再核对官网地区清单和 GitCode 的完整版本指针。使用自托管发布器时，GitHub 镜像工作流保持禁用，确保只有一个发布者。

启用更新后，客户端初始化时检查一次，空闲时每四小时检查。发现新版本时，右上角显示下载按钮，点击可查看更新详情、下载进度或失败原因，关闭详情后入口保留。客户端先尝试清单指定的安装包，再依次尝试 GitHub 同版本附件和 `gh-proxy.org`，跳过重复地址。无论来源，客户端都用内置公钥验证完整安装包的签名，核对签名中的版本与所选版本一致后，才协调停止后台及游戏进程并安装。手动安装或卸载前请使用应用的安全退出，关闭窗口只会隐藏到托盘。

安装目录与游戏数据独立；卸载保留服务器配置、数据库、实例、存档、归档、备份和已保存的数据位置。可选界面数据清理仅重置 WebView/localStorage 设置。具体默认路径及旧数据兼容规则见[数据位置与卸载](#数据位置与卸载)。

### 数据位置与卸载

本节对应英文 [Data locations and uninstallation](#data-locations-and-uninstallation)。

应用安装目录与数据位置相互独立。首次使用且没有既有设置或数据库时，LGSM 按可用空间从大到小依次尝试可写的本地固定非系统盘，最后尝试 Windows 系统盘。候选盘根目录下不存在或为空的 `LanGame` 目录会被初始化。非空目录只有在带有绑定到该实际目录的有效 LGSM 标记、且布局完整符合预期时才能复用；无法识别的目录会被跳过，不接管其中内容。若所有自动候选都不可用，首次启动允许选择另一个本地父目录来放置 `LanGame`，或选择一个空的 `LanGame` 目录（同样经过上述检查），也可以取消启动。所选位置会被保存，之后不随剩余空间变化重新计算。已保存的位置不可用时必须将其恢复，不提供改选其他磁盘。

新安装使用 `LanGame/server-files` 存放游戏程序，`LanGame/instances` 存放实例，`LanGame/cmd/steamcmd` 存放 SteamCMD。服务器路径设置、数据库、日志、知识库和媒体缓存位于 `LanGame/app-data/ServerManager/<local-user-directory-id>` 下，分别为 `settings.json`、`db`、`logs`、`knowledge` 和 `cache`；每个 Windows 账户使用独立的数据库。Windows 在 `%LOCALAPPDATA%\LanGame\ServerManager\storage-location.json` 保存体积很小的位置记录。已登记的位置不要求新的目录标记。旧用户数据目录中已有的后端设置或数据库保留原处，不自动迁移，其中已有的本地运行库和已配置的游戏目录也一样。

WebView 的 Windows 配置文件、浏览器存储和浏览器缓存与上述目录分开，仍位于 `%LOCALAPPDATA%\cn.langame.servermanager`。卸载会移除应用，但保留游戏数据、服务器设置、后端 `settings.json`、数据库、曾使用的数据目录和位置记录，以便重新安装后找回。可选的界面数据清理针对应用标识符/WebView 目录，会重置保存在 localStorage 中的界面设置，包括语言、主题和模型服务配置；它不会清除保留的服务器数据或后端文件。

发布者为 Entro Genesis。安装器在 Tauri 初始化页面前复制缺失的设置，以沿用此前 LanGame Team 的安装目录和语言。已有的 Entro Genesis 设置和显式指定的 `/D` 安装目录优先。只有安装成功才会弃用旧的已知值，属于其他安装路径的记录会被保留。产品名称、应用标识符、数据位置和更新签名身份保持不变。

Tauri 的应用内更新会替换卸载程序的资源列表，但不会移除早期安装包已弃用的文件。`apps/desktop/src-tauri/installer/retired-resources.nsh` 记录这些文件的确切路径和原始 SHA256（包括分发时的行尾）。安装和卸载只删除完全匹配的文件；被编辑的文件、额外文件和目录链接会被保留。弃用其他内置资源时，把其原始身份加入此列表，并通过同一安装器测试套件验证。不得改为递归删除 modules 目录。

一次性 NSIS 保护测试在不使用真实服务器数据的情况下验证进程保护、安装器语言和弃用资源清理：

```powershell
pwsh -NoProfile -File scripts/tests/test_desktop_installer_guard.ps1 `
    -NsisRoot 'C:\BuildTools\NSIS'
```

`-NsisRoot` 必须包含 `makensis.exe` 以及测试所需的 Tauri NSIS 插件。`-CompileOnly` 只验证编译；省略它即执行安装/卸载场景，包括保留已修改文件以及删除失败后重试。完整测试应在受支持、且应用控制策略允许测试可执行文件运行的 Windows 测试机上执行。仅编译通过不能证明运行时行为。

手动在 `master` 运行 CI 时可选 `check_installation`。在线版和离线版分别在独立的 Windows 环境构建，并校验包内的微软 WebView2 安装程序。每个环境都验证从 0.3.2 升级和全新安装，检查注册信息、游戏模块、后台启停及卸载后的数据保留。任务不使用签名密钥，也不上传安装包。实际分发包仍须单独验收。

Windows 原生 CI 任务通过 `scripts/prepare_desktop_installer_tools.ps1` 准备 Tauri 固定版本的 NSIS 工具，校验下载的资产，并运行同一测试入口。

公开分发前，在受支持的 Windows 测试机上使用可丢弃数据验证：

1. 在没有 WebView2 的一次性 Windows 镜像上，验证小包在可连接微软时能安装；运行库下载被阻断时报告失败，而不是声称安装可用。断开网络，验证离线包在两种安装器语言下都能安装和启动，并核对 Windows 卸载登记。验证两种安装包都会复用已有运行库而不重新下载。不要卸载开发机的运行库来模拟这些测试。
2. LGSM 或其运行时正在运行时手动升级/卸载：操作应安全地等待或拒绝，不强制结束进程；协调关闭后重试。
3. 应用停止时升级和卸载，包括保留配置、实例、存档、归档和备份；重新安装后读回保留的数据。
4. 较旧的已签名版本发现更高版本，显示更新说明，下载，验证真实签名，安全停止服务器，安装，并在数据完整的情况下重启。
5. 下载中断、更新源不可用、签名错误和安装失败都报告可操作的错误；下载失败不会停止正在运行的服务器。
6. 记录最终安装包的 Windows 签名状态。若配置了应用发布者签名，核对预期发布者和证书链。无论是否使用 Windows 发布者签名，都通过实际 Tauri 更新器验证一次可信更新和一次被篡改的更新。
