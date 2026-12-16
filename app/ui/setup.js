import {
  CLAUDE, DOWN, accountIcon, closeDialog, colourPicker, commandButton, day, dialogButtons, html, icon, invoke, nextColour,
  openDialog, paint, plural, sameName, shown, state, t, $,
} from "./ui.js";
import { account, hasCommand, lookForMore } from "./accounts.js";
import { go, run, show } from "./main.js";

const MOST_SESSIONS_SHOWN = 300;
const STEPS = ["found", "review", "done"];

let step = null;
let rows = [];
let folders = [];
let plan = [];
let made = [];
let originalIsKept = false;
let unreadable = 0;
let added = 0;
let searches = 0;

export const isSettingUp = () => step !== null;

const kept = (row) => row.original && row.desktop;
const included = () => rows.filter((row) => row.include && !row.profile && !isCovered(row));
/** A folder found on its own stops being a separate account once another row takes it. */
const isCovered = (row) => row.kind === "folder" && rows.some((other) => other !== row && other.include && !kept(other) && other.folder === row.folder);

function newRow(values) {
  const colour = nextColour([...state.profiles, ...rows].map((row) => row.colour));
  return { key: `row-${rows.length}`, name: "", colour, include: true, folder: null, original: false, desktop: false, command: true, sessions: [], open: false, query: "", ...values };
}

function rowsFrom(found) {
  rows = [];
  for (const item of found.accounts) {
    const profile = account(item.profile);
    const suggested = found.folders.find((folder) => folder.path === item.settings_folder);
    rows.push(newRow({
      kind: "desktop", desktop: true, sessions: item.sessions, signedIn: item.signed_in, folder: suggested?.path ?? null, profile: profile?.id,
      original: item.signed_in, include: !profile, ...(profile ? { name: profile.name, colour: profile.colour } : { name: suggested?.name ?? "" }),
    }));
  }
  if (!found.accounts.some((item) => item.signed_in) && !originalIsKept) rows.unshift(newRow({ kind: "original", desktop: true, original: true }));
  for (const folder of found.folders) rows.push(newRow({ kind: "folder", name: folder.name, folder: folder.path, conversations: folder.conversations }));
  let number = 0;
  for (const row of rows) if (!row.name) row.name = t("account_number", { number: ++number });
}

export async function startSetup() {
  const search = searches += 1;
  step = "looking";
  show();
  const found = await invoke("find_accounts", { appId: CLAUDE });
  if (search !== searches || !isSettingUp()) return;
  folders = found.folders;
  unreadable = found.unreadable;
  originalIsKept = found.original !== null;
  rowsFrom(found);
  step = "found";
  draw();
}

const chevron = () => icon(DOWN, 10, 3);

function sessionsButton(row) {
  if (!row.sessions.length) return html`<span>${row.signedIn === undefined ? t("not_found") : plural("sessions", 0)}</span>`;
  return html`<button type="button" class="disclose number" data-do="toggle-sessions" data-value="${row.key}" data-key="sessions-${row.key}" aria-expanded="${String(row.open)}">${plural("sessions", row.sessions.length)}${chevron()}</button>`;
}

function sessionList(row) {
  const matching = row.sessions.filter((session) => session.title.toLowerCase().includes(row.query.toLowerCase()));
  return html`<div class="pane"><div class="row"><span class="grow muted number">${
    matching.length > MOST_SESSIONS_SHOWN ? t("first_sessions", { count: MOST_SESSIONS_SHOWN }) : plural("sessions", matching.length)
  }</span><input type="search" class="field" data-input="query" data-value="${row.key}" data-key="query-${row.key}" value="${row.query}" placeholder="${t("search")}" aria-label="${t("search")}"></div>
    <ul class="sessions" tabindex="0" data-scroll="${row.key}" data-key="list-${row.key}" aria-label="${t("sessions_of", { name: row.name })}">${matching.length
      ? matching.slice(0, MOST_SESSIONS_SHOWN).map((session) => html`<li><span class="grow cut">${session.title || t("untitled")}</span><span class="muted number">${day(session.last_used)}</span></li>`)
      : html`<li class="muted">${t("no_results")}</li>`}</ul></div>`;
}

function terminalCell(row) {
  if (row.profile) return html`<span class="mono cut">${shown(account(row.profile)?.config_dir)}</span>`;
  if (kept(row)) return html`<span class="mono">~/.claude</span>`;
  if (row.kind === "folder") return html`<span class="mono cut" title="${row.folder}">${shown(row.folder)}</span><span class="muted number">${plural("conversations", row.conversations)}</span>`;
  if (!folders.length) return html`<span class="muted">${t("new_folder")}</span>`;
  return html`<select class="field" data-change="folder" data-value="${row.key}" data-key="folder-${row.key}" aria-label="${t("terminal_folder_of", { name: row.name })}">
    <option value="">${t("new_folder")}</option>${folders.map((folder) => html`<option value="${folder.path}" ${folder.path === row.folder ? "selected" : ""}>${shown(folder.path)}</option>`)}</select>`;
}

