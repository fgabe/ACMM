import { invoke } from '@tauri-apps/api/core';

export type Settings = {
  romfs: string | null;
  output_dir: string | null;
  output_subfolder: boolean;
  merged_name: string;
  current_profile: string;
  dark_mode: boolean;
  accent: string;
};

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
  has_preview: boolean;
  assets: number;
  rdbs: string[];
  files: number;
  size: number;
  warnings: string[];
  unknown: number;
  wins: number;
  loses: number;
};

export type Snapshot = {
  settings: Settings;
  merged_output: string | null;
  output_has_merge: boolean;
  profiles: string[];
  mods: ModRow[];
  pending: number;
  merging: boolean;
  index: { ready: boolean; loading: boolean; rdbs: number; assets: number; error: string | null };
  app_dir: string;
  version: string;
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
export type InstallPreview = { token: number; source: string; options: string[]; meta: ModMeta; preview: string | null };
export type LogLine = { level: 'info' | 'warn' | 'error' | 'success'; text: string };
export type Conflict = { kind: 'asset' | 'rdb' | 'file'; key: string; winner: string; losers: string[] };
export type Emulator = { name: string; path: string; subfolder: boolean; exists: boolean };
export type Progress = { fraction: number; message: string };
export type MergeDone = { ok: boolean; message: string; warnings: number };

export type SettingsPatch = Partial<{
  output_dir: string | null;
  output_subfolder: boolean;
  merged_name: string;
  dark_mode: boolean;
  accent: string;
}>;

export const api = {
  getState: () => invoke<Snapshot>('get_state'),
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
  commitInstall: (token: number, choice: number, meta: ModMeta) => invoke<string>('commit_install', { token, choice, meta }),
  cancelInstall: (token: number) => invoke<void>('cancel_install', { token }),
  importFolder: (dir: string) => invoke<number>('import_folder', { dir }),
  removeMod: (id: string) => invoke<void>('remove_mod', { id }),
  updateMeta: (id: string, meta: ModMeta) => invoke<void>('update_meta', { id, meta }),
  setPreviewImage: (id: string, path: string) => invoke<void>('set_preview_image', { id, path }),
  getConflicts: () => invoke<Conflict[]>('get_conflicts'),
  updateSettings: (patch: SettingsPatch) => invoke<void>('update_settings', { patch }),
  setRomfs: (path: string) => invoke<string>('set_romfs', { path }),
  reindex: () => invoke<void>('reindex'),
  detectEmulators: () => invoke<Emulator[]>('detect_emulators'),
  detectDumps: () => invoke<string[]>('detect_dumps'),
  apply: () => invoke<void>('apply'),
  clearOutput: () => invoke<number>('clear_output'),
  openPath: (path: string) => invoke<void>('open_path', { path }),
};

export function humanSize(bytes: number): string {
  if (bytes >= 1e9) return `${(bytes / 1e9).toFixed(1)} GB`;
  if (bytes >= 1e6) return `${(bytes / 1e6).toFixed(1)} MB`;
  if (bytes >= 1e3) return `${Math.round(bytes / 1e3)} KB`;
  return `${bytes} B`;
}
