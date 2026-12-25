export type Lang = 'ru' | 'en';
export type Theme = 'dark' | 'light' | 'system';
export type ViewMode = 'grid' | 'list';
export type PageId = 'overview' | 'programs' | 'drivers' | 'library' | 'news' | 'settings';
export type SettingsSection = 'interface' | 'downloads' | 'scan' | 'updates' | 'hotkeys' | 'advanced' | 'about';
export type ItemKind = 'program' | 'driver';

export interface LocalizedText {
  ru: string;
  en: string;
}

export interface MatchRules {
  names: string[];
  exe: string[];
}

export interface CatalogItem {
  id: string;
  kind: ItemKind;
  name: LocalizedText;
  category: string;
  tags: string[];
  publisher?: string | null;
  homepage?: string | null;
  description: LocalizedText;
  summary?: LocalizedText | null;
  license?: string | null;
  icon?: string | null;
  match: MatchRules;
  sources: unknown[];
  fallback?: unknown | null;
  recommended_for: string[];
  featured: boolean;
  keywords: string[];
  hidden: boolean;
  updated_at?: string | null;
}

export interface CategoryDef {
  id: string;
  name: LocalizedText;
  sort_order: number;
}

export interface TagDef {
  id: string;
  name: LocalizedText;
  color?: string | null;
  sort_order: number;
}

export interface CatalogMeta {
  source: 'remote' | 'local' | 'mixed' | 'builtin' | string;
  generated_at?: string | null;
  fetched_at?: string | null;
  remote_loaded: boolean;
  local_loaded: boolean;
  error?: string | null;
}

export interface ResolvedRelease {
  item_id: string;
  version?: string | null;
  url: string;
  filename?: string | null;
  size?: number | null;
  sha256?: string | null;
  source: string;
  resolved_at: string;
  stale: boolean;
  note?: string | null;
}

export interface InstalledMatch {
  installed: boolean;
  name?: string | null;
  version?: string | null;
  location?: string | null;
}

export interface ItemView extends CatalogItem {
  resolved: ResolvedRelease | null;
  installed: InstalledMatch;
  update_available: boolean;
  favorite: boolean;
  recommended: boolean;
  resolving: boolean;
  discovery_error?: string | null;
}

export interface InstalledProgram {
  name: string;
  version?: string | null;
  publisher?: string | null;
  install_location?: string | null;
  uninstall_string?: string | null;
  display_icon?: string | null;
  estimated_size_kb?: number | null;
  registry_key: string;
}

export interface InstalledDriver {
  name: string;
  version?: string | null;
  provider?: string | null;
  class: string;
  date?: string | null;
  inf?: string | null;
  device_id?: string | null;
}

export interface OsInfo {
  name: string;
  display_version?: string | null;
  build?: string | null;
  arch: string;
}

export interface CpuInfo {
  name: string;
  vendor: string;
  threads: number;
}

export interface MemoryInfo {
  total_mb: number;
  available_mb: number;
}

export interface GpuInfo {
  name: string;
  vendor: string;
  driver_version?: string | null;
  memory_mb?: number | null;
}

export interface DiskInfo {
  mount: string;
  label: string;
  total_bytes: number;
  free_bytes: number;
  is_system: boolean;
}

export interface HardwareInfo {
  hostname: string;
  user_name: string;
  os: OsInfo;
  cpu: CpuInfo;
  memory: MemoryInfo;
  gpus: GpuInfo[];
  disks: DiskInfo[];
  gpu_vendor: string;
  cpu_vendor: string;
}

export interface ScanReport {
  scanned_at: string;
  installed_programs: InstalledProgram[];
  installed_drivers: InstalledDriver[];
  hardware: HardwareInfo;
  programs: Record<string, InstalledMatch>;
  drivers: Record<string, InstalledMatch>;
}

export interface DriverUpdateItem {
  /** "wua:<guid>" | "catalog:<item_id>". */
  id: string;
  /** "windows_update" | "catalog". */
  source: string;
  /** GUID Windows Update или id каталога. */
  source_id: string;
  name: string;
  provider?: string | null;
  /** Класс WUA ("Ports") или категория каталога. */
  class: string;
  version?: string | null;
  installed_version?: string | null;
  date?: string | null;
  size_bytes?: number | null;
  /** "missing" | "outdated". */
  kind: string;
  description?: string | null;
  requires_reboot: boolean;
  /** available | queued | downloading | downloaded | installing | installed | reboot_required | launched | error. */
  state: string;
  /** 0..100. */
  progress: number;
  error?: string | null;
}

export interface DriverScanReport {
  /** Пусто — ещё не сканировали. */
  scanned_at: string;
  installed_count: number;
  items: DriverUpdateItem[];
  warnings: string[];
}

export interface DriverUpdateJob {
  id: string;
  running: boolean;
  started_at: string;
  finished_at?: string | null;
  items: DriverUpdateItem[];
  error?: string | null;
}

export interface DriverUpdaterState {
  report: DriverScanReport;
  job: DriverUpdateJob | null;
  scanning: boolean;
}

export interface LibraryFile {
  filename: string;
  path: string;
  size: number;
  modified_at: string;
  kind: 'installer' | 'archive' | 'document' | 'image' | 'other' | string;
  item_id?: string | null;
  item_name?: string | null;
  version?: string | null;
  source?: string | null;
  sha256?: string | null;
  downloaded_at?: string | null;
  extractable: boolean;
}

export interface LibraryListing {
  dir: string;
  files: LibraryFile[];
  stats: { files: number; total_bytes: number };
}

