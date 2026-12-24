import { invoke } from '@tauri-apps/api/core';

export type TargetMode = 'recomp' | 'emulator';

export type RecompInstall = {
  root: string;
  exe: string | null;
  mods_dir: string;
  extracted_romfs: string | null;
  extracted_exefs: string | null;
};

export type RebuildStatus = {
  needs_rebuild: boolean;
  pending_files: string[];
  can_launch: boolean;
};

export type Settings = {
  target_mode: TargetMode | null;
  recomp_dir: string | null;
  romfs: string | null;
  output_dir: string | null;
  output_subfolder: boolean;
  merged_name: string;
  current_profile: string;
  dark_mode: boolean;
  accent: string;
  perf: PerfSettings;
  applied_perf: PerfSettings | null;
  applied_output: string | null;
  game_source: GameSource | null;
  screen_height: number | null;
};

export type GameSource = { files: string[]; keys: string; version: string | null; build_id: string | null; dlc_packs: number[] };

/** Executable build the Performance panel's patches are made for (game 1.3.0). */
export const PERF_BUILD = 'C3CF52BF2B05D7310884971B50BCCCB8974577BC';

export type PerfSettings = {
  enabled: boolean;
  preset: string;
  fps60: boolean;
  dynamic_fps: boolean;
  resolution: [number, number] | null;
  wide_hud: boolean;
  fxaa_off: boolean;
  sharper_textures: boolean;
  no_depth_of_field: boolean;
  no_bloom: boolean;
  no_motion_blur: boolean;
  far_draw: boolean;
};

/** GameBanana pages the Performance panel is built from (acmm-core perf::SOURCE_MODS). */
export const PERF_SOURCE_MODS = [505372, 505375, 505373];

export type ModRow = {
  id: string;
  name: string;
  version: string;
  author: string;
  category: string;
  description: string;
  url: string;
  source: string;
  enabled: boolean;
  preview_at: number | null;
  assets: number;
  rdbs: string[];
  files: number;
  size: number;
  warnings: string[];
  unknown: number;
  wins: number;
  loses: number;
  options: string[];
  active_option: number;
  parts: boolean;
  parts_on: boolean[];
  gb_id: number | null;
  update: boolean;
  dlc: number[];
};

export type Snapshot = {
  settings: Settings;
  merged_output: string | null;
  output_has_merge: boolean;
  output_stale: boolean;
  profiles: string[];
  mods: ModRow[];
  pending: number;
  merging: boolean;
  index: { ready: boolean; loading: boolean; rdbs: number; assets: number; error: string | null };
  recomp: RebuildStatus | null;
  app_dir: string;
  version: string;
  new_version: { version: string; url: string } | null;
};

export type ModMeta = {
  name: string;
  version: string;
  author: string;
  description: string;
  url: string;
  category: string;
  preview?: string | null;
  source?: string;
  installed_at?: number;
};

export type ModDetails = { files: string[]; patches: Record<string, number>; unknown: string[]; dir: string };
export type ExistingMod = { id: string; name: string; options: string[]; same_file: number | null; gb_files: (number | null)[]; takes_parts: boolean };
export type InstallPreview = { token: number; source: string; options: string[]; meta: ModMeta; preview: string | null; existing: ExistingMod | null; parts: boolean;
  /** Set by the app (not the backend): add it as an option of this mod. */
  option_of?: string;
};
export type InstallTarget = { kind: 'new' } | { kind: 'add_option'; id: string; part: boolean } | { kind: 'replace'; id: string; option: number };

export type GbSort = 'MostDownloaded' | 'Newest' | 'LatestUpdated' | 'MostLiked' | 'MostViewed';
export type GbRow = {
  id: number;
  name: string;
  author: string;
  version: string;
  url: string;
  added: number;
  modified: number;
  likes: number;
  views: number;
  obsolete: boolean;
  thumb: string | null;
  installed: string | null;
  update: boolean;
};
export type GbFile = { id: number; name: string; size: number; added: number; downloads: number; url: string; md5: string; description: string };
export type GbPage = {
  summary: Omit<GbRow, 'installed' | 'update'>;
  downloads: number;
  category: string;
  html: string;
  images: { thumb: string; medium: string; large: string }[];
  files: GbFile[];
  installed: ExistingMod[];
  update: boolean;
};
export type LauncherStatus = { supported: boolean; installed: boolean; current: boolean; system: boolean; path: string | null };
export type Fix =
  | { kind: 'disable_mod' }
  | { kind: 'uninstall' }
  | { kind: 'open_settings' }
  | { kind: 'open_performance' }
  | { kind: 'game_banana'; gb_id: number }
  | { kind: 'import_and_disable'; dir: string; folders: string[] }
  | { kind: 'use_as_parts' };