const nameError = (row) => {
  if (!row.include || row.profile) return "";
  if (!row.name.trim()) return t("name_missing");
  const others = [...state.profiles, ...included().filter((other) => other !== row)];
  const same = others.find((other) => sameName(other.name, row.name));
  if (same?.kind === "folder" && row.desktop && !kept(row)) return t("join_folder", { folder: shown(same.folder) });
  return same ? t("name_taken", { name: row.name.trim() }) : "";
};

function foundRow(row) {
  if (isCovered(row)) return false;
  const latest = row.sessions[0]?.title;
  const detail = row.profile ? t("already_added") : row.signedIn ? t("signed_in") : row.kind === "original" ? t("not_signed_in") : latest && t("latest_session", { title: latest });
  return html`<div class="table-row ${row.include || row.profile ? "" : "off"}">
    <input type="radio" name="original" data-change="original" data-value="${row.key}" data-key="original-${row.key}" aria-label="${t("stays_in_original", { name: row.name })}" ${row.original ? "checked" : ""} ${originalIsKept || !row.desktop ? "disabled" : ""}>
    <div class="column"><div class="row" style="gap: 10px"><button type="button" class="bare" data-do="look" data-value="${row.key}" data-key="look-${row.key}" aria-label="${t("change_colour", { name: row.name })}" ${row.profile ? "disabled" : ""}>${accountIcon(row)}</button>
      <input type="text" class="field" data-input="name" data-value="${row.key}" data-key="name-${row.key}" value="${row.name}" autocomplete="off" aria-label="${t("name")}" aria-describedby="error-${row.key}" ${row.profile ? "disabled" : ""}></div>
      <span class="field-error" id="error-${row.key}" role="status" style="min-height: 0; padding-left: 54px">${nameError(row)}</span></div>
    <div class="column">${sessionsButton(row)}${detail && html`<span class="muted cut" title="${detail}">${detail}</span>`}</div>
    <div class="column">${terminalCell(row)}</div>
    <input type="checkbox" data-change="include" data-value="${row.key}" data-key="include-${row.key}" aria-label="${t("add")}: ${row.name}" ${row.include || row.profile ? "checked" : ""} ${row.profile ? "disabled" : ""}>
  </div>${row.open && sessionList(row)}`;
}

function foundStep() {
  const count = rows.filter((row) => row.kind !== "original" && row.kind !== "new" && !isCovered(row)).length;
  return html`<h1>${t("accounts_found", { count })}</h1>
    <div class="card found"><div class="table-row head"><span>${t("original_tag")}</span><span>${t("name")}</span><span>${t("claude_desktop")}</span><span>${t("terminal")}</span><span>${t("add")}</span></div>${rows.map(foundRow)}</div>
    <div class="row"><button type="button" class="button" data-do="another" data-key="another">${t("add_another_account")}</button>${unreadable > 0 && html`<span class="muted">${plural("unreadable_sessions", unreadable)}</span>`}</div>`;
}

const rowNamed = (name) => included().find((row) => sameName(row.name, name));

function signInNote(p) {
  if (!p.adopted) return t("will_ask_to_sign_in");
  return rowNamed(p.name)?.signedIn ? "" : t("sign_in_there");
}

function reviewRow(planned, index) {
  const makes = planned.created_folders.includes(planned.config_dir);
  const { command } = planned;
  return html`<div class="table-row"><div class="row" style="gap: 10px">${accountIcon(planned, "small")}<b class="cut">${planned.name}</b></div>
    <div class="column"><span>${t(planned.adopted ? "no_changes" : "own_icon")}</span>${signInNote(planned) && html`<span class="muted">${signInNote(planned)}</span>`}</div>
    <div class="column">${command?.usual && html`<span style="padding-left: 24px">${t("command_opens_with")} <span class="mono">${command.name}</span></span>`}
      ${command && !command.usual && html`<label class="row gap"><input type="checkbox" data-change="command" data-value="${index}" data-key="command-${index}" ${command.taken ? "disabled" : planned.no_terminal_command ? "" : "checked"}><span class="cut">${t("command_create")} <span class="mono">${command.name}</span></span></label>`}
      ${command?.taken && html`<span class="warn" style="padding-left: 24px">${t("command_name_taken")}</span>`}
      <span class="muted cut" style="padding-left: 24px" title="${planned.config_dir}">${t(makes ? "makes_folder" : "uses_folder")} <span class="mono">${shown(planned.config_dir)}</span></span></div></div>`;
}

function reviewStep() {
  const leavesSessions = plan.some((planned) => !planned.adopted);
  return html`<h1>${t("planned_changes")}</h1>
    <div class="card planned"><div class="table-row head"><span>${t("account")}</span><span>${t("claude_desktop")}</span><span>${t("terminal")}</span></div>${plan.map(reviewRow)}</div>
    ${leavesSessions && html`<p class="muted">${t("sessions_not_copied")}</p>`}`;
}

