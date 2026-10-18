import { mount } from 'svelte';
import '@fontsource/barlow/400.css';
import '@fontsource/barlow/500.css';
import '@fontsource/barlow/600.css';
import '@fontsource/barlow/700.css';
import '@fontsource/barlow-condensed/600.css';
import '@fontsource/barlow-condensed/700.css';
import '@fontsource/jetbrains-mono/400.css';
import './app.css';
import App from './App.svelte';

// The webview's own context menu (Reload, Inspect…) makes no sense in a desktop app.
if (!import.meta.env.DEV) window.addEventListener('contextmenu', (e) => e.preventDefault());

export default mount(App, { target: document.getElementById('app')! });
