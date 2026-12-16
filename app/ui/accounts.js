import {
  CLAUDE, accountIcon, closeDialog, colourPicker, commandButton, dialogButtons, html, invoke, nextColour,
  notify, openDialog, paint, plural, sameName, shown, size, state, t, $,
} from "./ui.js";
import { refresh, run, show } from "./main.js";
import { copySessions } from "./sessions.js";

const OPENING_TIMEOUT_MS = 30000;
const PREVIEW_AFTER_MS = 200;
const FIXABLE = ["warning_mixed_folders", "warning_beside_original", "warning_folder_missing"];
const SHORT_STATUS = {
  warning_wrong_folder: "status_wrong_folder",
  warning_opened_outside: "status_opened_outside",
  warning_outdated: "status_outdated",
  warning_mixed_folders: "status_mixed_folders",
  warning_beside_original: "status_beside_original",
  warning_folder_missing: "status_folder_missing",
};

const opening = new Map();
let reopening = null;
let menu = null;
let found = { folders: [], original: true };
let copyable = {};

export const account = (id) => state.profiles.find((profile) => profile.id === id);
export const needsAttention = () => state.profiles.some((p) => p.needs_reopen || fixFor(p));
export const isWaiting = () => opening.size > 0;
const fixFor = (p) => FIXABLE.find((code) => p.warnings.some((warning) => warning.code === code));
const otherAccount = (p) => state.profiles.find((other) => other.adopted && other.id !== p.id)?.name ?? t("another_account");

function isOpening(p) {
  const since = opening.get(p.id);
  if (since && (p.pid || Date.now() - since > OPENING_TIMEOUT_MS)) opening.delete(p.id);
  return opening.has(p.id) || reopening === p.id;
}

function status(p) {
  const problems = p.warnings.map(({ code, message }) =>
    html`<span class="warn" title="${message}">${SHORT_STATUS[code] ? t(SHORT_STATUS[code], { other: otherAccount(p) }) : message}</span>`);
  if (isOpening(p)) return html`<span class="muted">${t("opening")}</span>`;
  if (p.pid && !problems.length) return html`<span class="ok">${t("status_open")}</span>`;
  return problems.length ? problems : html`<span class="muted">${t("status_closed")}</span>`;
}

function mainButton(p) {
  const [action, label] = fixFor(p) ? ["ask-fix", t("fix")] : p.needs_reopen ? ["ask-reopen", t("reopen")] : ["open", p.pid ? t("show") : t("open")];
  return html`<button type="button" class="button" data-do="${action}" data-id="${p.id}" data-key="main-${p.id}" aria-label="${label}: ${p.name}" ${isOpening(p) ? "disabled" : ""}>${label}</button>`;
}

const hasOwnCommand = (p) => p.command && !p.command.usual && !p.command.taken && !p.no_terminal_command;
export const hasCommand = (p) => p.command?.usual || hasOwnCommand(p);

function menuItems(p) {
  const item = (action, label, style = "") => html`<button type="button" role="menuitem" class="item ${style}" data-do="${action}" data-id="${p.id}" data-key="${action}-${p.id}">${label}</button>`;
  return html`<div class="menu" role="menu">
    ${(p.needs_reopen || ["warning_mixed_folders", "warning_beside_original"].includes(fixFor(p))) && item("open", t(p.pid ? "show" : "open"))}
    ${p.needs_reopen && fixFor(p) && item("ask-reopen", t("reopen"))}
    ${item("edit", t("edit"))}
    ${!p.adopted && item("copy-sessions", t("copy_sessions"))}
    ${p.command && !p.command.usual && item("toggle-command", t(p.no_terminal_command || p.command.taken ? "command_create" : "command_remove"))}
    ${item("show-space", t("see_space"))}
    ${item("ask-remove", t("remove_from_twiins"), "bad")}
  </div>`;
}