export type Issue = { severity: 'info' | 'warning' | 'error'; mod_id: string | null; mod_name: string | null; title: string; detail: string; fixes: Fix[] };
export type PlannedMod = { name: string; enabled: boolean; plan: { kind: 'installed'; id: string } | { kind: 'download'; mod_id: number; files: number[] } | { kind: 'missing' } };
export type ImportPreview = { name: string; game_version: string | null; has_perf: boolean; mods: PlannedMod[] };
export type PackageResult = { report: { zip: string; standalone: string | null; files: number; bytes: number }; issues: Issue[] };
export type ExtractReport = { written: string[]; errors: [string, string][]; test_mod: string | null };
export type DownloadProgress = { file: string; received: number; total: number } | null;
export type LogLine = { level: 'info' | 'warn' | 'error' | 'success'; text: string };
export type Conflict = { kind: 'asset' | 'rdb' | 'patch' | 'file'; key: string; winner: string; losers: string[]; /** Mod ids, the winner first. */ mods: string[] };
export type Emulator = { name: string; path: string; subfolder: boolean; exists: boolean };
export type Progress = { fraction: number; message: string };
export type MergeDone = { ok: boolean; message: string; warnings: number };

export type SettingsPatch = Partial<{
  target_mode: TargetMode;
  recomp_dir: string | null;
  output_dir: string | null;
  output_subfolder: boolean;
  merged_name: string;
  dark_mode: boolean;
  accent: string;
  screen_height: number;
}>;

export type Tier = 'low' | 'mid' | 'high';
export type EmulatorInfo = {
  name: string;
  writable: boolean;
  config: string;
  hardware: { gpu: string | null; vram_mb: number | null; ram_mb: number; threads: number };
  recommended: Tier;
  tier: Tier | null;
  changes: { label: string; from: string | null; to: string }[];
  warnings: string[];
  has_backup: boolean;
};

