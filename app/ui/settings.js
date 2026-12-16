import {
  FOLDER, accountIcon, closeDialog, copyDetails, dialogButtons, html, icon, invoke, notify, openDialog, plural, shown, size, state, t,
} from "./ui.js";
import { lookForMore } from "./accounts.js";
import { run, show } from "./main.js";

const LANGUAGE_NAMES = { en: "English", es: "Español", pt: "Português" };

let problems = null;
let moreAboutLinks = false;
let removed = [];
const usage = new Map();

const toggle = (label, on, action) =>
  html`<div class="line"><b class="grow">${label}</b><button type="button" class="switch" role="switch" data-do="${action}" data-key="${action}" aria-checked="${String(on)}" aria-label="${label}"><i></i></button></div>`;

export function generalPage() {
  const health = problems === null ? html`<span class="muted">${t("health_detail")}</span>`
    : problems.length ? problems.map((problem) => html`<span class="warn">${problem}</span>`)
    : html`<span class="ok">${t("health_ok")}</span>`;
  return html`<h1>${t("page_general")}</h1>
    <div class="card">${toggle(t("start_at_login"), state.start_at_login, "toggle-login")}
      <div class="line"><b class="grow" id="language-label">${t("language")}</b><select class="field" data-change="language" data-key="language" aria-labelledby="language-label" style="width: 190px">
        <option value="">${t("language_system")}</option>${state.languages.map((code) =>
          html`<option value="${code}" ${code === state.language_setting ? "selected" : ""}>${LANGUAGE_NAMES[code] ?? code}</option>`)}</select></div></div>
    <div class="card">
      <div class="line"><div class="grow"><b>${t("look_for_accounts")}</b><br><span class="muted">${t("look_for_accounts_detail")} <span class="mono">~/.claude-*</span></span></div><button type="button" class="button" data-do="start-setup" data-key="start-setup">${t("look")}</button></div>
      <div class="line"><div class="grow column" role="status"><b>${t("health_title")}</b>${health}</div><button type="button" class="button" data-do="check-health" data-key="check-health">${t("health_run")}</button></div>
    </div>`;
}

const LINKS = {
  active: ["ok", "✓", "links_active", null, null],
  recovering: ["muted", "…", "links_recovering", null, null],
  taken: ["warn", "!", "links_taken", "links_may_go_astray", ["recover-links", "repair"]],
  off: ["warn", "!", "links_off", "links_may_go_astray", ["links-on", "turn_on"]],
  "one-account": ["idle", "", "links_idle", "links_idle_detail", ["add", "add_account"]],
};

export const linksNeedAttention = () => state.links === "taken" || state.links === "off";

export function linksPage() {
  const [tone, mark, title, detail, button] = LINKS[state.links];
  const several = state.profiles.length > 1;
  return html`<h1>${t("links_title")}</h1>
    <div class="card"><div class="line" style="min-height: 72px"><span class="ring ${tone}" aria-hidden="true">${mark}</span>
      <div class="grow" role="status"><h2 class="${tone === "warn" ? "warn" : ""}">${t(title)}</h2>${detail && html`<span class="muted">${t(detail)}</span>`}</div>
      ${button && html`<button type="button" class="button ${tone === "warn" ? "primary" : ""}" data-do="${button[0]}" data-key="${button[0]}">${t(button[1])}</button>`}</div></div>
    ${several && state.links !== "off" && html`<p class="muted">${t("links_asks")}</p>`}
    <div class="column gap"><button type="button" class="link" data-do="more-links" data-key="more-links" aria-expanded="${String(moreAboutLinks)}">${t(moreAboutLinks ? "less_information" : "more_information")}</button>
      ${moreAboutLinks && html`<p class="muted">${t("links_explained")}</p>${several && state.links !== "off" && html`<div><button type="button" class="button" data-do="links-off" data-key="links-off">${t("turn_off")}</button></div>`}`}</div>`;
}

