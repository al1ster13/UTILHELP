import { invoke } from '@tauri-apps/api/core';
import { listen, type UnlistenFn } from '@tauri-apps/api/event';
import type {
  AppEvent,
  AppSettings,
  AppUpdateInfo,
  Bootstrap,
  CatalogRefreshResult,
  DownloadJobView,
  DownloadStartResult,
  DriverScanReport,
  DriverUpdateJob,
  LibraryListing,
  NewsFeed,
  ResolveOutcome,
  ScanReport,
  ServerProbe,
  ToolsStatus,
} from './types';

/** Типизированные обёртки над Tauri-командами. */
export const api = {
  bootstrap: () => invoke<Bootstrap>('get_bootstrap'),
  refreshCatalog: (force: boolean, onlyIds?: string[]) =>
    invoke<CatalogRefreshResult>('refresh_catalog', { force, onlyIds: onlyIds ?? null }),
  resolveItem: (id: string) => invoke<ResolveOutcome>('resolve_item', { id }),
  scanSystem: () => invoke<ScanReport>('scan_system'),
  scanDriverUpdates: () => scanDriverUpdates(),
  startDriverUpdate: (ids: string[]) => startDriverUpdate(ids),
  downloadItem: (id: string) => invoke<DownloadStartResult>('download_item', { id }),
  downloadUrl: (url: string) => invoke<DownloadJobView>('download_url', { url }),
  pauseDownload: (id: string) => invoke<DownloadJobView | null>('pause_download', { id }),
  resumeDownload: (id: string) => invoke<DownloadJobView | null>('resume_download', { id }),
  cancelDownload: (id: string) => invoke<DownloadJobView | null>('cancel_download', { id }),
  libraryList: () => invoke<LibraryListing>('library_list'),
  libraryDelete: (filename: string) => invoke<LibraryListing>('library_delete', { filename }),
  libraryDeleteAll: () => invoke<LibraryListing>('library_delete_all'),
  libraryOpen: (filename: string) => invoke<void>('library_open', { filename }),
  libraryReveal: (filename: string) => invoke<boolean>('library_reveal', { filename }),
  libraryExtract: (filename: string) => invoke<string>('library_extract', { filename }),
  librarySetDir: (dir: string | null) => invoke<LibraryListing>('library_set_dir', { dir }),
  saveSettings: (settings: AppSettings) => invoke<AppSettings>('save_settings', { settings }),
  setAutostart: (enabled: boolean) => invoke<AppSettings>('set_autostart', { enabled }),
  toggleFavorite: (id: string) => invoke<string[]>('toggle_favorite', { id }),
  pickFolder: (start?: string | null) => invoke<string | null>('pick_folder', { start: start ?? null }),
  pickFile: (start?: string | null, filterName?: string, extensions: string[] = ['exe']) =>
    invoke<string | null>('pick_file', { start: start ?? null, filterName: filterName ?? null, extensions }),
  detectTools: () => invoke<ToolsStatus>('detect_tools'),
  openFolderInRustyfiles: (path?: string | null) =>
    invoke<boolean>('open_folder_in_rustyfiles', { path: path ?? null }),
  openInstallDir: (id: string) => invoke<boolean>('open_install_dir', { id }),
  sendToHyperdownload: (id: string) => invoke<string>('send_to_hyperdownload', { id }),
  followHyperdownload: (gid: string) => invoke<void>('follow_hyperdownload', { gid }),
  probeServer: (url: string) => invoke<ServerProbe>('probe_server', { url }),
  fetchNews: (force: boolean) => invoke<NewsFeed>('fetch_news', { force }),
  checkAppUpdate: () => invoke<AppUpdateInfo>('check_app_update'),
  downloadAppUpdate: () => invoke<string>('download_app_update'),
  installAppUpdate: (path: string) => invoke<void>('install_app_update', { path }),
  registerExternalTool: () => invoke<ToolsStatus>('register_external_tool'),
  unregisterExternalTool: () => invoke<ToolsStatus>('unregister_external_tool'),
  quickCommandJson: () => invoke<string>('quick_command_json'),
  openUrl: (url: string) => invoke<void>('open_url', { url }),
  openPath: (path: string) => invoke<void>('open_path', { path }),
  handleCliCommand: (command: import('./types').CliCommand) =>
    invoke<LibraryListing>('handle_cli_command', { command }),
  windowMinimize: () => invoke<void>('window_minimize'),
  windowToggleMaximize: () => invoke<boolean>('window_toggle_maximize'),
  windowClose: () => invoke<void>('window_close'),
  setWindowTheme: (theme: string, mica: boolean, backdrop: string) => invoke<void>('set_window_theme', { theme, mica, backdrop }),
  trayPanelPresent: () => invoke<void>('tray_panel_present'),
  trayPanelClose: () => invoke<void>('tray_panel_close'),
  trayPanelOpenMain: () => invoke<void>('tray_panel_open_main'),
  trayPanelOpenDrivers: () => invoke<void>('tray_panel_open_drivers'),
  trayPanelQuit: () => invoke<void>('tray_panel_quit'),
  trayCheckUpdates: () => invoke<TrayCheckResult>('tray_check_updates'),
};

/** Результат проверки обновлений из панели трея: число найденных или признак уже идущей проверки. */
export interface TrayCheckResult {
  found: number;
  status: 'done' | 'busy' | (string & {});
}

export function scanDriverUpdates(): Promise<DriverScanReport> {
  return invoke<DriverScanReport>('scan_driver_updates');
}

export function startDriverUpdate(ids: string[]): Promise<DriverUpdateJob> {
  return invoke<DriverUpdateJob>('start_driver_update', { ids });
}

export function onAppEvent(handler: (event: AppEvent) => void): Promise<UnlistenFn> {
  return listen<AppEvent>('utilhelp://event', (e) => handler(e.payload));
}

/** Безопасное преобразование ошибки invoke в строку. */
export function errorText(err: unknown): string {
  if (typeof err === 'string') return err;
  if (err && typeof err === 'object' && 'message' in err) return String((err as { message: unknown }).message);
  return String(err);
}