export const api = {
  getState: () => invoke<Snapshot>('get_state'),
  takeProblems: () => invoke<string[]>('take_problems'),
  bugReport: () => invoke<string>('bug_report'),
  getLog: () => invoke<LogLine[]>('get_log'),
  getModDetails: (id: string) => invoke<ModDetails>('get_mod_details', { id }),
  getPreview: (id: string) => invoke<string | null>('get_preview', { id }),
  setEnabled: (id: string, enabled: boolean) => invoke<void>('set_enabled', { id, enabled }),
  moveMod: (id: string, to: number) => invoke<void>('move_mod', { id, to }),
  cancelChanges: () => invoke<void>('cancel_changes'),
  profileSelect: (name: string) => invoke<void>('profile_select', { name }),
  profileCreate: (name: string, copyCurrent: boolean) => invoke<string>('profile_create', { name, copyCurrent }),
  profileRename: (old: string, next: string) => invoke<void>('profile_rename', { old, new: next }),
  profileDelete: (name: string) => invoke<void>('profile_delete', { name }),
  prepareInstall: (path: string) => invoke<InstallPreview>('prepare_install', { path }),
  commitInstall: (token: number, choices: number[], meta: ModMeta, target: InstallTarget) =>
    invoke<string>('commit_install', { token, choices, meta, target }),
  setOption: (id: string, index: number) => invoke<void>('set_option', { id, index }),
  setPart: (id: string, index: number, on: boolean) => invoke<void>('set_part', { id, index, on }),
  setPartsMode: (id: string, parts: boolean) => invoke<void>('set_parts_mode', { id, parts }),
  removeOption: (id: string, index: number) => invoke<void>('remove_option', { id, index }),
  gbList: (sort: GbSort) => invoke<GbRow[]>('gb_list', { sort }),
  gbPage: (id: number) => invoke<GbPage>('gb_page', { id }),
  gbInstall: (modId: number, fileId: number) => invoke<InstallPreview>('gb_install', { modId, fileId }),
  cancelInstall: (token: number) => invoke<void>('cancel_install', { token }),
  importFolder: (dir: string) => invoke<number>('import_folder', { dir }),
  removeMod: (id: string) => invoke<void>('remove_mod', { id }),
  updateMeta: (id: string, meta: ModMeta) => invoke<void>('update_meta', { id, meta }),
  setPreviewImage: (id: string, path: string) => invoke<void>('set_preview_image', { id, path }),
  setCategory: (id: string, category: string) => invoke<void>('set_category', { id, category }),
  getConflicts: () => invoke<Conflict[]>('get_conflicts'),
  extractAssets: (ktids: string[], dest: string | null, testMod: boolean) => invoke<ExtractReport>('extract_assets', { ktids, dest, testMod }),
  modAssetIds: (id: string) => invoke<string[]>('mod_asset_ids', { id }),
  checkMods: () => invoke<Issue[]>('check_mods'),
  checkOneMod: (id: string) => invoke<Issue[]>('check_one_mod', { id }),
  packageMod: (id: string, outDir: string, standalone: boolean) => invoke<PackageResult>('package_mod', { id, outDir, standalone }),
  exportProfile: (includePerf: boolean) => invoke<{ json: string; text: string }>('export_profile', { includePerf }),
  exportProfileFile: (path: string, includePerf: boolean) => invoke<void>('export_profile_file', { path, includePerf }),
  importPreview: (source: string) => invoke<ImportPreview>('import_preview', { source }),
  importProfile: (source: string, name: string, applyPerf: boolean) => invoke<{ profile: string; failed: string[] }>('import_profile', { source, name, applyPerf }),
  importAndDisable: (dir: string, folders: string[]) => invoke<string>('import_and_disable', { dir, folders }),
  emulatorInfo: () => invoke<EmulatorInfo | null>('emulator_info'),
  restoreEmulator: () => invoke<void>('restore_emulator'),
  launcherStatus: () => invoke<LauncherStatus>('launcher_status'),
  installLauncher: () => invoke<LauncherStatus>('install_launcher'),
  removeLauncher: () => invoke<LauncherStatus>('remove_launcher'),
  updateSettings: (patch: SettingsPatch) => invoke<void>('update_settings', { patch }),
  setRomfs: (path: string) => invoke<string>('set_romfs', { path }),
  setPerf: (perf: PerfSettings) => invoke<void>('set_perf', { perf }),
  detectGameFiles: () => invoke<{ files: string[]; keys: string[] }>('detect_game_files'),
  setGameFiles: (files: string[], keys: string) => invoke<GameSource>('set_game_files', { files, keys }),
  reindex: () => invoke<void>('reindex'),
  detectEmulators: () => invoke<Emulator[]>('detect_emulators'),
  detectDumps: () => invoke<string[]>('detect_dumps'),
  detectRecomps: () => invoke<RecompInstall[]>('detect_recomps'),
  setRecomp: (path: string) => invoke<RecompInstall>('set_recomp', { path }),
  launchRecomp: (rebuild: boolean) => invoke<void>('launch_recomp', { rebuild }),
  apply: () => invoke<void>('apply'),
  clearOutput: () => invoke<number>('clear_output'),
  openPath: (path: string) => invoke<void>('open_path', { path }),
  openUrl: (url: string) => invoke<void>('open_url', { url }),
};

/** File dialog filter. Linux tells .XCI from .xci, so list both. */
export const fileFilter = (name: string, ...extensions: string[]) => [{ name, extensions: extensions.flatMap((e) => [e, e.toUpperCase()]) }];

/** Same list as acmm-core's category::CATEGORIES. */
export const CATEGORIES = ['Performance', 'Graphics', 'Quality of life', 'Gameplay', 'Costumes', 'Weapons', 'Characters', 'Enemies', 'Audio', 'Interface', 'Other'];

export function shortDate(ts: number): string {
  return ts ? new Date(ts * 1000).toLocaleDateString(undefined, { year: 'numeric', month: 'short', day: 'numeric' }) : '—';
}

export function compact(n: number): string {
  return n >= 1e6 ? `${(n / 1e6).toFixed(1)}M` : n >= 1e3 ? `${(n / 1e3).toFixed(1)}k` : String(n);
}

export function humanSize(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e6) return `${(bytes / 1e6).toFixed(1)} MB`;
  if (bytes >= 1e3) return `${Math.round(bytes / 1e3)} KB`;
  return `${bytes} B`;
}