function row(p) {
  return html`<li class="card account"><div class="row">
    ${accountIcon(p)}
    <div class="grow"><div class="row gap"><b class="cut name">${p.name}</b>${p.adopted && html`<span class="tag">${t("original_tag")}</span>`}</div><div class="column">${status(p)}</div></div>
    ${hasCommand(p) && commandButton(p.command.name, `command-${p.id}`)}
    ${mainButton(p)}
    <button type="button" class="icon-button" data-do="menu" data-id="${p.id}" data-key="menu-${p.id}" aria-haspopup="menu" aria-expanded="${String(menu === p.id)}" aria-label="${t("more_actions", { name: p.name })}">
      <svg width="16" height="16" viewBox="0 0 16 16" fill="currentColor" aria-hidden="true"><circle cx="3" cy="8" r="1.4"/><circle cx="8" cy="8" r="1.4"/><circle cx="13" cy="8" r="1.4"/></svg>
    </button></div>${copyable[p.id] > 0 && html`<div class="row waiting"><span class="grow muted number">${plural("sessions_in_original", copyable[p.id])}</span>
      <button type="button" class="button" data-do="copy-sessions" data-id="${p.id}" data-key="copy-${p.id}" aria-label="${t("copy_sessions")}: ${p.name}">${t("copy_sessions")}</button></div>`}${menu === p.id && menuItems(p)}</li>`;
}

function suggestions() {
  const card = (name, detail, index) => html`<div class="card dashed row" style="padding: 12px 16px; gap: 14px">
    ${accountIcon({ name })}<div class="grow"><b>${name}</b><br><span class="muted number">${detail}</span></div>
    <button type="button" class="button" data-do="add-found" data-index="${index}" data-key="found-${index}" aria-label="${t("add")}: ${name}">${t("add")}</button></div>`;
  const cards = found.folders.map((folder, index) => card(folder.name, `${shown(folder.path)} · ${plural("conversations", folder.conversations)}`, index));
  if (!found.original) cards.unshift(card(t("original_tag"), shown(`${state.home}/.claude`), "original"));
  return cards.length > 0 && html`<div class="column gap"><h3>${t("found_not_added")}</h3>${cards}</div>`;
}

export function accountsPage() {
  if (!state.profiles.length) {
    return html`<h1>${t("page_accounts")}</h1><div class="card"><div class="line"><span class="grow muted">${t("no_accounts")}</span>
      <button type="button" class="button primary" data-do="start-setup" data-key="start-setup">${t("setup_title")}</button></div></div>`;
  }
  return html`<div class="row"><h1 class="grow">${t("page_accounts")}</h1><button type="button" class="button primary" data-do="add" data-key="add">${t("add_account")}</button></div>
    <ul class="column" style="gap: 10px">${state.profiles.map(row)}</ul>${suggestions()}`;
}

export async function lookForMore() {
  found = await invoke("find_accounts", { appId: CLAUDE });
  const separate = state.profiles.filter((p) => !p.adopted);
  const counts = separate.map((p) => invoke("sessions_to_copy", { id: p.id }).then((plan) => [p.id, plan.ready.length], () => [p.id, 0]));
  copyable = Object.fromEntries(await Promise.all(counts));
}

export function closeMenu() {
  const wasOpen = menu;
  menu = null;
  return wasOpen;
}

