export const invoke = (command, args) => window.__TAURI__.core.invoke(command, args);
export const $ = (id) => document.getElementById(id);
export const CLAUDE = "claude";

export const COLOURS = {
  orange: ["#ff9142", "#1d1d1b"], blue: ["#1f6fe0", "#ffffff"], green: ["#2cc295", "#10221b"],
  purple: ["#7c4fe0", "#ffffff"], red: ["#cf2f60", "#ffffff"], yellow: ["#f2b01e", "#1d1d1b"],
};

/** What the last `overview` said. Screens read it and never change it. */
export const state = { texts: {}, language: "en", profiles: [], apps: [], home: null };

export function t(key, values = {}) {
  return Object.entries(values).reduce((text, [name, value]) => text.replaceAll(`{${name}}`, value), state.texts[key] ?? key);
}

export function plural(key, count) {
  return t(count === 1 ? `${key}_one` : `${key}_many`, { count: count.toLocaleString(state.language) });
}

const ENTITIES = { "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;" };

/** Template tag: every value is escaped unless it is itself `html`. Lists are joined; false and null show nothing. */
export function html(parts, ...values) {
  const shown = (value) => {
    if (Array.isArray(value)) return value.map(shown).join("");
    if (value === null || value === undefined || value === false) return "";
    return value instanceof String ? String(value) : String(value).replace(/[&<>"']/g, (c) => ENTITIES[c]);
  };
  return new String(parts.reduce((text, part, index) => text + shown(values[index - 1]) + part));
}

/** Draws only what changed and keeps the keyboard where it was. */
export function paint(element, content) {
  const markup = String(content);
  if (element.painted === markup) return;
  const active = element.contains(document.activeElement) ? document.activeElement : null;
  const selection = active?.matches("input[type=text], input[type=search]") ? [active.selectionStart, active.selectionEnd] : null;
  const scrolled = [...element.querySelectorAll("[data-scroll]")].map((box) => [box.dataset.scroll, box.scrollTop]);
  element.innerHTML = markup;
  element.painted = markup;
  for (const [name, top] of scrolled) element.querySelector(`[data-scroll="${CSS.escape(name)}"]`)?.scrollTo(0, top);
  const again = active?.dataset.key && element.querySelector(`[data-key="${CSS.escape(active.dataset.key)}"]`);
  if (!again) return;
  again.focus();
  if (selection) again.setSelectionRange(...selection);
}

export const icon = (path, size = 16, width = 1.9) =>
  html`<svg width="${size}" height="${size}" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="${width}" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="${path}"/></svg>`;
export const COPY = "M9 9h11v11H9zM5 15H4V4h11v1";
export const FOLDER = "M3 6h6l2 2.5h10V19H3z";
export const DOWN = "M5 9l7 7 7-7";

const initial = (name) => (name.match(/\d$/)?.[0] ?? name.trim()[0] ?? "?").toUpperCase();

export function accountIcon({ name, colour, pid }, size = "") {
  const [back, front] = COLOURS[colour] ?? ["var(--raise)", "var(--muted)"];
  return html`<span class="account-icon ${size}" aria-hidden="true" style="--c: ${back}; --on-c: ${front}">${initial(name)}${pid && html`<i class="open"></i>`}</span>`;
}

export function colourPicker(chosen) {
  return html`<div class="column gap"><b id="colour-title">${t("colour")}</b><div class="row" role="group" aria-labelledby="colour-title" style="padding: 2px 4px">${
    Object.entries(COLOURS).map(([colour, [back]]) =>
      html`<button type="button" class="colour" data-do="pick-colour" data-value="${colour}" aria-pressed="${String(colour === chosen)}" aria-label="${t(`colour_${colour}`)}" title="${t(`colour_${colour}`)}" style="--c: ${back}"></button>`)
  }</div></div>`;
}

export function commandButton(command, key) {
  return html`<button type="button" class="command" data-do="copy-command" data-value="${command}" data-key="${key}" aria-label="${t("copy_command", { command })}" title="${command}"><span class="mono cut">${command}</span>${icon(COPY, 12, 2)}</button>`;
}

export function shown(path) {
  return state.home && path?.startsWith(`${state.home}/`) ? `~${path.slice(state.home.length)}` : path ?? "";
}

export function size(bytes) {
  const gigabytes = bytes >= 1e9;
  return new Intl.NumberFormat(state.language, { style: "unit", unit: gigabytes ? "gigabyte" : "megabyte", maximumFractionDigits: gigabytes ? 1 : 0 })
    .format(bytes / (gigabytes ? 1e9 : 1e6));
}

export function day(seconds) {
  if (!seconds) return "";
  const date = new Date(seconds * 1000);
  const year = date.getFullYear() === new Date().getFullYear() ? undefined : "numeric";
  return date.toLocaleDateString(state.language, { day: "numeric", month: "short", year });
}

export function nextColour(used = state.profiles.map((profile) => profile.colour)) {
  return Object.keys(COLOURS).find((colour) => !used.includes(colour)) ?? Object.keys(COLOURS)[used.length % Object.keys(COLOURS).length];
}

export const sameName = (a, b) => a.trim().toLowerCase() === b.trim().toLowerCase();

const STAYS_MS = 4000;
const STAYS_WITH_BUTTON_MS = 8000;
const STAYS_WITH_PROBLEM_MS = 12000;
const STAYS_AFTER_HOVER_MS = 2500;

function floating(element) {
  let timer;
  const leaveIn = (ms) => { clearTimeout(timer); timer = setTimeout(() => { element.hidden = true; }, ms); };
  const hold = () => clearTimeout(timer);
  const release = () => { if (!element.matches(":hover, :focus-within")) leaveIn(STAYS_AFTER_HOVER_MS); };
  element.addEventListener("mouseenter", hold);
  element.addEventListener("mouseleave", release);
  element.addEventListener("focusin", hold);
  element.addEventListener("focusout", () => setTimeout(release));
  return (text, button, ms) => {
    element.innerHTML = html`<span>${text}</span>${button && html`<button type="button" data-run>${button.label}</button>`}<button type="button" data-close aria-label="${t("dismiss")}">✕</button>`;
    element.querySelector("[data-close]").onclick = () => { hold(); element.hidden = true; };
    if (button) element.querySelector("[data-run]").onclick = () => { hold(); element.hidden = true; button.run(); };
    element.hidden = false;
    leaveIn(ms);
  };
}

const showNotice = floating($("notice"));
const showMessage = floating($("message"));

export function notify(text, button) {
  showNotice(text, button, button ? STAYS_WITH_BUTTON_MS : STAYS_MS);
}

export async function copyDetails(code) {
  await navigator.clipboard.writeText(await invoke("problem_report", { code }));
  notify(t("details_copied"));
}

export function showError(error) {
  const code = error?.code ?? "error_unexpected";
  const button = state.texts && { label: t("copy_details"), run: () => copyDetails(code).catch(() => {}) };
  showMessage(error?.message ?? t("error_unexpected"), button, STAYS_WITH_PROBLEM_MS);
}

export function clearError() {
  $("message").hidden = true;
}

let returnFocusTo = null;

/** `handlers` answer the `data-do` buttons inside; `submit` answers its form. Returns whether this same dialog is still open. */
export function openDialog(title, content, handlers = {}) {
  const dialog = $("dialog");
  if ($("scrim").hidden) returnFocusTo = document.activeElement?.dataset.key;
  dialog.handlers = handlers;
  dialog.painted = null;
  dialog.setAttribute("aria-label", title);
  paint(dialog, content);
  $("scrim").hidden = false;
  $("app").inert = true;
  (dialog.querySelector("input[type=text]") ?? dialog).focus();
  return () => dialogIsOpen() && dialog.handlers === handlers;
}

export function closeDialog() {
  $("scrim").hidden = true;
  $("app").inert = false;
  if (returnFocusTo) document.querySelector(`[data-key="${CSS.escape(returnFocusTo)}"]`)?.focus();
}

export const dialogIsOpen = () => !$("scrim").hidden;

export const dialogButtons = (confirm, { danger = false, disabled = false } = {}) => html`<div class="end">
  <button type="button" class="button" data-do="cancel">${t("cancel")}</button>
  <button type="submit" class="button ${danger ? "danger" : "primary"}" ${disabled ? "disabled" : ""}>${confirm}</button>
</div>`;
