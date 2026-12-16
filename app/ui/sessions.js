import { closeDialog, day, dialogButtons, html, invoke, openDialog, paint, plural, shown, t, $ } from "./ui.js";
import { lookForMore, openAccount } from "./accounts.js";
import { run } from "./main.js";

const CHECK_WINDOWS_EVERY_MS = 1000;
const BLOCKED = { "not-signed-in": "copy_not_signed_in", "same-account-as-original": "copy_same_account" };

const countLine = (label, count) => count > 0 && html`<div class="line"><span class="grow">${label}</span><span class="muted number">${count}</span></div>`;

const leftOut = (plan) => [
  countLine(t("omitted_already_there"), plan.already_there),
  countLine(t("omitted_without_conversation"), plan.without_conversation),
  countLine(t("more_in_original"), plan.more_in_original),
];

const card = (lines) => lines.some(Boolean) && html`<div class="card">${lines}</div>`;

function explain(p, plan) {
  const title = t("copy_sessions_title", { name: p.name });
  openDialog(title, html`<form><div class="column tight"><h2>${title}</h2><p class="muted">${t(BLOCKED[plan.blocked] ?? "copy_nothing", { name: p.name })}</p></div>
    ${card(leftOut(plan))}<div class="end"><button type="submit" class="button primary">${t("close")}</button></div></form>`, { submit: closeDialog });
}

function showResult(p, plan, copied) {
  const title = t("sessions_copied", { name: p.name });
  openDialog(title, html`<form><h2>${title}</h2>
    ${card([
      countLine(t("copied_count"), copied.sessions),
      countLine(t("unconfirmed_count"), copied.unconfirmed),
      countLine(t("omitted_not_chosen"), plan.ready.length - copied.sessions - copied.unconfirmed),
      ...leftOut(plan),
    ])}
    ${copied.kept.length > 0 && html`<div class="column gap"><p class="muted">${t("files_kept", { name: p.name })}</p>
      <div class="card"><ul class="sessions" tabindex="0" data-scroll="kept" aria-label="${t("files_kept", { name: p.name })}">${copied.kept.map((file) => html`<li><span class="mono cut" title="${file}">${shown(file)}</span></li>`)}</ul></div></div>`}
    <div class="column"><span class="muted">${t("backup_folder")}</span><span class="mono cut" title="${copied.backup}">${shown(copied.backup)}</span></div>
    <div class="end"><button type="button" class="button" data-do="cancel">${t("close")}</button><button type="submit" class="button primary">${t("open_account", { name: p.name })}</button></div></form>`, {
    submit: () => { closeDialog(); return openAccount(p.id); },
  });
}

export async function copySessions(p) {
  const plan = await invoke("sessions_to_copy", { id: p.id });
  if (plan.blocked || !plan.ready.length) { explain(p, plan); return; }
  const everything = plan.ready.map((session) => session.record);
  let chosen = new Set(everything);
  let open = await invoke("open_windows_for_copy", { id: p.id });
  let copying = false;
  const title = t("copy_sessions_title", { name: p.name });

  const windowLine = (name, isOpen) => html`<div class="line"><span class="grow">${name}</span><span class="${isOpen ? "warn" : "ok"}">${t(isOpen ? "status_open" : "status_closed")}</span></div>`;
  const sessionLine = ({ record, title: name, last_used: lastUsed }) => html`<li><label class="row gap grow"><input type="checkbox" name="session" value="${record}" data-key="${record}" ${chosen.has(record) ? "checked" : ""}>
    <span class="grow cut">${name || t("untitled")}</span><span class="muted number">${day(lastUsed)}</span></label></li>`;
  const content = () => html`<form><div class="column tight"><h2>${title}</h2><p class="muted">${t("copy_sessions_detail", { name: p.name })}</p></div>
    <div class="card"><label class="line"><input type="checkbox" name="all" data-key="all" ${chosen.size === everything.length ? "checked" : ""}><span class="grow">${t("select_all")}</span><span class="muted number">${plural("sessions", everything.length)}</span></label>
      <ul class="sessions" data-scroll="sessions" aria-label="${title}">${plan.ready.map(sessionLine)}</ul></div>
    ${card(leftOut(plan))}
    <div class="column gap"><p class="muted">${t("copy_close_windows")}</p><div class="card">${windowLine(t("original_claude"), open.original)}${windowLine(p.name, open.account)}</div></div>
    ${dialogButtons(plural("copy_sessions_count", chosen.size), { disabled: copying || !chosen.size || open.original || open.account })}</form>`;
  const draw = () => paint($("dialog"), content());

  const isOpen = openDialog(title, content(), {
    input: () => {
      const all = $("dialog").querySelector("[name=all]").checked;
      const wasAll = chosen.size === everything.length;
      const ticked = [...$("dialog").querySelectorAll("[name=session]:checked")].map((box) => box.value);
      chosen = new Set(all === wasAll ? ticked : all ? everything : []);
      draw();
    },
    submit: () => run(async () => {
      copying = true;
      draw();
      try {
        const copied = await invoke("copy_sessions", { id: p.id, records: [...chosen] });
        await lookForMore();
        showResult(p, plan, copied);
      } finally {
        copying = false;
        if (isOpen()) draw();
      }
    }),
  });
  const checking = setInterval(async () => {
    if (!isOpen()) { clearInterval(checking); return; }
    open = await invoke("open_windows_for_copy", { id: p.id }).catch(() => open);
    if (isOpen()) draw();
  }, CHECK_WINDOWS_EVERY_MS);
}