function accountDialog({ editing = null, name = "", folders = { data: null, config: null }, original = false }) {
  const form = { name, colour: editing?.colour ?? nextColour(), folders: { ...folders }, showFolders: false, resetting: false, command: editing?.command?.name ?? "" };
  const title = t(editing ? "edit_account" : "add_account");
  const typed = () => $("dialog").querySelector("[name=name]").value;
  const taken = () => state.profiles.some((p) => p.id !== editing?.id && sameName(p.name, form.name));
  let previewTimer;

  const folder = (kind, label) => html`<div class="row"><span class="grow column"><span>${label}</span><span class="muted mono cut" title="${form.folders[kind] ?? ""}">${form.folders[kind] ? shown(form.folders[kind]) : t("folder_new")}</span></span>
    ${!editing && form.folders[kind] && html`<button type="button" class="button" data-do="new-folder" data-value="${kind}">${t("use_new_folder")}</button>`}
    <button type="button" class="button" data-do="choose-folder" data-value="${kind}" data-key="choose-${kind}" aria-label="${t("choose")}: ${label}">${t("choose")}</button></div>`;

  const content = () => html`<form>
    <div class="row" style="gap: 16px">${accountIcon({ name: form.name, colour: form.colour }, "large")}<div class="grow"><h2>${title}</h2><span class="muted mono" id="command-preview">${form.command}</span></div></div>
    <label class="column" style="gap: 6px"><b>${t("name")}</b><input type="text" class="field" name="name" data-key="name" value="${form.name}" placeholder="${t("name_placeholder")}" autocomplete="off" aria-describedby="name-error"><span class="field-error" id="name-error" role="status"></span></label>
    ${colourPicker(form.colour)}
    ${!original && html`<div class="column gap"><button type="button" class="link" data-do="toggle-folders" data-key="folders" aria-expanded="${String(form.showFolders)}">${t("folders")}</button>
      ${form.showFolders && html`${folder("data", t("claude_desktop"))}${folder("config", t("terminal"))}
        ${editing && html`<div class="row gap"><button type="button" class="button" data-do="back-up">${t("back_up")}</button><button type="button" class="button danger" data-do="start-over" data-key="start-over">${t(form.resetting ? "start_over_confirm" : "start_over")}</button></div>`}`}</div>`}
    ${dialogButtons(t(editing ? "save_changes" : "create_account"))}</form>`;

  const redraw = () => { form.name = typed(); paint($("dialog"), content()); check(); };
  const check = () => {
    const input = $("dialog").querySelector("[name=name]");
    form.name = input.value;
    $("name-error").textContent = taken() ? t("name_taken", { name: form.name.trim() }) : "";
    input.setAttribute("aria-invalid", String(taken()));
    $("dialog").querySelector("[type=submit]").disabled = taken() || !form.name.trim();
    const drawn = $("dialog").querySelector(".account-icon");
    drawn.outerHTML = String(accountIcon({ name: form.name, colour: form.colour }, "large"));
    if (!editing) { clearTimeout(previewTimer); previewTimer = setTimeout(preview, PREVIEW_AFTER_MS); }
  };
  const preview = async () => {
    const wanted = form.name.trim();
    const planned = wanted && !taken() && await invoke("plan_setup", { accounts: [newAccount()] }).catch(() => null);
    if (wanted !== form.name.trim() || !$("command-preview")) return;
    form.command = (planned && planned[0].command?.name) || "";
    $("command-preview").textContent = form.command;
  };
  const newAccount = () => ({ app: CLAUDE, name: form.name.trim(), colour: form.colour, original, settings_folder: form.folders.config, terminal_command: true });

  const save = async () => {
    const { data: dataDir, config: configDir } = form.folders;
    const common = { name: form.name.trim(), colour: form.colour };
    if (!editing) {
      await invoke("add_profile", { appId: CLAUDE, keepCurrent: original, dataDir, configDir, ...common });
    } else {
      if (dataDir !== editing.data_dir || configDir !== (editing.config_dir ?? null)) {
        await invoke("set_profile_folders", { id: editing.id, dataDir, configDir });
      }
      await invoke("edit_profile", { id: editing.id, ...common });
    }
    closeDialog();
    await lookForMore();
  };

  const isOpen = openDialog(title, content(), {
    input: check,
    submit: () => !taken() && form.name.trim() && run(save),
    "pick-colour": (button) => { form.colour = button.dataset.value; redraw(); $("dialog").querySelector(`[data-value="${form.colour}"]`).focus(); },
    "toggle-folders": () => { form.showFolders = !form.showFolders; redraw(); },
    "new-folder": (button) => { form.folders[button.dataset.value] = null; redraw(); },
    "choose-folder": (button) => run(async () => {
      const kind = button.dataset.value;
      const folder = await invoke("choose_folder", { prompt: t(`choose_folder_${kind}_prompt`) });
      if (folder && isOpen()) { form.folders[kind] = folder; redraw(); }
    }),
    "back-up": () => run(async () => {
      const destination = await invoke("choose_folder", { prompt: t("back_up_prompt") });
      if (!destination) return;
      const made = await invoke("back_up_profile", { id: editing.id, destination });
      notify(t("backed_up", { folder: shown(made) }));
    }),
    "start-over": () => {
      if (!form.resetting) { form.resetting = true; redraw(); return null; }
      return run(async () => {
        await invoke("start_over", { id: editing.id });
        closeDialog();
        notify(t("started_over", { name: editing.name }));
      });
    },
  });
  check();
}

