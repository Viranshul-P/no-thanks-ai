const { invoke } = window.__TAURI__.core;
const $ = (id) => document.getElementById(id);
const isOn = (s) => s.state === "on" || s.state === "came_back";
// Switches that delete something are only ever pressed one at a time.
const inBulk = (s) => isOn(s) && !s.deletes;
const canUndo = (s) => s.state === "off" || s.state === "came_back";
let all = [];

function el(tag, text, cls) {
  const e = document.createElement(tag);
  if (text) e.textContent = text;
  if (cls) e.className = cls;
  return e;
}

function status(s) {
  if (s.error) return ["Could not read this setting. " + s.error, true];
  if (s.state === "came_back") return ["This came back on. An update or another program changed it.", true];
  if (s.deletes && isOn(s)) return ["Not turned off. " + s.deletes, true];
  if (s.home_warning) return [(isOn(s) ? "" : "Set to off. ") + "Microsoft does not list this switch for Windows Home, so it may do nothing.", false];
  return [{ on: "Not turned off", off: "Off", off_elsewhere: "Already off before you used this app" }[s.state], false];
}

function row(app, s) {
  const r = el("div", "", "row"), words = el("div"), name = el("span", s.name), b = el("button", "", "rocker");
  const [text, warn] = status(s), small = el("small", text, warn ? "warn" : "");
  name.id = s.id; small.id = s.id + "-status";
  words.append(name, small);
  b.setAttribute("role", "switch");
  b.setAttribute("aria-checked", isOn(s));
  b.setAttribute("aria-label", `${app.name}: ${s.name}`);
  b.setAttribute("aria-describedby", small.id);
  b.dataset.id = s.id;
  b.disabled = !!s.error || s.state === "off_elsewhere";
  b.append(el("i"));
  b.onclick = () => {
    if (isOn(s) && s.deletes && !confirm(`Turn off "${s.name}"?\n\n${s.deletes}`)) return;
    change([s.id], isOn(s));
  };
  r.append(words, b);
  return r;
}

function card(app) {
  const c = el("article", "", "app");
  c.append(el("h3", app.name), el("p", app.about));
  for (const s of app.switches) c.append(row(app, s));
  if (app.steps.length) {
    if (app.switches.length) c.append(el("p", "There is more to turn off by hand:", "note"));
    const ol = el("ol");
    app.steps.forEach((t) => ol.append(el("li", t)));
    c.append(ol);
  }
  if (app.limits) c.append(el("p", app.limits, "note"));
  if (app.then && app.switches.some((s) => s.state === "off")) c.append(el("p", "To finish: " + app.then, "note"));
  const link = el("button", `Read the maker's page (checked ${app.checked})`, "text note");
  link.onclick = () => invoke("open_source", { app: app.id }).catch((e) => problems([e]));
  c.append(link);
  return c;
}

function problems(list) {
  $("problems").replaceChildren(...list.map((t) => el("p", t)));
}

function draw({ apps, practice, reminder }) {
  const focus = document.activeElement?.dataset?.id;
  const auto = apps.filter((a) => a.switches.length), hand = apps.filter((a) => !a.switches.length);
  all = auto.flatMap((a) => a.switches);
  const bulk = all.filter(inBulk).length;
  const on = all.filter(isOn).length, inApps = auto.filter((a) => a.switches.some(isOn)).length;
  const isBack = (s) => s.state === "came_back";
  const back = all.filter(isBack).length, backIn = auto.filter((a) => a.switches.some(isBack));
  auto.sort((a, b) => backIn.includes(b) - backIn.includes(a));
  $("title").textContent = back ? `${back} AI switch${back > 1 ? "es" : ""} came back on` : on ? `${on} AI switch${on > 1 ? "es" : ""} to turn off in ${inApps} app${inApps > 1 ? "s" : ""}` : "Every switch here is off";
  $("lead").textContent = back
    ? `Look at ${backIn.map((a) => a.name).join(", ")} below, and press what you want off again. The big switch turns off everything it can.`
    : bulk
    ? "Press the big switch to turn them off. Windows asks for permission once, and you can undo it any time." +
      (bulk < on ? ` ${on - bulk} of them also delete something, so press those yourself.` : "")
    : on
    ? "What is left also deletes something, so read it first and press it yourself."
    : "Come back after big updates. They sometimes turn things on again.";
  $("main").disabled = !bulk;
  $("main").setAttribute("aria-checked", bulk > 0);
  $("undo").hidden = !all.some(canUndo);
  $("remind").hidden = !reminder && !all.some(canUndo);
  $("remind").firstElementChild.checked = reminder;
  $("practice").hidden = !practice;
  $("here").replaceChildren(...auto.map(card));
  $("byhand").hidden = !hand.length;
  $("byhand").lastElementChild.replaceChildren(...hand.map(card));
  document.documentElement.classList.toggle("quiet", !bulk);
  if (focus) document.querySelector(`[data-id="${focus}"]`)?.focus();
}

async function change(ids, off) {
  if (document.body.classList.contains("busy")) return;
  document.body.classList.add("busy");
  problems([]);
  try {
    problems(await invoke("change", { ids, off }));
    draw(await invoke("list"));
  } catch (e) {
    problems([String(e)]);
  }
  document.body.classList.remove("busy");
}

$("main").onclick = () => change(all.filter(inBulk).map((s) => s.id), true);
$("undo").onclick = () => change(all.filter(canUndo).map((s) => s.id), false);
$("remind").firstElementChild.onchange = async (e) => {
  problems([]);
  await invoke("set_reminder", { on: e.target.checked }).catch((err) => problems([err]));
  draw(await invoke("list"));
};
$("star").onclick = () => invoke("open_project").catch((e) => problems([e]));
invoke("list").then(draw, (e) => problems([String(e)]));
