import { $, clearError, closeDialog, dialogIsOpen, html, icon, invoke, notify, paint, showError, state, t } from "./ui.js";
import { accountActions, accountsPage, closeMenu, isWaiting, lookForMore, needsAttention } from "./accounts.js";
import { aboutPage, generalPage, linksNeedAttention, linksPage, loadSpace, setLanguage, settingsActions, spacePage } from "./settings.js";
import { draw as drawSetup, isSettingUp, setupActions, setupChanges, setupInputs } from "./setup.js";

const CHECK_EVERY_MS = 1000;
const IDLE_REFRESH_EVERY = 4;

const PAGES = {
  accounts: { draw: accountsPage, alert: needsAttention, icon: "M9 11a3.5 3.5 0 1 0 0-7 3.5 3.5 0 0 0 0 7M2.5 20c0-3.5 2.8-5.5 6.5-5.5s6.5 2 6.5 5.5M16 4.3a3.5 3.5 0 0 1 0 6.4M18 14.8c2.2.7 3.5 2.5 3.5 5.2" },
  general: { draw: generalPage, icon: "M4 7h9M19 7h1M4 17h1M11 17h9M16 4.5v5M8 14.5v5" },
  links: { draw: linksPage, alert: linksNeedAttention, icon: "M10 14a4 4 0 0 0 6 .4l3-3a4 4 0 0 0-5.7-5.7l-1.5 1.5M14 10a4 4 0 0 0-6-.4l-3 3a4 4 0 0 0 5.7 5.7l1.5-1.5" },
  space: { draw: spacePage, enter: loadSpace, icon: "M4 6c0-1.7 3.6-3 8-3s8 1.3 8 3-3.6 3-8 3-8-1.3-8-3M4 6v12c0 1.7 3.6 3 8 3s8-1.3 8-3V6M4 12c0 1.7 3.6 3 8 3s8-1.3 8-3" },
  about: { draw: aboutPage, icon: "M12 21a9 9 0 1 0 0-18 9 9 0 0 0 0 18M12 11v5M12 8v.01" },
};

let page = "accounts";
let couldNotLoad = false;
const busy = new Set();

const pageButton = ([name, { icon: path, alert }]) => html`<button type="button" class="item" data-do="go" data-value="${name}" data-key="go-${name}" ${name === page ? html`aria-current="page"` : ""}>
  ${icon(path)}<span class="grow cut">${t(`page_${name}`)}</span>${alert?.() && html`<span class="tag warn" role="img" aria-label="${t("needs_attention")}">!</span>`}</button>`;

export function show() {
  $("setup").hidden = !isSettingUp();
  $("window").hidden = isSettingUp();
  if (isSettingUp()) {
    if (!document.activeElement.matches("#setup input[type=text]")) drawSetup();
    return;
  }
  $("nav").setAttribute("aria-label", t("sections"));
  paint($("nav"), html`${Object.entries(PAGES).map(pageButton)}`);
  paint($("page"), PAGES[page].draw());
}

export async function refresh() {
  let data;
  try {
    data = await invoke("overview");
  } catch (error) {
    couldNotLoad = true;
    showError(error);
    return false;
  }
  if (couldNotLoad) clearError();
  couldNotLoad = false;
  Object.assign(state, data);
  document.documentElement.lang = data.language;
  show();
  if (data.problem) showError(data.problem);
  return true;
}

export async function run(action) {
  clearError();
  let failure = null;
  try {
    await action();
  } catch (error) {
    failure = error;
  }
  await refresh();
  if (failure) showError(failure);
}

/** Ignores a second click on something still at work. */
async function once(key, action) {
  if (busy.has(key)) return;
  busy.add(key);
  try { await action?.(); } finally { busy.delete(key); }
}

const keyOf = ({ dataset }) => [dataset.do, dataset.id, dataset.value, dataset.index].join();

export function go(name) {
  closeMenu();
  if (PAGES[name]) page = name;
  show();
  $("page").parentElement.scrollTop = 0;
  if (PAGES[name]?.enter) run(PAGES[name].enter);
}

const actions = {
  ...accountActions, ...settingsActions, ...setupActions,
  go: ({ dataset }) => go(dataset.value),
  "show-space": () => go("space"),
  "copy-command": async ({ dataset }) => {
    await navigator.clipboard.writeText(dataset.value);
    notify(t("command_copied"));
  },
};

const changes = { ...setupChanges, language: (select) => setLanguage(select.value) };

document.addEventListener("click", (event) => {
  const button = event.target.closest("[data-do]");
  const inDialog = button && $("dialog").contains(button);
  if (inDialog) {
    if (button.dataset.do === "cancel") closeDialog();
    else once(keyOf(button), () => $("dialog").handlers[button.dataset.do]?.(button));
    return;
  }
  button?.focus();
  const left = button?.dataset.do !== "menu" && closeMenu();
  if (left) leaveMenu(left);
  if (button) once(keyOf(button), () => actions[button.dataset.do]?.(button));
});

document.addEventListener("change", (event) => changes[event.target.dataset.change]?.(event.target));
document.addEventListener("input", (event) => {
  if ($("dialog").contains(event.target)) $("dialog").handlers.input?.();
  setupInputs[event.target.dataset.input]?.(event.target);
});
$("dialog").addEventListener("submit", (event) => {
  event.preventDefault();
  once("submit", $("dialog").handlers.submit);
});

function leaveMenu(id) {
  show();
  document.querySelector(`[data-key="menu-${CSS.escape(id)}"]`)?.focus();
}

function moveInMenu(step) {
  const items = [...document.querySelectorAll(".menu .item")];
  items[(items.indexOf(document.activeElement) + step + items.length) % items.length]?.focus();
}

document.addEventListener("keydown", (event) => {
  if (event.key === "," && event.metaKey && !dialogIsOpen() && !isSettingUp()) go("general");
  if (document.querySelector(".menu") && ["ArrowDown", "ArrowUp"].includes(event.key)) {
    event.preventDefault();
    moveInMenu(event.key === "ArrowDown" ? 1 : -1);
  }
  if (event.key !== "Escape") return;
  if (dialogIsOpen()) { closeDialog(); return; }
  const left = closeMenu();
  if (left) leaveMenu(left);
});

async function start() {
  if (!await refresh()) return;
  if (state.accounts.length) await lookForMore().then(show).catch(() => {});
  else actions["start-setup"]();
}

let checks = 0;
start();
window.addEventListener("focus", async () => {
  if (await refresh() && state.accounts.length && !isSettingUp()) await lookForMore().then(show).catch(() => {});
});
setInterval(() => {
  checks += 1;
  if (isWaiting() || checks % IDLE_REFRESH_EVERY === 0) refresh();
}, CHECK_EVERY_MS);