function doneStep() {
  const result = (p) => (p.pid && !p.adopted ? t("status_open") : signInNote(p) || t("no_changes"));
  return html`<h1>${t("accounts_set_up")}</h1><div class="card">${made.map(account).filter(Boolean).map((p) => html`<div class="line" style="min-height: 66px">${accountIcon(p)}
    <div class="grow"><b>${p.name}</b><br><span class="muted">${result(p)}</span></div>${hasCommand(p) && commandButton(p.command.name, `done-command-${p.id}`)}
    <button type="button" class="button" data-do="open" data-id="${p.id}" data-key="done-open-${p.id}" aria-label="${t(p.pid ? "show" : "open")}: ${p.name}">${t(p.pid ? "show" : "open")}</button></div>`)}</div>`;
}

function footer() {
  const button = (action, label, style = "", disabled = false) => html`<button type="button" class="button ${style}" data-do="${action}" data-key="${action}" ${disabled ? "disabled" : ""}>${label}</button>`;
  if (step === "done") return html`<span class="grow"></span>${button("finish-setup", t("finish"), "primary")}`;
  if (step === "review") return html`${button("back", t("back"))}<span class="grow"></span>${button("apply-setup", plural("add_accounts", plan.length), "primary")}`;
  return html`${button("finish-setup", t("not_now"))}<span class="grow"></span>${button("review", t("continue"), "primary", step === "looking" || !included().length || included().some(nameError))}`;
}

export function draw() {
  if (!isSettingUp()) return;
  const pages = { looking: () => html`<h1>${t("looking_for_accounts")}</h1>`, found: foundStep, review: reviewStep, done: doneStep };
  const position = t("step_of", { step: Math.max(STEPS.indexOf(step), 0) + 1, steps: STEPS.length });
  paint($("setup"), html`<header data-tauri-drag-region><b>${t("setup_title")}</b><span class="muted number">${position}</span></header>
    <div class="scroll" data-scroll="setup"><div class="content">${pages[step]()}</div></div><footer>${footer()}</footer>`);
}

const rowOf = ({ dataset }) => rows.find((row) => row.key === dataset.value);

/** Checks names without redrawing, so typing is never interrupted. */
function checkNames() {
  for (const row of rows) {
    const error = $(`error-${row.key}`);
    if (!error) continue;
    error.textContent = nameError(row);
    paint($("setup").querySelector(`[data-key="look-${row.key}"]`), accountIcon(row));
  }
  $("setup").querySelector("[data-do=review]").disabled = !included().length || included().some(nameError);
  $("setup").painted = null;
}

const asAccounts = () => included().map((row) => ({
  app: CLAUDE, name: row.name.trim(), colour: row.colour, original: Boolean(kept(row)), settings_folder: kept(row) ? null : row.folder, terminal_command: row.command,
}));

function chooseColour(row) {
  let colour = row.colour;
  const content = () => html`<form><h2>${row.name}</h2>${colourPicker(colour)}${dialogButtons(t("save_changes"))}</form>`;
  openDialog(row.name, content(), {
    "pick-colour": (button) => { colour = button.dataset.value; paint($("dialog"), content()); $("dialog").querySelector(`[data-value="${colour}"]`).focus(); },
    submit: () => { row.colour = colour; closeDialog(); draw(); },
  });
}

async function review() {
  plan = await invoke("plan_setup", { accounts: asAccounts() });
  step = "review";
}

export const setupActions = {
  "start-setup": () => { run(() => startSetup().catch((error) => { step = null; go("accounts"); throw error; })); },
  "toggle-sessions": (button) => { const row = rowOf(button); row.open = !row.open; draw(); },
  look: (button) => chooseColour(rowOf(button)),
  another: () => {
    rows.push(newRow({ kind: "new", key: `added-${++added}` }));
    draw();
    $("setup").querySelector(`[data-key="name-added-${added}"]`).focus();
  },
  review: () => run(review),
  back: () => { step = "found"; draw(); },
  "apply-setup": () => run(async () => {
    made = (await invoke("set_up", { accounts: asAccounts() })).map((profile) => profile.id);
    step = "done";
    await lookForMore();
  }),
  "finish-setup": () => { step = null; searches += 1; go("accounts"); },
};

export const setupChanges = {
  original: (input) => { for (const row of rows) row.original = row === rowOf(input); draw(); },
  include: (input) => { rowOf(input).include = input.checked; draw(); },
  folder: (input) => {
    const row = rowOf(input);
    for (const other of rows) if (other !== row && other.kind !== "folder" && other.folder === input.value) other.folder = null;
    row.folder = input.value || null;
    draw();
  },
  command: (input) => { included()[input.dataset.value].command = input.checked; run(review); },
};

export const setupInputs = {
  name: (input) => { rowOf(input).name = input.value; checkNames(); },
  query: (input) => { rowOf(input).query = input.value; draw(); },
};
