import { listen } from '@tauri-apps/api/event';
import { getCurrentWebview } from '@tauri-apps/api/webview';
import { api, type Issue, type DownloadProgress, type InstallPreview, type InstallTarget, type LogLine, type MergeDone, type Progress, type Snapshot } from './api';

export type View = 'mods' | 'browse' | 'performance' | 'settings';
export type Toast = { id: number; kind: 'ok' | 'warn' | 'error'; text: string };
export type ConfirmRequest = { title: string; body: string; confirm: string; cancel: string; danger?: boolean; resolve: (ok: boolean) => void };
export type PromptRequest = { title: string; label: string; value: string; confirm: string; resolve: (v: string | null) => void };

function errorText(e: unknown): string {
  return typeof e === 'string' ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

export const LAYOUT_DEFAULTS = { details: 340, bottom: 150, modList: 'showcase' as 'showcase' | 'list' };

/** Panel sizes and the mod list's look, remembered in this browser profile (a convenience; defaults if unavailable). */
function loadLayout(): typeof LAYOUT_DEFAULTS {
  try {
    return { ...LAYOUT_DEFAULTS, ...JSON.parse(localStorage.getItem('acmm-layout') ?? '{}') };
  } catch {
    return { ...LAYOUT_DEFAULTS };
  }
}

class Store {
  layout = $state(loadLayout());
  constructor() {
    $effect.root(() => {
      $effect(() => {
        const json = JSON.stringify(this.layout);
        try {
          localStorage.setItem('acmm-layout', json);
        } catch {
          // Not saved; sizes reset next launch.
        }
      });
    });
  }
  snap = $state<Snapshot | null>(null);
  log = $state<LogLine[]>([]);
  progress = $state<Progress | null>(null);
  view = $state<View>('mods');
  selectedId = $state<string | null>(null);
  toasts = $state<Toast[]>([]);
  install = $state<InstallPreview | null>(null);
  installBusy = $state(0);
  confirmReq = $state<ConfirmRequest | null>(null);
  promptReq = $state<PromptRequest | null>(null);
  dragOver = $state(false);
  bottomTab = $state<'log' | 'install' | 'deploy'>('log');
  bottomOpen = $state(false);
  download = $state<DownloadProgress>(null);
  /** Bumped after installs so views showing GameBanana state refresh. */
  gbVersion = $state(0);
  /** GameBanana mod to show when the Browse view opens. */
  browseFocus = $state<number | null>(null);
  conflictsOpen = $state(false);
  extractOpen = $state(false);
  aboutOpen = $state(false);
  /** The bug report being shown, before it's copied. */
  report = $state<string | null>(null);
  /** The setup guide: opens by itself until "how you play" is answered. */
  setupOpen = $state(false);
  shareMode = $state<'export' | 'import' | null>(null);
  /** Mod being packaged for sharing. */
  packageId = $state<string | null>(null);
  /** Result of a mod check; `forApply` when it interrupted an Apply. */
  check = $state<{ issues: Issue[]; forApply: boolean } | null>(null);
  /** Asset ids to pre-fill the Extract dialog with. */
  extractPreset = $state<string[]>([]);
  private queue: { path: string; optionOf?: string }[] = [];
  private toastId = 0;

  get mods() {
    return this.snap?.mods ?? [];
  }

  get selected() {
    return this.mods.find((m) => m.id === this.selectedId) ?? null;
  }

  /** The Mods view with the selected mod's picture filling the window. */
  get showcase() {
    return this.view === 'mods' && this.layout.modList === 'showcase' && this.mods.length > 0;
  }

  get isRecomp() {
    return this.snap?.settings.target_mode === 'recomp';
  }

  async init() {
    await this.refresh();
    this.log = await api.getLog();
    const hash = location.hash.slice(1) as View;
    if (['mods', 'browse', 'performance', 'settings'].includes(hash)) this.view = hash;
    if (this.isRecomp && this.view === 'performance') this.view = 'mods';
    if (!this.snap?.settings.romfs) this.view = 'settings';
    if (this.snap?.settings.target_mode === null) this.setupOpen = true;
    if (hash === ('check' as View)) setTimeout(() => this.runCheck(), 1500);
    if (hash === ('about' as View)) this.aboutOpen = true;
    this.selectedId = this.mods[0]?.id ?? null;
    // The screen size picks how much the emulator scales the game (Performance presets).
    const screenHeight = Math.round(window.screen.height * window.devicePixelRatio);
    if (screenHeight > 0 && this.snap?.settings.screen_height !== screenHeight) api.updateSettings({ screen_height: screenHeight }).catch(() => {});

    await listen('state-changed', () => this.refresh());
    await this.refresh(); // For anything that changed before we were listening.
    await listen<LogLine>('log', (e) => {
      this.log.push(e.payload);
      if (this.log.length > 3000) this.log.splice(0, 500);
    });
    await listen<Progress>('progress', (e) => (this.progress = e.payload));
    await listen<DownloadProgress>('download-progress', (e) => (this.download = e.payload));
    await listen<MergeDone>('merge-done', (e) => {
      this.progress = null;
      if (e.payload.ok) {
        this.toast(e.payload.warnings ? 'warn' : 'ok', e.payload.message + (e.payload.warnings ? ` · ${e.payload.warnings} warning(s), see Log` : ''));
      } else {
        this.toast('error', `Apply failed: ${e.payload.message}`);
        this.bottomOpen = true;
        this.bottomTab = 'log';
      }
    });
    const problems = await api.takeProblems();
    if (problems.length) {
      // Not awaited: the app keeps starting behind the dialog.
      this.confirm("Some of ACMM's files couldn't be read", problems.join('\n\n'), 'Open data folder', false, 'Close').then((open) => {
        if (open && this.snap) this.run(() => api.openPath(this.snap!.app_dir));
      });
    }
    await getCurrentWebview().onDragDropEvent((e) => {
      const p = e.payload;
      if (p.type === 'enter' || p.type === 'over') this.dragOver = true;
      else if (p.type === 'leave') this.dragOver = false;
      else if (p.type === 'drop') {
        this.dragOver = false;
        this.view = 'mods';
        p.paths.forEach((path) => this.queueInstall(path));
      }
    });
  }

  async refresh() {
    try {
      this.snap = await api.getState();
      document.documentElement.dataset.theme = this.snap.settings.dark_mode ? 'dark' : 'light';
      document.documentElement.dataset.accent = this.snap.settings.accent || 'malice';
      if (this.selectedId && !this.mods.some((m) => m.id === this.selectedId)) {
        this.selectedId = this.mods[0]?.id ?? null;
      }
    } catch (e) {
      this.toast('error', errorText(e));
    }
  }

  /** Run a backend call, surfacing failures as a toast. */
  async run<T>(fn: () => Promise<T>, success?: string): Promise<T | undefined> {
    try {
      const r = await fn();
      if (success) this.toast('ok', success);
      return r;
    } catch (e) {
      this.toast('error', errorText(e));
      return undefined;
    }
  }

  toast(kind: Toast['kind'], text: string) {
    const id = ++this.toastId;
    this.toasts.push({ id, kind, text });
    setTimeout(() => (this.toasts = this.toasts.filter((t) => t.id !== id)), kind === 'ok' ? 4500 : 8000);
  }

  confirm(title: string, body: string, confirm = 'Confirm', danger = false, cancel = 'Cancel'): Promise<boolean> {
    return new Promise((resolve) => (this.confirmReq = { title, body, confirm, cancel, danger, resolve }));
  }

  prompt(title: string, label: string, value = '', confirm = 'OK'): Promise<string | null> {
    return new Promise((resolve) => (this.promptReq = { title, label, value, confirm, resolve }));
  }

  /** Open the install dialog for a file; with `optionOf`, set up to add it as that mod's option. */
  queueInstall(path: string, optionOf?: string) {
    this.queue.push({ path, optionOf });
    this.pump();
  }

  async pump() {
    if (this.install || this.installBusy > 0) return;
    const next = this.queue.shift();
    if (!next) return;
    this.installBusy++;
    try {
      const preview = await api.prepareInstall(next.path);
      this.install = { ...preview, option_of: next.optionOf };
    } catch (e) {
      this.toast('error', errorText(e));
    } finally {
      this.installBusy--;
    }
    if (!this.install) this.pump();
  }

  async finishInstall(choices: number[] | null, target: InstallTarget = { kind: 'new' }) {
    const preview = this.install;
    this.install = null;
    if (!preview) return;
    if (choices === null) {
      await api.cancelInstall(preview.token);
    } else {
      this.installBusy++;
      const id = await this.run(() => api.commitInstall(preview.token, choices, preview.meta, target));
      this.installBusy--;
      if (id) {
        this.selectedId = id;
        this.gbVersion++;
        const what = target.kind === 'replace' ? 'Updated' : target.kind === 'add_option' ? 'Added an option to' : 'Installed';
        this.toast('ok', `${what} ${target.kind === 'new' ? preview.meta.name : (preview.existing?.name ?? preview.meta.name)}`);
      }
    }
    this.pump();
  }

  /** Download a GameBanana file and open the install dialog for it. */
  async installFromGameBanana(modId: number, fileId: number) {
    if (this.install || this.installBusy > 0) {
      this.toast('warn', 'Finish the current install first.');
      return;
    }
    this.installBusy++;
    try {
      this.install = await api.gbInstall(modId, fileId);
    } catch (e) {
      this.toast('error', errorText(e));
    } finally {
      this.installBusy--;
      this.download = null;
    }
    if (!this.install) this.pump(); // Files dropped meanwhile.
  }

  get installing() {
    return this.installBusy > 0 || this.queue.length > 0;
  }

  /** Run the mod check and show the results. */
  async runCheck() {
    const issues = await this.run(() => api.checkMods());
    if (issues) this.check = { issues, forApply: false };
  }

  async apply(skipCheck = false) {
    if (!skipCheck && this.snap?.settings.romfs && this.snap.merged_output) {
      const issues = await this.run(() => api.checkMods());
      if (issues?.some((i) => i.severity !== 'info')) {
        this.check = { issues, forApply: true };
        return;
      }
    }
    if (!this.snap?.settings.romfs) {
      this.toast('error', 'Set your game files in Settings first.');
      this.view = 'settings';
      return;
    }
    if (!this.snap.merged_output) {
      this.toast('error', 'Choose where the merged mod goes in Settings first.');
      this.view = 'settings';
      return;
    }
    this.progress = { fraction: 0, message: 'Starting' };
    const ok = await this.run(() => api.apply());
    if (ok === undefined) this.progress = null;
  }

  async launchRecomp(rebuild: boolean) {
    await this.run(() => api.launchRecomp(rebuild), rebuild ? 'Rebuild queued — launching Cataclysm Era' : 'Launching Cataclysm Era');
  }
}

export const store = new Store();