const paragraph = (text) => html`<p class="muted">${text}</p>`;

async function askReopen(p) {
  const carry = await invoke("sessions_to_carry", { id: p.id });
  const copies = carry?.sessions > 0;
  const title = t("reopen_title", { name: p.name });
  openDialog(title, html`<form><div class="column tight"><h2>${title}</h2>
    ${p.warnings.some(({ code }) => code === "warning_wrong_folder") && paragraph(t("reopen_wrong_folder", { other: otherAccount(p) }))}
    ${copies && paragraph(t("reopen_carry", { to: carry.to, sessions: plural("sessions", carry.sessions) }))}
    ${carry?.in_both > 0 && paragraph(t("reopen_in_both", { count: carry.in_both }))}
    ${paragraph(t("reopen_plain"))}</div>
    ${dialogButtons(t(copies ? "reopen_carry_confirm" : "reopen"))}</form>`, {
    submit: () => run(async () => {
      closeDialog();
      reopening = p.id;
      await refresh();
      try { await invoke("reopen_profile", { id: p.id }); } finally { reopening = null; }
    }),
  });
}

function askUseOriginal(p) {
  const title = t("beside_original_title", { name: p.name });
  const choices = [["original", t("use_original")], ["remove", t("remove_from_twiins")]];
  openDialog(title, html`<form><div class="column tight"><h2>${title}</h2>${paragraph(t("beside_original_detail", { name: p.name }))}</div>
    <fieldset class="card" aria-label="${t("what_to_do")}">${choices.map(choiceLine)}</fieldset>
    ${paragraph(t("fix_mixed_kept", { folder: shown(p.data_dir) }))}
    ${dialogButtons(t("apply"))}</form>`, {
    submit: () => {
      if ($("dialog").querySelector("[name=fix]:checked").value === "remove") { askRemove(p); return null; }
      return run(async () => {
        await invoke("use_original", { id: p.id });
        closeDialog();
        notify(t("fixed", { name: p.name }));
        await refresh();
        await lookForMore();
      });
    },
  });
}

const choiceLine = ([value, label], index) =>
  html`<label class="line"><input type="radio" name="fix" value="${value}" ${index === 0 ? "checked" : ""}><span class="grow">${label}</span></label>`;

function askFix(p) {
  if (fixFor(p) === "warning_beside_original") { askUseOriginal(p); return; }
  const mixed = fixFor(p) === "warning_mixed_folders";
  const choices = mixed
    ? [["usual", t("fix_usual_settings")], ["own", t("fix_own_data")]]
    : [["choose", t("fix_choose_folder")], ["empty", t("fix_empty_folder")], ["remove", t("remove_from_twiins")]];
  const title = t(mixed ? "fix_mixed_title" : "fix_missing_title", { name: p.name });
  openDialog(title, html`<form><div class="column tight"><h2>${title}</h2>${mixed ? paragraph(t("fix_mixed_detail")) : html`<p class="muted mono">${shown(p.data_dir)}</p>`}</div>
    <fieldset class="card" aria-label="${t("what_to_do")}">${choices.map(choiceLine)}</fieldset>
    ${mixed && paragraph(t("fix_mixed_kept", { folder: shown(p.config_dir) }))}
    ${dialogButtons(t("apply"))}</form>`, {
    submit: () => {
      const choice = $("dialog").querySelector("[name=fix]:checked").value;
      if (choice === "remove") { askRemove(p); return null; }
      return run(async () => {
        if (choice === "own") await invoke("give_own_data_folder", { id: p.id });
        if (choice === "usual") await invoke("set_profile_folders", { id: p.id, dataDir: p.data_dir, configDir: `${state.home}/.claude` });
        if (choice === "empty") await invoke("set_profile_folders", { id: p.id, dataDir: p.data_dir, configDir: p.config_dir });
        if (choice === "choose") {
          const dataDir = await invoke("choose_folder", { prompt: t("choose_folder_data_prompt") });
          if (!dataDir) return;
          await invoke("set_profile_folders", { id: p.id, dataDir, configDir: p.config_dir });
        }
        closeDialog();
        notify(t("fixed", { name: p.name }));
        await lookForMore();
      });
    },
  });
}