export interface NewsItem {
  id: string;
  title: LocalizedText;
  summary?: LocalizedText | null;
  content_html: LocalizedText;
  published_at?: string | null;
  date: string;
  time: string;
  sort_key: string;
  tags: string[];
  pinned: boolean;
}

export interface NewsFeed {
  items: NewsItem[];
  source: string;
  fetched_at: string;
  offline: boolean;
}

export interface DownloadJobView {
  id: string;
  item_id?: string | null;
  name: string;
  version?: string | null;
  filename: string;
  state: 'queued' | 'downloading' | 'paused' | 'completed' | 'error' | 'cancelled' | string;
  received: number;
  total?: number | null;
  speed_bps: number;
  eta_sec?: number | null;
  file_path?: string | null;
  error?: string | null;
  source?: string | null;
}

export interface ToolsStatus {
  rustyfiles_path?: string | null;
  rustyfiles_found: boolean;
  hyperdownload_path?: string | null;
  hyperdownload_found: boolean;
  hyperdownload_running: boolean;
  rarchive_bundled: boolean;
  external_tool_registered: boolean;
  downloads_dir: string;
}

export interface AppUpdateInfo {
  current_version: string;
  latest_version: string;
  available: boolean;
  release_name: string;
  notes: string;
  release_url: string;
  asset_name?: string | null;
  asset_url?: string | null;
  asset_size?: number | null;
  asset_sha256?: string | null;
  published_at?: string | null;
  error?: string | null;
}

export type WindowBackdrop = 'none' | 'mica' | 'mica-alt' | 'glass';

export interface AppSettings {
  version: number;
  language: Lang;
  theme: Theme;
  palette: string;
  mica: boolean;
  backdrop?: string;
  reduce_motion: boolean;
  downloads_dir: string;
  view_programs: ViewMode;
  view_drivers: ViewMode;
  view_library: ViewMode;
  favorites: string[];
  auto_scan: boolean;
  scan_interval_minutes: number;
  auto_catalog_refresh: boolean;
  catalog_ttl_hours: number;
  auto_check_updates: boolean;
  auto_install_after_download: boolean;
  notifications_enabled: boolean;
  notification_sounds: boolean;
  close_to_tray: boolean;
  autostart: boolean;
  background_update_check: boolean;
  download_engine: 'builtin' | 'hyperdownload' | string;
  max_concurrent_downloads: number;
  rustyfiles_path: string;
  hyperdownload_path: string;
  server_url: string;
  window_width?: number | null;
  window_height?: number | null;
}

export interface ServerProbe {
  ok: boolean;
  items: number | null;
  error: string | null;
}

export interface PathsInfo {
  data_dir: string;
  downloads_dir: string;
  log_file: string;
  catalog_local: string;
}

export interface CatalogProgress {
  running: boolean;
  done: number;
  total: number;
}

export type CliCommand =
  | { action: 'show' }
  | { action: 'folder'; path: string }
  | { action: 'download'; url: string }
  | { action: 'open'; path: string }
  | { action: 'open_item'; kind: 'program' | 'driver' | string; id: string }
  | { action: 'open_driver_updater' }
  | { action: 'self_update' };

export interface Bootstrap {
  app_version: string;
  settings: AppSettings;
  programs: ItemView[];
  drivers: ItemView[];
  library: LibraryListing;
  scan: ScanReport;
  driver_updater: DriverUpdaterState;
  news: NewsFeed;
  downloads: DownloadJobView[];
  tools: ToolsStatus;
  app_update: AppUpdateInfo | null;
  catalog_progress: CatalogProgress;
  catalog_meta: CatalogMeta;
  catalog_categories: CategoryDef[];
  catalog_tags: TagDef[];
  library_override?: string | null;
  pending_cli?: CliCommand | null;
  paths: PathsInfo;
}

export interface CatalogRefreshResult {
  resolved: number;
  failed: number;
  total: number;
  errors: Record<string, string>;
}

export interface DownloadStartResult {
  mode: 'builtin' | 'hyperdownload' | string;
  job?: DownloadJobView | null;
  gid?: string | null;
}

export interface ResolveOutcome {
  release: ResolvedRelease | null;
  error?: string | null;
}

export type AppEvent =
  | { type: 'scan_started' }
  | { type: 'scan_finished'; report: ScanReport }
  | { type: 'driver_scan_progress'; stage: string }
  | { type: 'driver_scan_finished'; report: DriverScanReport }
  | { type: 'driver_update_state'; job: DriverUpdateJob }
  | {
      type: 'catalog_progress';
      done: number;
      total: number;
      item_id: string;
      name: string;
      version?: string | null;
      error?: string | null;
    }
  | { type: 'catalog_finished'; resolved: number; failed: number; total: number }
  | { type: 'catalog_reloaded'; generated_at?: string | null }
  | { type: 'download_progress'; job: DownloadJobView }
  | { type: 'download_state'; job: DownloadJobView }
  | { type: 'library_changed'; listing: LibraryListing }
  | { type: 'news_updated' }
  | { type: 'tools_changed'; tools: ToolsStatus }
  | { type: 'app_update'; info: AppUpdateInfo }
  | { type: 'app_update_progress'; received: number; total?: number | null; state: string }
  | { type: 'toast'; level: ToastLevel; title: string; message: string }
  | { type: 'notice'; title: string; message: string }
  | { type: 'cli_command'; command: CliCommand }
  | { type: 'settings_changed'; settings: AppSettings };

export type ToastLevel = 'info' | 'success' | 'warning' | 'error';

export interface ToastItem {
  id: number;
  level: ToastLevel;
  title: string;
  message: string;
  /** Технические подробности ошибки (показываются в раскрывающемся блоке). */
  details?: string;
}
