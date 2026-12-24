// User actions shared by menus, toolbars and panels.
import { open } from '@tauri-apps/plugin-dialog';
import { openUrl } from '@tauri-apps/plugin-opener';
import { api } from './api';
import { store } from './store.svelte';

export async function installArchives() {
  const picked = await open({ title: 'Install mod archive', multiple: true, filters: [{ name: 'Mod archives', extensions: ['zip', '7z', 'rar'] }] });
  for (const p of picked ?? []) store.queueInstall(p);
}

export async function installFolder() {
  const dir = await open({ title: 'Install mod folder', directory: true });
  if (dir) store.queueInstall(dir);
}

export async function importFolder(dir?: string) {
  const target = dir ?? (await open({ title: 'Folder that contains mod folders', directory: true }));
  if (!target) return;
  store.installBusy++;
  const n = await store.run(() => api.importFolder(target));
  store.installBusy--;
  if (n !== undefined) store.toast('ok', `Imported ${n} mod(s). Turn them off in your emulator so only the merged mod loads.`);
}

export async function removeMod(id: string) {
  const m = store.mods.find((x) => x.id === id);
  if (!m) return;
  if (await store.confirm('Uninstall mod?', `"${m.name}" will be deleted from your library.`, 'Uninstall', true)) {
    await store.run(() => api.removeMod(id), `Uninstalled ${m.name}`);
  }
}

export async function newProfile(copy: boolean) {
  const name = await store.prompt(copy ? 'Duplicate profile' : 'New profile', 'Profile name', copy ? `${store.snap?.settings.current_profile} copy` : '');
  if (name) await store.run(() => api.profileCreate(name, copy));
}

export async function renameProfile() {
  const cur = store.snap?.settings.current_profile;
  if (!cur) return;
  const name = await store.prompt('Rename profile', 'Profile name', cur, 'Rename');
  if (name && name !== cur) await store.run(() => api.profileRename(cur, name));
}

export async function deleteProfile() {
  const cur = store.snap?.settings.current_profile;
  if (!cur) return;
  if (await store.confirm('Delete profile?', `Profile "${cur}" will be deleted. Installed mods are kept.`, 'Delete', true)) {
    await store.run(() => api.profileDelete(cur));
  }
}

export async function setAllEnabled(enabled: boolean) {
  await store.run(async () => {
    for (const m of store.mods) if (m.enabled !== enabled) await api.setEnabled(m.id, enabled);
  });
}

export async function clearOutput() {
  if (await store.confirm('Remove merged mod?', 'Files written by the last Apply will be deleted from the output folder. Nothing else is touched.', 'Remove', true)) {
    const n = await store.run(() => api.clearOutput());
    if (n !== undefined) store.toast('ok', `Removed the merged mod (${n} files)`);
  }
}

export function openLink(url: string) {
  store.run(() => openUrl(url));
}

export function openFolder(path: string | null | undefined) {
  if (path) store.run(() => api.openPath(path));
}

/** Show the bug report, to read before copying it. */
export async function showReport() {
  store.report = (await store.run(api.bugReport)) ?? null;
}

/** Open the Extract dialog with the original versions of everything a mod replaces. */
export async function extractOriginals(id: string) {
  const ids = await store.run(() => api.modAssetIds(id));
  if (!ids) return;
  if (!ids.length) {
    store.toast('warn', 'This mod replaces no game assets (only patches or other files).');
    return;
  }
  store.extractPreset = ids;
  store.extractOpen = true;
}