function askRemove(p) {
  const title = t("remove_title", { name: p.name });
  const line = (label, value, id) => html`<div class="line"><span class="grow">${label}</span><span class="muted mono cut number" ${id && html`id="${id}"`}>${value}</span></div>`;
  const path = (folder, id) => html`<div class="line"><span class="grow muted mono cut" title="${folder}">${shown(folder)}</span><span class="number" id="${id}"></span></div>`;
  const goes = [!p.adopted && line(t("dock_icon"), `Claude ${p.name}`), hasOwnCommand(p) && line(t("terminal_command"), p.command.name)].filter(Boolean);
  const isOpen = openDialog(title, html`<form><h2>${title}</h2>
    ${goes.length > 0 && html`<div class="column" style="gap: 6px"><h3>${t("is_removed")}</h3><div class="card">${goes}</div></div>`}
    <div class="column" style="gap: 6px"><h3>${t("is_kept")}</h3><div class="card">${path(p.data_dir, "data-size")}${p.config_dir && path(p.config_dir, "settings-size")}</div></div>
    ${dialogButtons(t("remove"))}</form>`, {
    submit: () => run(async () => {
      const removed = await invoke("remove_profile", { id: p.id });
      closeDialog();
      await lookForMore();
      notify(t("removed", { name: p.name }), { label: t("undo"), run: () => run(async () => {
        await invoke("restore_profile", { profile: removed });
        await lookForMore();
      }) });
    }),
  });
  invoke("usage", { id: p.id }).then((usage) => {
    if (!isOpen()) return;
    $("data-size").textContent = size(usage.data_bytes);
    if ($("settings-size")) $("settings-size").textContent = size(usage.settings_bytes ?? 0);
  }).catch(() => {});
}

export function openAccount(id) {
  if (!account(id)?.pid) opening.set(id, Date.now());
  return run(() => invoke("open_profile", { id }).catch((error) => { opening.delete(id); throw error; }));
}

async function toggleCommand(p) {
  if (p.command.taken) { notify(t("command_taken", { command: p.command.name })); return; }
  await invoke("set_terminal_command", { id: p.id, on: p.no_terminal_command });
}

export const accountActions = {
  open: ({ dataset }) => openAccount(dataset.id),
  menu: ({ dataset }) => {
    menu = menu === dataset.id ? null : dataset.id;
    show();
    document.querySelector(".menu .item")?.focus();
  },
  add: () => accountDialog({}),
  "add-found": ({ dataset }) => {
    if (dataset.index === "original") {
      const beside = state.profiles.find((p) => fixFor(p) === "warning_beside_original");
      if (beside) askUseOriginal(beside);
      else accountDialog({ original: true });
      return;
    }
    const { name, path } = found.folders[dataset.index];
    accountDialog({ name, folders: { data: null, config: path } });
  },
  edit: ({ dataset }) => {
    const p = account(dataset.id);
    accountDialog({ editing: p, name: p.name, folders: { data: p.data_dir, config: p.config_dir ?? null } });
  },
  "toggle-command": ({ dataset }) => run(() => toggleCommand(account(dataset.id))),
  "ask-reopen": ({ dataset }) => run(() => askReopen(account(dataset.id))),
  "ask-fix": ({ dataset }) => askFix(account(dataset.id)),
  "copy-sessions": ({ dataset }) => run(() => copySessions(account(dataset.id))),
  "ask-remove": ({ dataset }) => askRemove(account(dataset.id)),
};