export function spacePage() {
  const used = (p) => {
    const known = usage.get(p.id);
    if (!known) return t("calculating");
    return [plural("sessions", known.sessions), `${t("claude_desktop")} ${size(known.data_bytes)}`, known.settings_bytes !== null && `${t("terminal")} ${size(known.settings_bytes)}`].filter(Boolean).join(" · ");
  };
  const gone = (item) => html`<div class="line"><div class="grow"><b>${item.name}</b><br><span class="muted number">${
    [size(item.bytes), item.kept_folder ? t("folder_stays", { folder: shown(item.kept_folder) }) : plural("sessions", item.sessions)].join(" · ")}</span></div>
    <button type="button" class="button" data-do="restore" data-id="${item.id}" data-key="restore-${item.id}" aria-label="${t("space_restore")}: ${item.name}">${t("space_restore")}</button>
    <button type="button" class="button danger" data-do="ask-free" data-id="${item.id}" data-key="free-${item.id}" aria-label="${t("space_free")}: ${item.name}">${t("space_free")}</button></div>`;
  return html`<h1>${t("page_space")}</h1>
    ${state.profiles.length > 0 && html`<div class="card">${state.profiles.map((p) => html`<div class="line small" style="padding-right: 8px">${accountIcon(p.pid ? { ...p, pid: null } : p, "small")}<b class="grow cut">${p.name}</b><span class="muted number">${used(p)}</span>
      <button type="button" class="icon-button" data-do="finder" data-id="${p.id}" data-key="finder-${p.id}" aria-label="${t("show_in_finder", { name: p.name })}" title="${t("show_in_finder", { name: p.name })}">${icon(FOLDER)}</button></div>`)}</div>`}
    ${removed.length > 0 && html`<div class="column gap"><h2>${t("removed_accounts")}</h2><div class="card">${removed.map(gone)}</div></div>`}`;
}

/** Sizes arrive one account at a time: the original folders can hold many gigabytes. */
export async function loadSpace() {
  removed = await invoke("space");
  show();
  for (const { id } of state.profiles) {
    const known = await invoke("usage", { id }).catch(() => null);
    if (known) usage.set(id, known);
    show();
  }
}

function askFree(item) {
  const title = t("free_title", { name: item.name });
  const lost = item.kept_folder ? t("free_keeps_sessions", { size: size(item.bytes), folder: shown(item.kept_folder) })
    : t("free_loses_sessions", { size: size(item.bytes), sessions: plural("sessions", item.sessions) });
  openDialog(title, html`<form><div class="column tight"><h2>${title}</h2><p class="muted number">${lost}</p></div>${dialogButtons(t("space_free_confirm"), { danger: true })}</form>`, {
    submit: () => run(async () => {
      await invoke("free_space", { id: item.id });
      closeDialog();
      removed = await invoke("space");
      notify(t("space_freed", { name: item.name }));
    }),
  });
}

export function aboutPage() {
  return html`<h1>${t("page_about")}</h1><div class="card">
    <div class="line"><div class="grow"><b>Twiins ${state.version}</b>${state.build && html` <span class="tag">${t("test_build", { build: state.build })}</span>`}<br><span class="muted">${t("not_affiliated")}</span></div>
      ${state.releases_url && html`<button type="button" class="button" data-do="versions" data-key="versions" title="${t("version_detail")}">${t("see_versions")}</button>`}</div>
    <div class="line"><div class="grow"><b>${t("report_problem")}</b></div><button type="button" class="button" data-do="copy-details" data-key="copy-details">${t("copy_details")}</button></div></div>`;
}

export const settingsActions = {
  "toggle-login": () => run(() => invoke("set_start_at_login", { on: !state.start_at_login })),
  "check-health": () => run(async () => { problems = await invoke("health_check"); }),
  "recover-links": () => run(() => invoke("recover_links")),
  "links-on": () => run(() => invoke("set_link_handling", { on: true })),
  "links-off": () => run(() => invoke("set_link_handling", { on: false })),
  "more-links": () => { moreAboutLinks = !moreAboutLinks; show(); },
  finder: ({ dataset }) => run(() => invoke("show_in_finder", { id: dataset.id })),
  restore: ({ dataset }) => run(async () => {
    const restored = await invoke("restore_removed", { id: dataset.id });
    notify(t("space_restored", { name: restored.name }));
    await Promise.all([lookForMore(), loadSpace()]);
  }),
  "ask-free": ({ dataset }) => askFree(removed.find((item) => item.id === dataset.id)),
  versions: () => invoke("open_releases"),
  "copy-details": () => run(() => copyDetails("none")),
};

export const setLanguage = (language) => run(() => invoke("set_language", { language: language || null }));
