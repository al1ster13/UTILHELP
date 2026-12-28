import type {
  CatalogMeta,
  DriverUpdaterState,
  LibraryListing,
  LibraryFile,
  NewsFeed,
  PageId,
  PathsInfo,
  ScanReport,
  ToolsStatus,
} from './types';

export const EMPTY_SCAN: ScanReport = {
  scanned_at: '',
  installed_programs: [],
  installed_drivers: [],
  hardware: {
    hostname: '',
    user_name: '',
    os: { name: 'Windows', display_version: null, build: null, arch: 'x64' },
    cpu: { name: '', vendor: 'unknown', threads: 0 },
    memory: { total_mb: 0, available_mb: 0 },
    gpus: [],
    disks: [],
    gpu_vendor: 'unknown',
    cpu_vendor: 'unknown',
  },
  programs: {},
  drivers: {},
};

export const EMPTY_TOOLS: ToolsStatus = {
  rustyfiles_path: null,
  rustyfiles_found: false,
  hyperdownload_path: null,
  hyperdownload_found: false,
  hyperdownload_running: false,
  rarchive_bundled: true,
  external_tool_registered: false,
  downloads_dir: '',
};

export const EMPTY_LIBRARY: LibraryListing = { dir: '', files: [], stats: { files: 0, total_bytes: 0 } };
export const EMPTY_NEWS: NewsFeed = { items: [], source: 'builtin', fetched_at: '', offline: true };
export const EMPTY_PATHS: PathsInfo = { data_dir: '', downloads_dir: '', log_file: '', catalog_local: '' };
export const EMPTY_CATALOG_META: CatalogMeta = {
  source: 'builtin',
  generated_at: null,
  fetched_at: null,
  remote_loaded: false,
  local_loaded: false,
  error: null,
};

export const EMPTY_DRIVER_UPDATER: DriverUpdaterState = {
  report: { scanned_at: '', installed_count: 0, items: [], warnings: [] },
  job: null,
  scanning: false,
};

export const PAGES: PageId[] = ['overview', 'programs', 'drivers', 'library', 'news', 'settings'];

export type LibraryConfirmState =
  | { type: 'deleteFile'; file: LibraryFile }
  | { type: 'deleteAll' }
  | null;
